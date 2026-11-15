//! Host owns bulk data movement; Core receives only authorization and receipts.
use crate::{capacity, client::file_hash, config::Binding, worker::Worker};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{os::unix::fs::MetadataExt, path::Path};
use uuid::Uuid;

fn secure_file(path: &Path, development: bool, limit: u64) -> Result<()> {
    let metadata = std::fs::symlink_metadata(path)?;
    ensure!(
        metadata.is_file()
            && metadata.nlink() == 1
            && metadata.mode() & 0o077 == 0
            && metadata.len() <= limit,
        "Import input must be a bounded private regular file"
    );
    if !development {
        crate::management::secure(path)?;
    }
    Ok(())
}

impl Worker {
    pub(crate) async fn import_server(
        &self,
        job: &Value,
        b: &Binding,
        server: &Value,
    ) -> Result<Value> {
        ensure!(
            b.custom
                && server["desired"] == "stopped"
                && server["import_state"] == "pending"
                && server["maintenance"] == true
                && server["inspection"].is_null(),
            "Import requires a stopped tenant under the Core import barrier"
        );
        let id: Uuid = job["id"].as_str().context("Missing job ID")?.parse()?;
        let bundle: Uuid = job["payload"]["bundle"]
            .as_str()
            .context("Missing import bundle")?
            .parse()?;
        ensure!(
            server["import_job_id"] == job["id"]
                && server["maintenance_job_id"] == job["id"]
                && server["import_runtime_ref"] == job["payload"]["runtime_ref"],
            "Import target changed"
        );
        if !server["runtime"].is_null() {
            let runtime: crate::server_runtime::Runtime =
                serde_json::from_value(server["runtime"].clone())?;
            ensure!(
                job["payload"]["runtime_ref"] == runtime.reference(),
                "Import runtime does not match the installed runtime"
            );
        }
        let root = self.store.root.join("imports").join(bundle.to_string());
        for directory in [
            self.store.root.join("imports"),
            root.clone(),
            root.join("chunks"),
        ] {
            let m = std::fs::symlink_metadata(&directory)?;
            ensure!(
                m.is_dir() && m.mode() & 0o077 == 0,
                "Import bundle directory must be private"
            );
            ensure!(
                self.config.development || m.uid() == 0,
                "Import bundle must be root-owned"
            );
        }
        let manifest = root.join("manifest.json");
        secure_file(&manifest, self.config.development, 32 * 1024 * 1024)?;
        ensure!(
            file_hash(&manifest).await? == job["payload"]["manifest_sha256"],
            "Import manifest checksum mismatch"
        );
        let inventory: Value = serde_json::from_slice(&std::fs::read(&manifest)?)?;
        let bytes = inventory["bytes"]
            .as_u64()
            .context("Missing import byte count")?;
        ensure!(
            u128::from(bytes)
                <= u128::from(
                    server["storage_mib"]
                        .as_u64()
                        .context("Missing storage allowance")?
                ) * u128::from(capacity::MIB),
            "Import exceeds server storage allowance"
        );
        // Root volume staging, previous files, and the private bundle all occupy
        // the real pool. statvfs counts existing bytes; reserve additional writes.
        capacity::preserve_pool(
            &self.config.storage_pool_path,
            self.config.pool_free_reserve_mib,
            64 * u128::from(capacity::MIB),
        )?;
        let result = async {
            self.file_guest(b, server).await?;
            self.incus.helper(b, "stop", json!({})).await?;
            // A retry may find the VM still running after lease/process loss.
            // Core's observation describes that VM, not the Minecraft service.
            // Verify the stopped service directly before transferring any files.
            self.incus.helper(b, "inspection_ready", json!({})).await?;
            self.incus
                .push(
                    b,
                    &manifest,
                    &format!("/var/lib/lkjmc/incoming/{id}.manifest"),
                )
                .await?;
            let mut request = job["payload"].clone();
            request["job_id"] = json!(id);
            request["storage_mib"] = server["storage_mib"].clone();
            let progress = self.incus.helper(b, "import_begin", request).await?;
            let remaining = progress["remaining_bytes"]
                .as_u64()
                .filter(|n| *n <= bytes)
                .context("Invalid resumable import progress")?;
            capacity::preserve_pool(
                &self.config.storage_pool_path,
                self.config.pool_free_reserve_mib,
                u128::from(remaining)
                    + u128::from(if remaining > 0 { 80_u64 } else { 64_u64 })
                        * u128::from(capacity::MIB),
            )?;
            let files = inventory["files"]
                .as_array()
                .context("Missing import files")?;
            let mut done = 0_u64;
            let mut last_progress = std::time::Instant::now();
            self.client
                .import_progress(job, "receiving", done, bytes)
                .await?;
            for (file_index, file) in files.iter().enumerate() {
                let chunks = file["chunks"].as_array().context("Missing file chunks")?;
                if chunks.is_empty() {
                    self.incus
                        .helper(b, "import_chunk", json!({"job_id":id,"file":file_index}))
                        .await?;
                }
                for (chunk_index, chunk) in chunks.iter().enumerate() {
                    let mut request =
                        json!({"job_id":id,"file":file_index,"chunk":chunk_index,"probe":true});
                    let present = self
                        .incus
                        .helper(b, "import_chunk", request.clone())
                        .await?;
                    done += chunk["bytes"].as_u64().context("Missing chunk size")?;
                    if present["present"] == true {
                        if last_progress.elapsed().as_secs() >= 2 {
                            self.client
                                .import_progress(job, "receiving", done, bytes)
                                .await?;
                            last_progress = std::time::Instant::now();
                        }
                        continue;
                    }
                    let checksum = chunk["sha256"].as_str().context("Missing chunk hash")?;
                    ensure!(
                        checksum.len() == 64
                            && checksum
                                .bytes()
                                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
                        "Invalid import chunk hash"
                    );
                    let path = root.join("chunks").join(checksum);
                    secure_file(&path, self.config.development, 8 * 1024 * 1024)?;
                    ensure!(
                        std::fs::metadata(&path)?.len()
                            == chunk["bytes"].as_u64().context("Missing chunk size")?
                            && file_hash(&path).await? == checksum,
                        "Corrupted import chunk"
                    );
                    // Retain the real pool reserve throughout a long transfer,
                    // including the incoming chunk and its staged file write.
                    capacity::preserve_pool(
                        &self.config.storage_pool_path,
                        self.config.pool_free_reserve_mib,
                        2 * u128::from(std::fs::metadata(&path)?.len())
                            + 64 * u128::from(capacity::MIB),
                    )?;
                    self.incus
                        .push(b, &path, &format!("/var/lib/lkjmc/incoming/{id}.chunk"))
                        .await?;
                    request["probe"] = json!(false);
                    self.incus.helper(b, "import_chunk", request).await?;
                    if last_progress.elapsed().as_secs() >= 2 {
                        self.client
                            .import_progress(job, "receiving", done, bytes)
                            .await?;
                        last_progress = std::time::Instant::now();
                    }
                }
            }
            self.client
                .import_progress(job, "committing", bytes, bytes)
                .await?;
            let result = self
                .incus
                .helper(b, "import_finish", json!({"job_id":id}))
                .await?;
            ensure!(
                result["verified"] == true
                    && result["manifest_sha256"] == job["payload"]["manifest_sha256"]
                    && result["file_count"].as_u64() == Some(files.len() as u64)
                    && result["bytes"] == inventory["bytes"],
                "Import verification did not match the manifest"
            );
            Ok::<Value, anyhow::Error>(result)
        }
        .await;
        // Keep Minecraft stopped, including failed transfers and lost replies.
        self.incus.power(b, false).await?;
        result
    }
}
