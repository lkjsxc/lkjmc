use crate::{
    capacity::{self, MIB, Resources},
    client::{Client, file_hash},
    config::{Binding, Config},
    incus::Incus,
    probe,
    state::{Store, atomic},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs::File,
    os::unix::fs::MetadataExt,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use uuid::Uuid;

/// Once authority is lost, finish/persist the in-flight effect but begin no new
/// external effect. Recovery obtains a fresh lease and verifies the same receipt.
pub(crate) struct LeaseFence {
    deadline: Mutex<Instant>,
    lost: AtomicBool,
}
impl LeaseFence {
    fn new() -> Self {
        Self {
            deadline: Mutex::new(Instant::now() + Duration::from_secs(60)),
            lost: AtomicBool::new(false),
        }
    }
    fn renew(&self) {
        *self.deadline.lock().unwrap() = Instant::now() + Duration::from_secs(60);
    }
    fn lose(&self) {
        self.lost.store(true, Ordering::Release);
    }
    fn check(&self) -> Result<()> {
        ensure!(
            !self.lost.load(Ordering::Acquire) && Instant::now() < *self.deadline.lock().unwrap(),
            "Job authority expired; preserve saved receipts and reconcile under a fresh lease"
        );
        Ok(())
    }
}
tokio::task_local! { static EFFECT_LEASE: Arc<LeaseFence>; }
pub(crate) fn check_effect_lease() -> Result<()> {
    EFFECT_LEASE
        .try_with(|fence| fence.check())
        .unwrap_or(Ok(()))
}

/// Only an observed JVM exit or startup deadline is a terminal startup failure.
/// Capacity, transport and lease errors keep their existing reconciliation path.
#[derive(Debug)]
struct StartupFailure(&'static str);
impl std::fmt::Display for StartupFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for StartupFailure {}

fn host_wait_message(job: &Value, error: &anyhow::Error) -> Option<String> {
    let operation = match job["kind"].as_str()? {
        "server.create" => "create",
        "server.start" => "start",
        _ => return None,
    };
    let (reason, params) = match error.downcast_ref::<capacity::WaitReason>() {
        Some(reason) => (reason.code(), json!({})),
        None => (
            "unexpected",
            json!({"reference":job["id"].as_str()?.get(..8)?}),
        ),
    };
    Some(json!({"id":format!("hosting.wait.{operation}.{reason}"),"params":params}).to_string())
}

/// What an archive may need beyond the disk it holds.
const BACKUP_MARGIN_MIB: u64 = 1024;
const NO_BACKUP_ROOM: &str = "text.there_is_no_room_for_this_backup_now";
/// What an import must leave free on the system disk, which the whole host needs.
const RESTORE_MARGIN_MIB: u64 = 4096;
const NO_RESTORE_ROOM: &str = "text.there_is_no_room_to_restore_this_backup_now";

pub struct Worker {
    pub config: Config,
    pub client: Client,
    pub incus: Incus,
    pub store: Store,
    operating: AtomicBool,
}
/// Marks the operations lock as ours for as long as it is held or being taken.
struct Operating<'a>(&'a AtomicBool);
impl Drop for Operating<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
pub(crate) struct Operation<'a> {
    // Released in this order: never held while no longer marked as ours.
    _lock: File,
    _ours: Operating<'a>,
}
impl Worker {
    pub fn new(config: Config) -> Result<Self> {
        if !config.development {
            for path in [&config.credential_file, &config.forwarding_secret_file] {
                crate::management::secure(path)?;
                ensure!(
                    std::fs::metadata(path)?.mode() & 0o077 == 0,
                    "Host credentials must be private to root"
                );
            }
        }
        let client = Client::new(
            &config.core_url,
            &config.credential_file,
            config.core_address,
        )?;
        let store = Store::open(&config.state_dir, config.backup_dir.as_deref())?;
        let incus = Incus {
            config: config.clone(),
        };
        Ok(Self {
            config,
            client,
            incus,
            store,
            operating: AtomicBool::new(false),
        })
    }
    pub async fn run(self) -> Result<()> {
        let projection = self.client.request("/internal/v1/projection", None).await?;
        ensure!(
            projection["role"] == "host",
            "Credential is not a host credential"
        );
        let worker = Arc::new(self);
        // A VM export can take minutes. Keep readiness observations independent of jobs.
        let observer = worker.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(15));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                if let Err(e) = observer.observe().await {
                    tracing::warn!(error=%e,"Host observation failed");
                }
            }
        });
        // Of its own, because listing every VM can be slow and readiness must not wait for it.
        let reporter = worker.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(15));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                if let Err(e) = reporter.report_room().await {
                    tracing::warn!(error=%e,"Host room was not reported");
                }
            }
        });
        // Core also caps active read leases globally, so another host credential
        // cannot multiply this bounded lane. Reads never take the mutation lock.
        for _ in 0..2 {
            let reader = worker.clone();
            tokio::spawn(async move { reader.run_read_jobs().await });
        }
        worker.run_jobs().await
    }
    async fn run_read_jobs(&self) {
        loop {
            let job = match self
                .client
                .request("/internal/v1/poll", Some(json!({"lane":"read"})))
                .await
            {
                Ok(v) => v["job"].clone(),
                Err(error) => {
                    tracing::warn!(%error,"Read poll failed");
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    continue;
                }
            };
            if job.is_null() {
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            }
            let (state, result, error) = match self.execute_read(&job).await {
                Ok(result) => ("succeeded", result, None),
                Err(error) => ("failed", json!({"effect":"none"}), Some(error.to_string())),
            };
            if let Err(error) = self.client.ack(&job, state, result, error.as_deref()).await {
                tracing::warn!(%error,"Bounded read acknowledgement failed");
            }
        }
    }
    async fn execute_read(&self, job: &Value) -> Result<Value> {
        let read = async {
            let kind = string(job, "kind")?;
            ensure!(
                matches!(kind, "server.logs" | "server.files" | "server.file.read"),
                "Mutation cannot enter the read lane"
            );
            crate::management::guard(&self.config).await?;
            let id = uid(job, "id")?;
            let context = self
                .client
                .request(
                    &format!("/internal/v1/jobs/{id}/context"),
                    Some(json!({"lease_token":job["lease_token"]})),
                )
                .await?;
            if let Some(message) = rejected(&context) {
                anyhow::bail!(message);
            }
            let server_id = uid(&context["server"], "id")?;
            ensure!(
                Some(server_id) == job["server_id"].as_str().and_then(|s| s.parse().ok()),
                "Read target mismatch"
            );
            let binding = self
                .binding(server_id)
                .context("The server has not been provisioned. Files and logs are unavailable.")?;
            let instance = self.incus.instance(&binding).await?;
            self.incus.verify(&binding, &instance)?;
            ensure!(
                instance["status"] == "Running",
                "The server VM is sleeping. This read did not wake it."
            );
            let action = match kind {
                "server.logs" => "logs",
                "server.files" => "files",
                _ => "file_read",
            };
            self.incus
                .helper(&binding, action, job["payload"].clone())
                .await
        };
        tokio::time::timeout(Duration::from_secs(15), read)
            .await
            .map_err(|_| anyhow::anyhow!("The bounded server read timed out; retry later."))?
    }
    async fn run_jobs(&self) -> Result<()> {
        loop {
            if let Err(e) = self.expire_inspections().await {
                tracing::warn!(error=%e,"Inspection cleanup awaits reconciliation");
            }
            let job = match self
                .client
                .request("/internal/v1/poll", Some(json!({})))
                .await
            {
                Ok(v) => v["job"].clone(),
                Err(e) => {
                    tracing::warn!(error=%e,"Core poll failed");
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    continue;
                }
            };
            if job.is_null() {
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            }
            let heartbeat_client = self.client.clone();
            let heartbeat_job = job.clone();
            let fence = Arc::new(LeaseFence::new());
            let heartbeat_fence = fence.clone();
            let heartbeat = tokio::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(25)).await;
                    if let Err(e) = heartbeat_client
                        .ack(&heartbeat_job, "leased", json!({}), None)
                        .await
                    {
                        tracing::warn!(error=%e,"Host job lease renewal failed");
                        heartbeat_fence.lose();
                        break;
                    }
                    heartbeat_fence.renew();
                }
            });
            let outcome = EFFECT_LEASE.scope(fence, self.execute(&job)).await;
            match outcome {
                Ok(result) => {
                    let state = match result["effect"].as_str() {
                        Some("uncertain") => "delivery_unknown",
                        Some("rolled_back") => "failed",
                        _ => "succeeded",
                    };
                    let error = (state == "failed").then_some("Minecraft startup failed or exceeded its runtime deadline. Inspect the console logs before retrying.");
                    if let Err(e) = self.client.ack(&job, state, result, error).await {
                        tracing::warn!(error=%e,"Stored result awaits acknowledgement");
                    }
                }
                Err(e) => {
                    let message = e.to_string();
                    let none = e
                        .downcast_ref::<crate::incus::GuestFailure>()
                        .is_some_and(|e| e.no_effect);
                    tracing::warn!(job=%job["id"],error=%message,"Host operation did not complete");
                    let wait_message = if none {
                        None
                    } else {
                        host_wait_message(&job, &e)
                    };
                    let _ = self
                        .client
                        .ack(
                            &job,
                            if none { "failed" } else { "waiting" },
                            if none {
                                json!({"effect":"none"})
                            } else {
                                json!({})
                            },
                            Some(wait_message.as_deref().unwrap_or(&message)),
                        )
                        .await;
                }
            }
            heartbeat.abort();
        }
    }
    pub(crate) fn lock(&self) -> Result<Operation<'_>> {
        self.operating.store(true, Ordering::Release);
        let ours = Operating(&self.operating);
        let lock = crate::management::operations_lock(
            &self.config.operations_lock,
            !self.config.development,
        )?;
        Ok(Operation {
            _lock: lock,
            _ours: ours,
        })
    }
    /// What `capacity` would still admit, so that Core can decline a request at once instead
    /// of queueing it. `busy`: a backup or maintenance outside this agent holds the host.
    pub(crate) async fn room(&self) -> Result<Value> {
        let mib = u128::from(MIB);
        let (servers, instances, bindings) = self.tenants().await?;
        let used = capacity::tenant_usage(
            &servers,
            &instances,
            &bindings.iter().map(|b| b.server_id).collect(),
            None,
        )?;
        let left = |limit: u64, used: u128| u128::from(limit).saturating_sub(used.div_ceil(mib));
        let memory = left(self.config.max_tenant_memory_mib, used.memory).min(
            (capacity::available_memory()? / mib)
                .saturating_sub(self.config.host_memory_reserve_mib.into()),
        );
        let address = self
            .config
            .addresses
            .iter()
            .any(|a| !bindings.iter().any(|b| b.address == *a));
        let storage = if address {
            left(self.config.max_tenant_storage_mib, used.storage).min(capacity::pool_room(
                &self.config.storage_pool_path,
                self.config.pool_free_reserve_mib,
            )?)
        } else {
            0
        };
        // Ours before or after the probe: it may have been released, or taken, in between.
        let ours = self.operating.load(Ordering::Acquire);
        let held = crate::management::operations_held(&self.config.operations_lock)?;
        let ours = ours || self.operating.load(Ordering::Acquire);
        let backup = self
            .backup_room()
            .inspect_err(|error| tracing::warn!(%error, "Room for backups is unknown"))
            .ok();
        let restore = self
            .import_room()
            .inspect_err(|error| tracing::warn!(%error, "Room for restores is unknown"))
            .ok();
        Ok(json!({
            "backup_mib":backup,
            "restore_mib":restore,
            "memory_mib":memory as u64,
            "cpu_millis":u128::from(self.config.max_tenant_cpu).saturating_sub(used.cpu) as u64 * 1000,
            "storage_mib":storage as u64,
            "busy":held && !ours,
        }))
    }
    /// The largest disk, in MiB, that can be backed up now. An archive can grow as large as the
    /// disk; the guest pool only holds the snapshot and must still have its reserve.
    fn backup_room(&self) -> Result<u64> {
        let backups = &self.store.backups;
        let separate = self.config.backup_dir.is_some();
        if !std::fs::symlink_metadata(backups)
            .is_ok_and(|i| i.is_dir() && (!separate || i.mode() & 0o077 == 0))
        {
            tracing::warn!("The backup directory is missing or not private");
            return Ok(0);
        }
        let pool = capacity::pool_room(
            &self.config.storage_pool_path,
            self.config.pool_free_reserve_mib,
        )?;
        if pool == 0 {
            return Ok(0);
        }
        let budget =
            match capacity::archive_available(self.archive_root(), self.config.max_archive_mib) {
                Ok(bytes) => bytes,
                Err(error) if error.is::<capacity::WaitReason>() => 0,
                Err(error) => return Err(error),
            };
        let mut room = capacity::free_bytes(backups)?.min(budget.into()) / u128::from(MIB);
        if !separate {
            room = room.min(pool);
        }
        Ok((room as u64).saturating_sub(BACKUP_MARGIN_MIB))
    }
    /// The largest archive, in MiB, that Incus can import now. It writes all of it to its own
    /// directory first.
    fn import_room(&self) -> Result<u64> {
        let free = capacity::free_bytes(&self.config.import_dir)? / u128::from(MIB);
        Ok((free as u64).saturating_sub(RESTORE_MARGIN_MIB))
    }
    fn import_fits(&self, archive: &std::path::Path) -> Result<bool> {
        let size = std::fs::metadata(archive)?.len().div_ceil(MIB);
        Ok(size <= self.import_room()?)
    }
    /// Ends a restore that does not fit before it reserves or writes anything. Once a binding
    /// exists, an earlier attempt may have begun, and the job may no longer fail without effect.
    fn decline_restore(&self, job: &Value, server: &Value) -> Result<()> {
        let id = uid(server, "id")?;
        if self.store.read::<Binding>("bindings", id)?.is_some() {
            return Ok(());
        }
        let backup = uid(&job["payload"], "backup_id")?;
        let archive = self.store.backups.join(format!("{backup}.tar.gz"));
        let pool = capacity::pool_room(
            &self.config.storage_pool_path,
            self.config.pool_free_reserve_mib,
        )?;
        let disk = Resources::requested(server)?.storage;
        if self.import_fits(&archive)? && disk <= pool * u128::from(MIB) {
            return Ok(());
        }
        Err(crate::incus::GuestFailure::system(NO_RESTORE_ROOM, true).into())
    }
    /// The directory whose files count against the archive budget.
    fn archive_root(&self) -> &std::path::Path {
        if self.config.backup_dir.is_some() {
            &self.store.backups
        } else {
            &self.store.root
        }
    }
    async fn backup_fits(&self, b: &Binding) -> Result<bool> {
        let disk = Resources::instance(&self.incus.instance(b).await?)?.storage;
        Ok(u128::from(self.backup_room()?) * u128::from(MIB) >= disk)
    }
    async fn has_snapshot(&self, b: &Binding, snapshot: &str) -> Result<bool> {
        let snapshots = self
            .incus
            .json(
                &b.project,
                &[
                    "snapshot".into(),
                    "list".into(),
                    b.instance.clone(),
                    "--format=json".into(),
                ],
            )
            .await?;
        Ok(snapshots
            .as_array()
            .context("Invalid snapshot list")?
            .iter()
            .any(|s| {
                s["name"]
                    .as_str()
                    .is_some_and(|n| n == snapshot || n == format!("{}/{snapshot}", b.instance))
            }))
    }
    async fn delete_snapshot(&self, b: &Binding, snapshot: String) -> Result<()> {
        self.incus
            .run(
                &b.project,
                &[
                    "snapshot".into(),
                    "delete".into(),
                    b.instance.clone(),
                    snapshot,
                ],
                None,
            )
            .await?;
        Ok(())
    }
    /// Ends a backup that does not fit. An earlier attempt may already have stopped the server
    /// and made the snapshot: both are undone first, so that the job can fail without effect.
    async fn decline_backup(
        &self,
        b: &Binding,
        server: &Value,
        backup: Uuid,
        checkpoint: &std::path::Path,
    ) -> Result<Value> {
        let snapshot = format!("b-{backup}");
        let kept = self.has_snapshot(b, &snapshot).await?;
        let begun = kept || checkpoint.exists();
        if kept {
            self.delete_snapshot(b, snapshot).await?;
        }
        if begun && self.should_resume(b.server_id).await? {
            self.resume_after_backup(b, server, &mut json!({})).await?;
        }
        if checkpoint.exists() {
            std::fs::remove_file(checkpoint)?;
            File::open(self.store.root.join("backups"))?.sync_all()?;
        }
        Err(crate::incus::GuestFailure::system(NO_BACKUP_ROOM, true).into())
    }
    async fn report_room(&self) -> Result<()> {
        let room = self.room().await?;
        self.client
            .request("/internal/v1/host-room", Some(room))
            .await?;
        Ok(())
    }
    /// The server registry, the tenant VMs and their bindings, each VM verified as ours.
    async fn tenants(&self) -> Result<(Vec<Value>, Vec<Value>, Vec<Binding>)> {
        let mut projection = self.client.request("/internal/v1/projection", None).await?;
        let Value::Array(servers) = projection["servers"].take() else {
            anyhow::bail!("Missing server registry");
        };
        let instances = self
            .incus
            .json(
                &self.config.tenant_project,
                &["list".into(), "--format=json".into()],
            )
            .await?;
        let Value::Array(instances) = instances else {
            anyhow::bail!("Missing tenant VM inventory");
        };
        let bindings = self.store.all::<Binding>("bindings")?;
        for instance in &instances {
            let id: Uuid = instance["expanded_config"]["user.lkjmc.server-id"]
                .as_str()
                .context("Unidentified tenant VM; reconcile before allocating")?
                .parse()?;
            let binding = bindings
                .iter()
                .find(|b| b.server_id == id)
                .context("Unbound tenant VM; reconcile before allocating")?;
            self.incus.verify(binding, instance)?;
        }
        Ok((servers, instances, bindings))
    }
    async fn execute(&self, job: &Value) -> Result<Value> {
        let _lock = self.lock()?;
        let management = crate::management::guard(&self.config).await?;
        let id = uid(job, "id")?;
        let context = self
            .client
            .request(
                &format!("/internal/v1/jobs/{id}/context"),
                Some(json!({"lease_token":job["lease_token"]})),
            )
            .await?;
        if let Some(message) = rejected(&context) {
            return Err(crate::incus::GuestFailure {
                message,
                no_effect: context["effect"] == "none",
            }
            .into());
        }
        let server = &context["server"];
        let server_id = uid(server, "id")?;
        ensure!(
            Some(server_id) == job["server_id"].as_str().and_then(|s| s.parse().ok()),
            "Job target mismatch"
        );
        let kind = string(job, "kind")?;
        ensure!(
            !matches!(kind, "server.logs" | "server.files" | "server.file.read"),
            "Passive reads must use the bounded read lane"
        );
        if kind == "server.inspection" {
            return self.inspect(job, server).await;
        }
        // File/OP receipts are verified by the guest even when the host previously
        // committed. A saved host receipt alone cannot prove the current effect.
        if !matches!(
            kind,
            "server.import"
                | "server.install"
                | "server.file.write"
                | "server.file.delete"
                | "server.directory.create"
                | "server.operator"
        ) && let Some(receipt) = self.store.read::<Value>("jobs", id)?
            && matches!(
                receipt["phase"].as_str(),
                Some("committed" | "delivery_unknown" | "rolled_back")
            )
        {
            return Ok(receipt["result"].clone());
        }

        if kind == "server.create"
            && server["software"] != "custom"
            && self.preset(server).is_none()
            && self.store.read::<Binding>("bindings", server_id)?.is_none()
        {
            let instances = self
                .incus
                .json(
                    &self.config.tenant_project,
                    &["list".into(), "--format=json".into()],
                )
                .await?;
            ensure!(
                !instances
                    .as_array()
                    .context("Invalid Incus inventory")?
                    .iter()
                    .any(|v| v["expanded_config"]["user.lkjmc.server-id"] == server_id.to_string()),
                "An existing server VM requires reconciliation before rejecting its preset"
            );
            // Both local and daemon inventories prove absence before rejection.
            return Err(crate::incus::GuestFailure::system(
                "text.this_server_software_and_version_are_not_available_on_the_host",
                true,
            )
            .into());
        }
        if server["kind"] == "custom" {
            self.incus.verify_network().await?;
        }
        if kind == "server.restore" {
            self.decline_restore(job, server)?;
            let binding = self.restore_binding(server).await?;
            let before = self
                .incus
                .json(&binding.project, &["list".into(), "--format=json".into()])
                .await?;
            let attempt =
                crate::management::Attempt::prepare(&self.store, management, job, server, before)
                    .await?;
            let result = self
                .restore(job, &binding, server, &context["backup"])
                .await?;
            attempt.finish(&self.store, &result).await?;
            self.store
                .write("jobs", id, &json!({"phase":"committed","result":result}))?;
            return Ok(result);
        }
        if kind == "server.delete" {
            return self.delete_server(job, server, management).await;
        }
        let before = if kind == "server.create" {
            // The complete project inventory also records absence and assigned addresses.
            json!({"instances":self.incus
                .json(
                    &self.config.tenant_project,
                    &["list".into(), "--format=json".into()],
                )
                .await?, "bindings":self.store.all::<Binding>("bindings")?})
        } else {
            self.incus.instance(&self.binding(server_id)?).await?
        };
        let attempt =
            crate::management::Attempt::prepare(&self.store, management, job, server, before)
                .await?;
        let binding = if kind == "server.create" {
            self.create(server).await?
        } else {
            self.binding(server_id)?
        };
        self.incus
            .verify(&binding, &self.incus.instance(&binding).await?)?;
        let result = match kind {
            "server.create" => Self::create_result(&binding, server, self.preset(server)),
            "server.start" => {
                match self.start(&binding, server).await {
                    Ok(()) => {
                        let mut result = Self::status_result(&binding, "running", server);
                        result["settings_revision"] = server["settings_revision"].clone();
                        result
                    }
                    Err(error) if binding.custom && error.is::<StartupFailure>() => {
                        // A failed/timed-out JVM must not stay in an automatic retry loop.
                        // Prove rollback before Core can terminate the start job.
                        check_effect_lease()?;
                        self.stop(&binding).await.context(
                            "Startup failed and stopping the VM requires reconciliation",
                        )?;
                        tracing::warn!(%error, "Minecraft start rolled back to a stopped VM");
                        json!({"effect":"rolled_back","observed":"stopped"})
                    }
                    Err(error) => return Err(error),
                }
            }
            "server.stop" => {
                self.stop(&binding).await?;
                Self::status_result(&binding, "stopped", server)
            }
            "server.file.write"
            | "server.file.delete"
            | "server.directory.create"
            | "server.operator" => {
                ensure!(
                    binding.custom
                        && server["desired"] == "stopped"
                        && server["observed"] == "stopped",
                    "Stop the custom game before changing files or Minecraft OP."
                );
                let result = async {
                    let mut reconcile_only = server["reconcile_only"] == true;
                    self.file_guest(&binding, server).await?;
                    if matches!(
                        kind,
                        "server.operator"
                            | "server.file.write"
                            | "server.file.delete"
                            | "server.directory.create"
                    ) {
                        let fresh = self
                            .client
                            .request(
                                &format!("/internal/v1/jobs/{id}/context"),
                                Some(json!({"lease_token":job["lease_token"]})),
                            )
                            .await?;
                        reconcile_only |= fresh["server"]["reconcile_only"] == true;
                        if let Some(message) = rejected(&fresh) {
                            return Err(crate::incus::GuestFailure {
                                message,
                                no_effect: fresh["effect"] == "none",
                            }
                            .into());
                        }
                    }
                    let action = match kind {
                        "server.file.write" => "file_write",
                        "server.file.delete" => "file_delete",
                        "server.directory.create" => "directory_create",
                        _ => "operator",
                    };
                    let mut payload = job["payload"].clone();
                    payload["job_id"] = json!(id);
                    if reconcile_only {
                        payload["reconcile_only"] = json!(true);
                    }
                    let result = self.incus.helper(&binding, action, payload).await?;
                    ensure!(
                        result["effect"] == "committed",
                        "The guest has not verified the filesystem effect."
                    );
                    Ok::<Value, anyhow::Error>(result)
                }
                .await;
                if server["inspection"].is_null() {
                    self.incus.power(&binding, false).await?;
                }
                result?
            }
            "server.console" => {
                let reconcile_only = server["reconcile_only"] == true;
                if self.incus.instance(&binding).await?["status"] != "Running" {
                    // Never wait for the machine: that would hold back the start that brings it up.
                    if !reconcile_only {
                        return Err(crate::incus::GuestFailure::system(
                            "text.start_the_server_before_sending_a_console_command",
                            true,
                        )
                        .into());
                    }
                    let line = string(&job["payload"], "line")?;
                    let result = json!({"effect":"uncertain","machine_stopped":true,"job_id":id,
                        "command_sha256":hex::encode(<sha2::Sha256 as sha2::Digest>::digest(format!("{line}\n"))),
                        "authorized_at":context["job"]["host_authorized_at"]});
                    attempt.finish(&self.store, &result).await?;
                    return Ok(result);
                }
                let result = self
                    .incus
                    .helper(
                        &binding,
                        "console",
                        json!({"job_id":id,"line":job["payload"]["line"],"output":job["payload"]["output"] == true,"reconcile_only":reconcile_only,"lease_token":job["lease_token"],"authorized_at":context["job"]["host_authorized_at"]}),
                    )
                    .await?;
                if result["effect"] == "none" {
                    return Err(crate::incus::GuestFailure::system(
                        "text.the_command_was_not_sent_send_it_again",
                        true,
                    )
                    .into());
                }
                ensure!(
                    matches!(result["effect"].as_str(), Some("committed" | "uncertain")),
                    "The guest console delivery receipt is invalid; reconcile without resending."
                );
                result
            }
            "server.install" => {
                ensure!(
                    binding.custom
                        && server["desired"] == "stopped"
                        && server["observed"] == "stopped",
                    "停止済みの個人サーバーだけにファイルを反映できます。"
                );
                let a = &context["artifact"];
                let artifact = uid(a, "id")?;
                let path = self.store.root.join("downloads").join(artifact.to_string());
                self.download(
                    &format!("/internal/v1/artifacts/{artifact}"),
                    true,
                    string(a, "sha256")?,
                    a["bytes"].as_u64().context("Missing artifact size")?,
                    &path,
                )
                .await?;
                let result = async {
                self.file_guest(&binding, server).await?;
                self.incus
                    .push(
                        &binding,
                        &path,
                        &format!("/var/lib/lkjmc/incoming/{artifact}"),
                    )
                    .await?;
                let fresh = self.client.request(&format!("/internal/v1/jobs/{id}/context"), Some(json!({"lease_token":job["lease_token"]}))).await?;
                ensure!(fresh["rejected"].is_null(), "Artifact authorization changed before installation");
                self.incus.helper(&binding,"install",json!({"job_id":id,"artifact_id":artifact,"sha256":a["sha256"],"kind":a["kind"],"path":job["payload"]["path"],"storage_mib":server["storage_mib"],"reconcile_only":fresh["server"]["reconcile_only"]==true})).await
                }.await;
                if server["inspection"].is_null() {
                    self.incus.power(&binding, false).await?;
                }
                let result = result?;
                ensure!(
                    result["effect"] == "committed"
                        && result["path"] == job["payload"]["path"]
                        && result["sha256"] == a["sha256"],
                    "The guest artifact receipt does not match the requested exact destination and digest."
                );
                result
            }
            "server.import" => self.import_server(job, &binding, server).await?,
            "server.backup" => self.backup(job, &binding, server).await?,
            "official.backup" => self.official_backup(job, &binding, server).await?,
            "official.backup.prune" => self.prune_backup(job, &binding, &context["backup"]).await?,
            _ => anyhow::bail!("Unknown host operation; no implicit success"),
        };
        // What a server logged can be about anybody: Core keeps it for a day, this host not at all.
        let mut kept = result.clone();
        if kind == "server.console"
            && let Some(kept) = kept.as_object_mut()
        {
            kept.remove("output");
        }
        attempt.finish(&self.store, &kept).await?;
        self.store
            .write("jobs", id, &json!({"phase":if result["effect"]=="uncertain" {"delivery_unknown"} else if result["effect"]=="rolled_back" {"rolled_back"} else {"committed"},"result":kept}))?;
        Ok(result)
    }
    pub(crate) fn binding(&self, id: Uuid) -> Result<Binding> {
        if let Some(binding) = self.config.trusted_servers.get(&id) {
            return Ok(binding.clone());
        }
        self.store
            .read("bindings", id)?
            .context("No managed VM binding exists for this server")
    }
    fn preset(&self, server: &Value) -> Option<&crate::config::Preset> {
        self.config.presets.iter().find(|p| {
            server["software"] == p.software
                && server["version"] == p.version
                && (server["runtime"].is_null()
                    || serde_json::to_value(p).ok().as_ref() == Some(&server["runtime"]))
                && (!server["runtime"].is_null()
                    || p.software == "paper"
                        && p.launch == crate::server_runtime::Launch::Jar
                        && !p.required_client_mods
                        && p.components.is_empty())
        })
    }
    async fn create(&self, server: &Value) -> Result<Binding> {
        ensure!(
            server["kind"] == "custom",
            "Host creation is limited to tenant VMs"
        );
        let id = uid(server, "id")?;
        ensure!(
            self.config.development
                || server["storage_mib"]
                    .as_i64()
                    .is_some_and(|size| size >= crate::hosting_limits::MIN_SERVER_STORAGE_MIB),
            "Servers need at least 16384 MiB of storage."
        );
        self.capacity(server, true).await?;
        let preset = self.preset(server);
        ensure!(
            preset.is_some() || server["software"] == "custom",
            "このバージョンのプリセットをホストに準備する必要があります。"
        );
        // Legacy creates must replay the old bootstrap and jar-install receipts.
        // A catalogue match alone must not upgrade their provisioning contract.
        let runtime = preset.filter(|_| !server["runtime"].is_null());
        if let Some(runtime) = runtime
            && (!self.config.development || runtime.required_client_mods)
        {
            ensure!(
                server["memory_mib"]
                    .as_u64()
                    .is_some_and(|m| m >= u64::from(runtime.memory_profile.memory_mib()))
                    && server["cpu_millis"]
                        .as_u64()
                        .is_some_and(|c| c >= u64::from(runtime.memory_profile.cpu_millis())),
                "Runtime resource profile is undersized"
            );
            runtime.command(server["memory_mib"].as_u64().unwrap() as u32)?;
        }
        let binding = self.reserve_binding(id)?;
        // Inspect the complete list so that a transport failure cannot be mistaken for absence.
        let all = self
            .incus
            .json(&binding.project, &["list".into(), "--format=json".into()])
            .await?;
        if !all
            .as_array()
            .context("Invalid instance inventory")?
            .iter()
            .any(|v| v["name"] == binding.instance)
        {
            let cpu = Resources::requested(server)?.cpu;
            let args = vec![
                "init".into(),
                self.config.image_fingerprint.clone(),
                binding.instance.clone(),
                "--vm".into(),
                "--profile".into(),
                self.config.tenant_profile.clone(),
                "--storage".into(),
                self.config.storage_pool.clone(),
                "--config".into(),
                format!("limits.memory={}MiB", server["memory_mib"]),
                "--config".into(),
                format!("limits.cpu={cpu}"),
                "--config".into(),
                format!("user.lkjmc.server-id={id}"),
                "--config".into(),
                "user.lkjmc.scope=rebuild".into(),
                "--config".into(),
                "boot.autostart=false".into(),
                "--device".into(),
                format!("root,size={}MiB", server["storage_mib"]),
                "--device".into(),
                format!("eth0,ipv4.address={}", binding.address),
                "--device".into(),
                "eth0,security.mac_filtering=true".into(),
                "--device".into(),
                "eth0,security.ipv4_filtering=true".into(),
                "--device".into(),
                "eth0,security.ipv6_filtering=true".into(),
                "--device".into(),
                "eth0,security.port_isolation=true".into(),
            ];
            self.incus.run(&binding.project, &args, None).await?;
        }
        self.ensure_guest(&binding, server).await?;
        let helper = self.store.root.join("guest.py");
        atomic(&helper, include_bytes!("../../../ops/guest/guest.py"))?;
        self.incus
            .push(&binding, &helper, "/usr/local/lib/lkjmc/guest.py")
            .await?;
        let policy = self.store.root.join("managed-paths.json");
        atomic(
            &policy,
            include_bytes!("../../../ops/guest/managed-paths.json"),
        )?;
        self.incus
            .push(&binding, &policy, "/usr/local/lib/lkjmc/managed-paths.json")
            .await?;
        let secret = if preset.is_some_and(|p| !p.required_client_mods) {
            std::fs::read_to_string(&self.config.forwarding_secret_file)?
        } else {
            String::new()
        };
        self.incus.helper(&binding,"bootstrap",json!({"server_id":id,"software":server["software"],"memory_mib":server["memory_mib"],"java":preset.map(|p|p.java).unwrap_or(25),"runtime":runtime,"forwarding_secret":secret.trim()})).await?;
        self.incus
            .helper(&binding, "inspection_ready", json!({}))
            .await?;
        self.inspection_config(
            &binding,
            "user.lkjmc.inspection-helper",
            &crate::inspection::helper_version(),
        )
        .await?;
        if let Some(preset) = preset {
            let artifact = Uuid::from_u128(id.as_u128() ^ 0x314d35e211064a349f28104baeee0101);
            let file = self.store.root.join("downloads").join(artifact.to_string());
            self.download(
                &preset.url,
                false,
                &preset.sha256,
                1024 * 1024 * 1024,
                &file,
            )
            .await?;
            self.incus
                .push(
                    &binding,
                    &file,
                    &format!("/var/lib/lkjmc/incoming/{artifact}"),
                )
                .await?;
            if runtime.is_none() {
                self.incus.helper(&binding,"install",json!({"job_id":artifact,"artifact_id":artifact,"sha256":preset.sha256,"kind":"jar","path":"server.jar","storage_mib":server["storage_mib"]})).await?;
            } else {
                self.incus.helper(&binding,"runtime_build",json!({"job_id":artifact,"artifact_id":artifact,"sha256":preset.sha256,"runtime":preset})).await?;
            }
            for (index, component) in preset
                .components
                .iter()
                .enumerate()
                .filter(|_| runtime.is_some())
            {
                let component_id = Uuid::from_u128(artifact.as_u128() ^ (index as u128 + 1));
                let file = self
                    .store
                    .root
                    .join("downloads")
                    .join(component_id.to_string());
                self.download(
                    &component.url,
                    false,
                    &component.sha256,
                    64 * 1024 * 1024,
                    &file,
                )
                .await?;
                self.incus
                    .push(
                        &binding,
                        &file,
                        &format!("/var/lib/lkjmc/incoming/{component_id}"),
                    )
                    .await?;
                self.incus.helper(&binding,"runtime_component",json!({"job_id":component_id,"artifact_id":component_id,"sha256":component.sha256,"path":component.path})).await?;
            }
        }
        self.incus.power(&binding, false).await?;
        Ok(binding)
    }
    async fn capacity(&self, server: &Value, creating: bool) -> Result<()> {
        let requested = Resources::requested(server)?;
        let observed;
        if server["kind"] == "custom" {
            let (servers, instances, bindings) = self.tenants().await?;
            observed = instances
                .iter()
                .find(|i| i["expanded_config"]["user.lkjmc.server-id"] == server["id"])
                .cloned();
            let usage = capacity::tenant_usage(
                &servers,
                &instances,
                &bindings.iter().map(|b| b.server_id).collect(),
                Some(server),
            )?;
            ensure!(
                usage.storage <= u128::from(self.config.max_tenant_storage_mib) * u128::from(MIB),
                capacity::WaitReason::DiskAllocation
            );
            ensure!(
                usage.memory <= u128::from(self.config.max_tenant_memory_mib) * u128::from(MIB),
                capacity::WaitReason::MemoryBudget
            );
            ensure!(
                usage.cpu <= u128::from(self.config.max_tenant_cpu),
                capacity::WaitReason::CpuBudget
            );
        } else {
            let binding = self.binding(uid(server, "id")?)?;
            let instance = self.incus.instance(&binding).await?;
            self.incus.verify(&binding, &instance)?;
            observed = Some(instance);
        }
        let allocated = observed.as_ref().map(Resources::instance).transpose()?;
        if observed.as_ref().is_none_or(|i| i["status"] == "Stopped") {
            let memory = requested
                .memory
                .max(allocated.map(|r| r.memory).unwrap_or(0));
            ensure!(
                capacity::available_memory()?
                    >= memory + u128::from(self.config.host_memory_reserve_mib) * u128::from(MIB),
                capacity::WaitReason::MemoryAvailable
            );
        }
        capacity::preserve_pool(
            &self.config.storage_pool_path,
            self.config.pool_free_reserve_mib,
            if creating && observed.is_none() {
                requested.storage
            } else {
                0
            },
        )?;
        capacity::archive_available(&self.store.root, self.config.max_archive_mib)?;
        Ok(())
    }
    pub(crate) async fn file_guest(&self, b: &Binding, server: &Value) -> Result<()> {
        if server["inspection"].is_null() {
            // A pre-upgrade guest could auto-start Minecraft on this temporary boot.
            let instance = self.incus.instance(b).await?;
            self.incus.verify(b, &instance)?;
            ensure!(
                instance["expanded_config"]["user.lkjmc.inspection-helper"]
                    == crate::inspection::helper_version(),
                "File operations require the reviewed disabled-autostart guest upgrade"
            );
            return self.ensure_guest(b, server).await;
        }
        ensure!(
            self.incus.instance(b).await?["status"] == "Running",
            "The inspection guest is not ready; close and reopen files"
        );
        self.incus.helper(b, "inspection_ready", json!({})).await?;
        Ok(())
    }
    pub(crate) async fn ensure_guest(&self, b: &Binding, server: &Value) -> Result<()> {
        // Includes temporary boots for mutations and resumes after backups.
        self.capacity(server, false).await?;
        self.incus.power(b, true).await?;
        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            match self.incus.exec(b, &["/usr/bin/true".into()], None).await {
                Ok(_) => return Ok(()),
                Err(e) => {
                    if Instant::now() > deadline {
                        return Err(e).context("VM agent did not become ready");
                    }
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
        }
    }
    async fn start(&self, b: &Binding, server: &Value) -> Result<()> {
        let began = Instant::now();
        self.ensure_guest(b, server).await?;
        if b.custom {
            self.upgrade_helper(b).await?;
        }
        if server["import_state"] == "verified" {
            self.incus
                .helper(
                    b,
                    "import_release",
                    json!({"job_id":server["import_job_id"]}),
                )
                .await?;
        }

        ensure!(
            server["inspection"].is_null(),
            "Close file inspection before starting Minecraft"
        );
        if let Some(mut session) = self
            .store
            .read::<crate::inspection::Session>("inspections", b.server_id)?
        {
            session.closed = true;
            self.store.write("inspections", b.server_id, &session)?;
            self.inspection_config(b, "user.lkjmc.inspection-id", "")
                .await?;
        }
        if self.incus.helper(b, "status", json!({})).await?["active"] != true {
            self.incus
                .helper(b, "inspection_release", json!({}))
                .await?;
        }
        if server["settings_revision"].as_i64().unwrap_or(0) > 0 {
            self.incus
                .helper(
                    b,
                    "settings_apply",
                    json!({"revision":server["settings_revision"],"settings":server["settings"]}),
                )
                .await?;
        }
        self.incus.helper(b, "start", json!({})).await?;
        let class = server
            .get("runtime")
            .filter(|r| !r.is_null())
            .map(|r| serde_json::from_value::<crate::server_runtime::Runtime>(r.clone()))
            .transpose()?
            .map(|r| r.startup)
            .unwrap_or_default();
        let deadline = began + Duration::from_secs(class.timeout_seconds());
        loop {
            let status = self.incus.helper(b, "status", json!({})).await?;
            let phase = class.state(
                status["elapsed_seconds"].as_u64().unwrap_or(0),
                status["active"] == true,
                helper_ready(&status),
            );
            if matches!(
                phase,
                crate::server_runtime::StartupState::Failed
                    | crate::server_runtime::StartupState::TimedOut
            ) {
                return Err(StartupFailure(
                    "Minecraft exited or exceeded its startup deadline; inspect the console logs",
                )
                .into());
            }
            if (helper_ready(&status) || !b.custom) && probe::minecraft(b.address).await.is_ok() {
                if b.custom {
                    self.game_rules(b, server).await;
                    return Ok(());
                }
                let projection = self.client.request("/internal/v1/projection", None).await?;
                if projection["servers"]
                    .as_array()
                    .context("Missing registry")?
                    .iter()
                    .any(|s| {
                        s["id"] == server["id"]
                            && s["observed"] == "running"
                            && s["capabilities"]["adapter_ready"] == true
                    })
                {
                    return Ok(());
                }
            }
            if Instant::now() >= deadline {
                return Err(StartupFailure("Minecraft did not become ready before its startup deadline; inspect the console logs").into());
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }
    /// Minecraft 1.21.9 ignores the `pvp`, `spawn-monsters` and `allow-nether`
    /// properties; game rules saved in the world replaced them. After a ready start,
    /// send the saved values once per settings revision through the console, so a
    /// rule changed in game afterwards stands until the next saved revision.
    /// A failure leaves the server running and retries on the next start.
    async fn game_rules(&self, b: &Binding, server: &Value) {
        let revision = server["settings_revision"].as_i64().unwrap_or(0);
        let lines = game_rule_lines(
            server["version"].as_str().unwrap_or(""),
            &server["settings"]["properties"],
        );
        if revision < 1 || lines.is_empty() {
            return;
        }
        let applied = async {
            let marker: Option<Value> = self.store.read("game_rules", b.server_id)?;
            if marker.is_some_and(|m| m["revision"].as_i64() >= Some(revision)) {
                return Ok(());
            }
            let authorized = format!(
                "unix:{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)?
                    .as_secs()
            );
            for line in &lines {
                check_effect_lease()?;
                let result = self
                    .incus
                    .helper(
                        b,
                        "console",
                        json!({"job_id":Uuid::new_v4(),"line":line,"lease_token":Uuid::new_v4(),"authorized_at":authorized}),
                    )
                    .await?;
                ensure!(
                    result["effect"] == "committed",
                    "The guest console did not confirm a game rule"
                );
            }
            self.store
                .write("game_rules", b.server_id, &json!({"revision":revision}))
        }
        .await;
        if let Err(error) = applied {
            tracing::warn!(server = %b.server_id, revision, error = %format!("{error:#}"), "Saved game rules were not applied; retrying on the next start");
        }
    }
    async fn stop(&self, b: &Binding) -> Result<()> {
        let instance = self.incus.instance(b).await?;
        self.incus.verify(b, &instance)?;
        if instance["status"] == "Stopped" {
            return Ok(());
        }
        self.incus.helper(b, "stop", json!({})).await?;
        self.incus.power(b, false).await?;
        Ok(())
    }
    fn create_result(b: &Binding, server: &Value, preset: Option<&crate::config::Preset>) -> Value {
        // Called only after provisioning has verified the selected preset. Ordinary
        // start/stop/restore results cannot establish new legacy ingress grants.
        if server["runtime"].is_null()
            && let Some(preset) = preset
        {
            return Self::status_result(b, "stopped", &json!({"runtime":preset}));
        }
        Self::status_result(b, "stopped", server)
    }
    fn status_result(b: &Binding, state: &str, server: &Value) -> Value {
        let mut result =
            json!({"effect":"committed","observed":state,"address":format!("{}:25565",b.address)});
        if b.custom {
            if let Ok(runtime) =
                serde_json::from_value::<crate::server_runtime::Runtime>(server["runtime"].clone())
            {
                let mut capabilities = runtime.capabilities();
                // Keep mutable owner metadata and the ingress allocation in Core.
                for key in ["description", "category", "modpack", "direct_address"] {
                    capabilities.as_object_mut().unwrap().remove(key);
                }
                result["capabilities"] = capabilities;
            } else if server["runtime"].is_null() {
                // Pre-descriptor guests keep their already verified ingress flags.
                // A missing descriptor is not evidence that their proxy setup changed.
                result["capabilities"] = json!({"official_progression":false,"isolated_vm":true});
            } else {
                result["capabilities"] = json!({"proxy_join":false,"vanilla_client":false,"bedrock":false,"official_progression":false,"isolated_vm":true});
            }
        }
        result
    }
    async fn backup(&self, job: &Value, b: &Binding, server: &Value) -> Result<Value> {
        ensure!(
            b.custom,
            "Trusted official state requires the official backup barrier"
        );
        let backup = uid(&job["payload"], "backup_id")?;
        let checkpoint = self.store.backup_receipt(backup);
        if checkpoint.exists() {
            let previous: Value = serde_json::from_slice(&std::fs::read(&checkpoint)?)?;
            if previous.get("result").is_some() {
                let mut result = previous["result"].clone();
                if previous["resume"] == true && self.should_resume(b.server_id).await? {
                    self.resume_after_backup(b, server, &mut result).await?;
                }
                return Ok(result);
            }
        }
        let archive = self.store.backups.join(format!("{backup}.tar.gz"));
        if !archive.exists() {
            discard_partial(&archive)?;
            if !self.backup_fits(b).await? {
                return self.decline_backup(b, server, backup, &checkpoint).await;
            }
        }
        let resume = if checkpoint.exists() {
            serde_json::from_slice::<Value>(&std::fs::read(&checkpoint)?)?["resume"]
                .as_bool()
                .unwrap_or(false)
        } else {
            let value = server["desired"] == "running";
            atomic(&checkpoint, &serde_json::to_vec(&json!({"resume":value}))?)?;
            value
        };
        self.stop(b).await?;
        let mut result = self
            .export(b, backup, server["backup_limit_mib"].as_u64())
            .await?;
        result["configuration"] = json!({"name":server["name"],"software":server["software"],"version":server["version"],"runtime":server["runtime"],"capabilities":crate::server_runtime::legacy_ingress_capabilities(&server["capabilities"]),"memory_mib":server["memory_mib"],"cpu_millis":server["cpu_millis"],"storage_mib":server["storage_mib"],"settings":server.get("settings").cloned().unwrap_or(json!({})),"settings_revision":server["settings_revision"].as_i64().unwrap_or(0),"settings_applied_revision":server["settings_applied_revision"].as_i64().unwrap_or(0)});
        atomic(
            &checkpoint,
            &serde_json::to_vec(&json!({"resume":resume,"result":result}))?,
        )?;
        if resume && self.should_resume(b.server_id).await? {
            self.resume_after_backup(b, server, &mut result).await?;
        }
        Ok(result)
    }
    /// The archive is already durable. A game that cannot start again must not hold
    /// the backup in an automatic retry loop, so roll back like an ordinary start.
    async fn resume_after_backup(
        &self,
        b: &Binding,
        server: &Value,
        result: &mut Value,
    ) -> Result<()> {
        match self.start(b, server).await {
            Ok(()) => {
                result["resumed_settings_revision"] = server["settings_revision"].clone();
            }
            Err(error) if error.is::<StartupFailure>() => {
                check_effect_lease()?;
                self.stop(b).await.context(
                    "Startup after backup failed and stopping the VM requires reconciliation",
                )?;
                tracing::warn!(%error, "Minecraft did not resume after backup; the VM was stopped");
                result["resume_rolled_back"] = json!(true);
            }
            Err(error) => return Err(error),
        }
        Ok(())
    }
    async fn download(
        &self,
        url: &str,
        internal: bool,
        expected: &str,
        limit: u64,
        path: &std::path::Path,
    ) -> Result<()> {
        if path.exists() && file_hash(path).await? == expected {
            return Ok(());
        }
        // A failed transfer is not a completed backup. Discard only its known
        // temporary path; retain every verified artifact and its receipt.
        let temporary = path.with_extension("part");
        if temporary.exists() {
            std::fs::remove_file(&temporary)?;
        }
        let backup = path.starts_with(&self.store.backups);
        let root = if backup {
            self.archive_root()
        } else {
            &self.store.root
        };
        ensure!(
            limit <= capacity::archive_available(root, self.config.max_archive_mib)?,
            "ダウンロードを保存する容量が不足しています。"
        );
        if backup && self.config.backup_dir.is_some() {
            capacity::preserve_pool(&self.store.backups, 0, u128::from(limit))?;
        } else {
            capacity::preserve_pool(
                &self.config.storage_pool_path,
                self.config.pool_free_reserve_mib,
                u128::from(limit),
            )?;
        }
        self.client
            .download(url, internal, expected, limit, path)
            .await
    }
    async fn export(&self, b: &Binding, backup: Uuid, allowance_mib: Option<u64>) -> Result<Value> {
        ensure!(
            self.incus.instance(b).await?["status"] == "Stopped",
            "VM must remain stopped throughout export"
        );
        let archive = self.store.backups.join(format!("{backup}.tar.gz"));
        if !archive.exists() {
            discard_partial(&archive)?;
            // The official state is frozen by now, and only finishing the backup releases it.
            ensure!(
                !b.custom || self.backup_fits(b).await?,
                capacity::WaitReason::DiskAllocation
            );
        }
        let snapshot = format!("b-{backup}");
        if !self.has_snapshot(b, &snapshot).await? {
            self.incus
                .run(
                    &b.project,
                    &[
                        "snapshot".into(),
                        "create".into(),
                        b.instance.clone(),
                        snapshot.clone(),
                    ],
                    None,
                )
                .await?;
        }
        if !archive.exists() {
            let temporary = archive.with_extension("partial");
            // Incus streams the export to us: nothing is staged on the guest pool.
            let available =
                capacity::archive_available(self.archive_root(), self.config.max_archive_mib)?;
            let limit = capacity::backup_limit(allowance_mib, available)?;
            self.incus.export(b, &temporary, limit).await?;
            File::open(&temporary)?.sync_all()?;
            std::fs::rename(temporary, &archive)?;
            File::open(&self.store.backups)?.sync_all()?;
        }
        let result = json!({"effect":"committed","verified":true,"backup_id":backup,"server_id":b.server_id,"snapshot":snapshot,"sha256":file_hash(&archive).await?,"bytes":std::fs::metadata(&archive)?.len()});
        Ok(result)
    }
    async fn official_backup(&self, job: &Value, b: &Binding, server: &Value) -> Result<Value> {
        ensure!(
            !b.custom && server["kind"] == "official",
            "Only the trusted official instance can enter the official backup barrier"
        );
        let id = uid(job, "id")?;
        let backup = uid(&job["payload"], "backup_id")?;
        let path = self.store.backup_receipt(backup);
        let mut checkpoint = if path.exists() {
            serde_json::from_slice::<Value>(&std::fs::read(&path)?)?
        } else {
            // Later attempts may already have frozen the official state, and must recover it.
            if !self.backup_fits(b).await? {
                return Err(crate::incus::GuestFailure::system(NO_BACKUP_ROOM, true).into());
            }
            json!({"resume":server["desired"]=="running"})
        };
        atomic(&path, &serde_json::to_vec(&checkpoint)?)?;
        let route = format!("/internal/v1/jobs/{id}/backup");
        if checkpoint.get("result").is_none() {
            self.stop(b).await?;
            self.client.request("/internal/v1/observations",Some(json!({"server_id":b.server_id,"observed":"stopped","players":0,"metrics":{"backup_id":backup}}))).await?;
            let mut step = self
                .client
                .effect_request(
                    &route,
                    Some(json!({"lease_token":job["lease_token"],"action":"freeze"})),
                )
                .await?;
            ensure!(
                step["phase"] != "released",
                "Core already released this backup but the host archive receipt is absent; reconcile the stored files"
            );
            while step["phase"] != "dumped" {
                step = self
                    .client
                    .effect_request(
                        &route,
                        Some(json!({"lease_token":job["lease_token"],"action":"dump"})),
                    )
                    .await?;
                if let Some(error) = step["error"].as_str() {
                    anyhow::bail!("DB保存を回復中です: {error}");
                }
                if step["phase"] != "dumped" {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
            let database = step["database_manifest"].clone();
            self.download(
                &format!("/internal/v1/official-backups/{backup}/database"),
                true,
                string(&database, "sha256")?,
                database["bytes"]
                    .as_u64()
                    .context("Missing database size")?,
                &self.store.backups.join(format!("{backup}.dump")),
            )
            .await?;
            let world = self.export(b, backup, None).await?;
            checkpoint["result"] = json!({"effect":"committed","verified":true,"backup_id":backup,"database":database,"world":world,"consistency":"stopped-world-and-frozen-official-state","restore_tested":false});
            // Both artifacts and this receipt are durable before Core can unfreeze.
            atomic(&path, &serde_json::to_vec(&checkpoint)?)?;
        }
        let result = checkpoint["result"].clone();
        self.client.effect_request(&route,Some(json!({"lease_token":job["lease_token"],"action":"release","world_manifest":result["world"]}))).await?;
        if checkpoint["resume"] == true && self.should_resume(b.server_id).await? {
            self.start(b, server).await?;
        }
        Ok(result)
    }
    async fn should_resume(&self, id: Uuid) -> Result<bool> {
        let projection = self.client.request("/internal/v1/projection", None).await?;
        Ok(projection["servers"]
            .as_array()
            .context("Missing registry")?
            .iter()
            .any(|s| s["id"] == id.to_string() && s["desired"] == "running"))
    }
    async fn prune_backup(&self, job: &Value, b: &Binding, backup: &Value) -> Result<Value> {
        ensure!(
            !b.custom
                && backup["kind"] == "official"
                && backup["state"] == "pruning"
                && backup["pinned"] == false,
            "Only an authorized official backup generation can be removed"
        );
        let id = uid(backup, "id")?;
        let job_id = uid(job, "id")?;
        ensure!(
            backup["prune_job_id"] == job["id"] && backup["server_id"] == b.server_id.to_string(),
            "Backup retention target mismatch"
        );
        let snapshot = format!("b-{id}");
        let exists = self.has_snapshot(b, &snapshot).await?;
        let manifest = &backup["manifest"];
        ensure!(
            exists || crate::retention::intent(&self.store, id, job_id, b.server_id, manifest)?,
            "Snapshot is absent before deletion was prepared; reconcile this backup"
        );
        crate::retention::prepare(&self.store, id, job_id, b.server_id, manifest).await?;
        if exists {
            self.delete_snapshot(b, snapshot).await?;
        }
        check_effect_lease()?;
        crate::retention::remove_files(&self.store, id, job_id, b.server_id, manifest)?;
        let receipt = self
            .client
            .effect_request(
                &format!("/internal/v1/jobs/{job_id}/backup-prune"),
                Some(json!({"lease_token":job["lease_token"]})),
            )
            .await?;
        ensure!(
            receipt["database_deleted"] == true && receipt["backup_id"] == id.to_string(),
            "Core database copy still awaits deletion"
        );
        Ok(
            json!({"effect":"committed","backup_id":id,"server_id":b.server_id,"host_deleted":true,"database_deleted":true}),
        )
    }
    async fn delete_server(&self, job: &Value, server: &Value, management: Value) -> Result<Value> {
        let job_id = uid(job, "id")?;
        let server_id = uid(server, "id")?;
        ensure!(
            server["kind"] == "custom"
                && server["desired"] == "stopped"
                && server["delete_job_id"] == job["id"],
            "Deletion target changed"
        );
        let saved = self.store.read::<Value>("deletions", server_id)?;
        let binding = if let Some(saved) = &saved {
            ensure!(
                saved["job_id"] == job["id"],
                "Another deletion owns this guest"
            );
            serde_json::from_value::<Binding>(saved["binding"].clone())?
        } else {
            self.binding(server_id)?
        };
        ensure!(
            binding.custom && binding.server_id == server_id,
            "Only the owned tenant guest can be deleted"
        );
        let inventory = self
            .incus
            .json(&binding.project, &["list".into(), "--format=json".into()])
            .await?;
        let instance = inventory
            .as_array()
            .context("Invalid Incus inventory")?
            .iter()
            .find(|v| v["name"] == binding.instance);
        if let Some(instance) = instance {
            self.incus.verify(&binding, instance)?;
        }
        let attempt = crate::management::Attempt::prepare(
            &self.store,
            management,
            job,
            server,
            json!({"inventory":inventory,"binding":binding}),
        )
        .await?;
        let prepared = if let Some(saved) = saved {
            saved
        } else {
            ensure!(
                instance.is_some(),
                "Absent guest has no durable deletion intent; reconcile before proceeding"
            );
            if job["payload"]["skip_backup"] != true {
                let id = uid(&job["payload"], "backup_id")?;
                let archive = self.store.backups.join(format!("{id}.tar.gz"));
                if !archive.exists() && !self.backup_fits(&binding).await? {
                    let receipt = self.store.backup_receipt(id);
                    return self.decline_backup(&binding, server, id, &receipt).await;
                }
            }
            self.stop(&binding).await?;
            let backup = if job["payload"]["skip_backup"] == true {
                Value::Null
            } else {
                self.backup(job, &binding, server).await?
            };
            let saved = json!({"job_id":job_id,"binding":binding,"backup":backup});
            self.store.write("deletions", server_id, &saved)?;
            saved
        };
        if job["payload"]["skip_backup"] != true {
            let id = uid(&job["payload"], "backup_id")?;
            let archive = self.store.backups.join(format!("{id}.tar.gz"));
            ensure!(
                prepared["backup"]["verified"] == true
                    && prepared["backup"]["backup_id"] == json!(id)
                    && file_hash(&archive).await? == string(&prepared["backup"], "sha256")?,
                "Final backup is not verified"
            );
        }
        if instance.is_some() {
            self.stop(&binding).await?;
            self.incus
                .verify(&binding, &self.incus.instance(&binding).await?)?;
            self.incus
                .run(
                    &binding.project,
                    &["delete".into(), binding.instance.clone()],
                    None,
                )
                .await?;
        }
        let after = self
            .incus
            .json(&binding.project, &["list".into(), "--format=json".into()])
            .await?;
        ensure!(
            !after
                .as_array()
                .context("Invalid Incus inventory")?
                .iter()
                .any(|v| v["name"] == binding.instance
                    || v["expanded_config"]["user.lkjmc.server-id"] == json!(server_id)),
            "Guest resources remain after deletion"
        );
        for group in ["bindings", "inspections"] {
            let path = self
                .store
                .root
                .join(group)
                .join(format!("{server_id}.json"));
            match std::fs::remove_file(path) {
                Ok(()) => File::open(self.store.root.join(group))?.sync_all()?,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
                Err(error) => return Err(error.into()),
            }
        }
        let result = json!({"effect":"committed","deleted":true,"server_id":server_id,"observed":"stopped","backup":prepared["backup"]});
        attempt.finish(&self.store, &result).await?;
        self.store.write(
            "jobs",
            job_id,
            &json!({"phase":"committed","result":result}),
        )?;
        Ok(result)
    }
    async fn restore_binding(&self, server: &Value) -> Result<Binding> {
        self.capacity(server, true).await?;
        self.reserve_binding(uid(server, "id")?)
    }
    fn reserve_binding(&self, id: Uuid) -> Result<Binding> {
        if let Some(binding) = self.store.read::<Binding>("bindings", id)? {
            return Ok(binding);
        }
        let bindings = self.store.all::<Binding>("bindings")?;
        let address = *self
            .config
            .addresses
            .iter()
            .find(|address| !bindings.iter().any(|b| b.address == **address))
            .context(capacity::WaitReason::AddressPool)?;
        let binding = Binding {
            server_id: id,
            project: self.config.tenant_project.clone(),
            instance: format!("lkjmc-server-{id}"),
            address,
            custom: true,
        };
        self.store.write("bindings", id, &binding)?;
        Ok(binding)
    }
    async fn restore(
        &self,
        job: &Value,
        b: &Binding,
        server: &Value,
        backup: &Value,
    ) -> Result<Value> {
        ensure!(
            b.custom && server["desired"] == "stopped" && server["import_state"] != "pending",
            "Restore requires a separate stopped tenant"
        );
        let id = uid(&job["payload"], "backup_id")?;
        let source = uid(&job["payload"], "source_server_id")?;
        ensure!(
            source != b.server_id && backup["manifest"]["server_id"] == json!(source),
            "Restore must not overwrite its source"
        );
        let archive = self.store.backups.join(format!("{id}.tar.gz"));
        ensure!(
            file_hash(&archive).await? == string(&backup["manifest"], "sha256")?,
            "Backup hash does not match"
        );
        let intent = json!({"job_id":job["id"],"backup_id":id,"sha256":backup["manifest"]["sha256"],"binding":b});
        let saved = self.store.read::<Value>("restores", b.server_id)?;
        if let Some(saved) = &saved {
            ensure!(*saved == intent, "Restore intent changed");
        }
        let all = self
            .incus
            .json(&b.project, &["list".into(), "--format=json".into()])
            .await?;
        let existing = all
            .as_array()
            .context("Invalid Incus inventory")?
            .iter()
            .find(|v| v["name"] == b.instance);
        if let Some(existing) = existing {
            ensure!(
                saved.is_some()
                    && existing["expanded_config"]["user.lkjmc.restore-job"] == job["id"],
                "Existing guest is not owned by this restore"
            );
            self.incus.verify(b, existing)?;
        } else {
            // The disk can have filled up since the first check, or since an earlier attempt.
            ensure!(
                self.import_fits(&archive)?,
                capacity::WaitReason::DiskAllocation
            );
            if saved.is_none() {
                self.store.write("restores", b.server_id, &intent)?;
            }
            let raw = b.server_id.as_bytes();
            let mac = format!(
                "02:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
                raw[0], raw[1], raw[2], raw[3], raw[4]
            );
            self.incus
                .run(
                    &b.project,
                    &[
                        "import".into(),
                        archive.to_string_lossy().into_owned(),
                        b.instance.clone(),
                        "--storage".into(),
                        self.config.storage_pool.clone(),
                        "--config".into(),
                        format!("user.lkjmc.server-id={}", b.server_id),
                        "--config".into(),
                        format!(
                            "user.lkjmc.restore-job={}",
                            job["id"].as_str().context("Missing restore job")?
                        ),
                        "--config".into(),
                        "boot.autostart=false".into(),
                        "--device".into(),
                        format!("eth0,ipv4.address={}", b.address),
                        "--device".into(),
                        format!("eth0,hwaddr={mac}"),
                    ],
                    None,
                )
                .await?;
        }
        let restored = self.incus.instance(b).await?;
        self.incus.verify(b, &restored)?;
        // This root-managed marker is published only after the helper upgrade
        // disables autostart. Historical hashes are valid for a restore boot;
        // the helper bytes will be upgraded before any reconciliation call.
        ensure!(
            restored["expanded_config"]["user.lkjmc.inspection-helper"]
                .as_str()
                .is_some_and(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit())),
            "Restore reconciliation requires a disabled-autostart guest snapshot"
        );
        // A retry may find our temporary inspection boot still running.
        self.incus.power(b, false).await?;
        // A snapshot can contain an older verified import's start barrier while
        // Core references a later import. Reconcile the snapshot's own receipt
        // only here, under the authorized restore, never during ordinary start.
        let reconciled = async {
            self.ensure_guest(b, server).await?;
            self.upgrade_helper(b).await?;
            self.incus.helper(b, "inspection_ready", json!({})).await?;
            self.incus
                .helper(b, "import_restore_release", json!({}))
                .await?;
            Ok::<(), anyhow::Error>(())
        }
        .await;
        self.incus.power(b, false).await?;
        reconciled?;
        let mut result = Self::status_result(b, "stopped", server);
        result["server_id"] = json!(b.server_id);
        result["source_server_id"] = json!(source);
        result["backup_id"] = json!(id);
        result["restored_new"] = json!(true);
        Ok(result)
    }
    pub async fn observe(&self) -> Result<()> {
        let mut bindings = self.store.all::<Binding>("bindings")?;
        bindings.extend(self.config.trusted_servers.values().cloned());
        for b in bindings {
            let instance = match self.incus.instance(&b).await {
                Ok(v) => v,
                Err(e) => {
                    tracing::warn!(server=%b.server_id,error=%e,"Cannot observe instance");
                    continue;
                }
            };
            if let Err(e) = self.incus.verify(&b, &instance) {
                tracing::warn!(server=%b.server_id,error=%e,"Instance isolation verification failed");
                continue;
            }
            let running = instance["status"] == "Running";
            let machine = match instance["status"].as_str() {
                Some("Running") => "running",
                Some("Stopped") => "stopped",
                _ => "unknown",
            };
            if !b.custom && running {
                self.client.request("/internal/v1/observations", Some(json!({"server_id":b.server_id,"machine_observed":machine,"metrics":{"instance":b.instance}}))).await?;
                continue;
            } // The trusted Paper adapter owns readiness and player counts.
            let ping = if running {
                probe::minecraft(b.address).await.ok()
            } else {
                None
            };
            let players = ping
                .as_ref()
                .and_then(|p| p["players"]["online"].as_i64())
                .unwrap_or(0)
                .clamp(0, 1_000_000);
            let inspecting = self
                .store
                .read::<crate::inspection::Session>("inspections", b.server_id)?
                .is_some_and(|s| !s.closed);
            let stopped_guest = running
                && inspecting
                && self
                    .incus
                    .helper(&b, "inspection_ready", json!({}))
                    .await
                    .is_ok();
            let game = if running && !stopped_guest {
                self.incus.helper(&b, "status", json!({})).await.ok()
            } else {
                None
            };
            let observed = runtime_observed(running, stopped_guest, ping.is_some(), game.as_ref());
            self.client.request("/internal/v1/observations",Some(json!({"server_id":b.server_id,"machine_observed":machine,"observed":observed,"players":players,"metrics":{"instance":b.instance,"isolated_vm":b.custom,"minecraft_status":ping,"memory":instance["state"]["memory"],"cpu":instance["state"]["cpu"]}}))).await?;
        }
        Ok(())
    }
}
fn rejected(context: &Value) -> Option<String> {
    let value = context.get("rejected").filter(|v| !v.is_null())?;
    Some(
        value
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| value.to_string()),
    )
}
fn uid(value: &Value, key: &str) -> Result<Uuid> {
    Ok(string(value, key)?.parse()?)
}
fn string<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value[key]
        .as_str()
        .with_context(|| format!("Missing {key}"))
}

/// An interrupted export is not a backup, and its bytes must not count against the next one.
fn discard_partial(archive: &std::path::Path) -> Result<()> {
    match std::fs::remove_file(archive.with_extension("partial")) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}
#[cfg(test)]
#[path = "worker_tests.rs"]
mod regression_tests;

#[cfg(test)]
mod lease_tests {
    use super::*;
    use sha2::Digest;
    use std::os::unix::fs::PermissionsExt;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn passive_read_completes_while_writer_lock_is_held_without_waking_guest() {
        // The compiled test already runs on an executable filesystem. Keep its
        // executable fixture there because CI deliberately mounts /tmp noexec.
        let executable = std::env::current_exe().unwrap();
        let root = executable
            .parent()
            .unwrap()
            .join(format!("lkjmc-read-lane-{}", Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let id = Uuid::new_v4();
        let token = root.join("credential");
        std::fs::write(&token, "fixture-token-with-at-least-thirty-two-characters").unwrap();
        let operations_lock = root.join("operations.lock");
        std::fs::write(&operations_lock, "").unwrap();
        std::fs::set_permissions(&operations_lock, std::fs::Permissions::from_mode(0o600)).unwrap();
        let binary = root.join("incus-fixture");
        let script = format!(
            r#"#!/usr/bin/python3
import json,sys,pathlib
root=pathlib.Path(__file__).parent
with (root/'calls').open('a') as out: out.write(json.dumps(sys.argv[1:])+'\n')
args=sys.argv[sys.argv.index('--project')+2:]
if args[0]=='list': print(json.dumps([{{'name':'read-fixture','status':'Running','expanded_config':{{'user.lkjmc.server-id':'{id}','user.lkjmc.scope':'rebuild'}}}}]))
elif args[0]=='exec':
 if '/usr/bin/sha256sum' in args:
  print(('0'*64 if (root/'helper-drift').exists() and args[-1].endswith('guest.py') else ('{}' if args[-1].endswith('guest.py') else '{}'))+'  fixture')
 else:
  assert args[-1]=='logs', 'Read lane attempted a non-passive helper'
  json.load(sys.stdin)
  print(json.dumps({{'lines':[],'date':None}}))
else: raise Exception('Read lane attempted a VM mutation')
"#,
            hex::encode(sha2::Sha256::digest(include_bytes!(
                "../../../ops/guest/guest.py"
            ))),
            hex::encode(sha2::Sha256::digest(include_bytes!(
                "../../../ops/guest/managed-paths.json"
            )))
        );
        std::fs::write(&binary, script).unwrap();
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o700)).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let job = json!({"id":Uuid::new_v4(),"kind":"server.logs","server_id":id,"lease_token":Uuid::new_v4(),"payload":{"date":null}});
        let body = json!({"server":{"id":id},"job":job}).to_string();
        let origin = format!("http://{}/", listener.local_addr().unwrap());
        let core = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0; 8192];
            assert!(stream.read(&mut request).await.unwrap() > 0);
            stream
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
        });
        let config: Config = serde_json::from_value(json!({
            "core_url":origin,"core_address":null,"credential_file":token,"state_dir":root.join("state"),
            "operations_lock":operations_lock,"management_manifest":null,"incus":binary,
            "tenant_project":"lkjmc-tenants","tenant_profile":"fixture","tenant_network":"fixture","tenant_acl":"fixture",
            "tenant_gateway":"10.0.0.1","proxy_addresses":[],"monitor_addresses":[],"storage_pool":"fixture",
            "storage_pool_path":root,"image_fingerprint":"fixture","forwarding_secret_file":token,"addresses":[],
            "max_tenant_memory_mib":8192,"max_tenant_cpu":8,"max_tenant_storage_mib":102400,
            "host_memory_reserve_mib":1024,"pool_free_reserve_mib":1024,"max_archive_mib":1024,"presets":[],
            "trusted_servers":{id.to_string():{"server_id":id,"project":"lkjmc-trusted","instance":"read-fixture","address":"10.0.0.2","custom":false}},"development":true
        })).unwrap();
        let worker = Worker::new(config).unwrap();
        let writer = worker.lock().unwrap();
        let result = tokio::time::timeout(Duration::from_secs(5), worker.execute_read(&job))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(result["lines"], json!([]));
        assert!(root.join("calls").exists());
        core.await.unwrap();
        // Model a command delivered before its guest receipt was committed, then
        // helper drift on recovery. Drift cannot turn that saved uncertainty into
        // a proven no-effect failure, and it must not invoke the console again.
        let prepared = root.join("prepared-console-receipt.json");
        let original =
            json!({"phase":"prepared","job_id":Uuid::new_v4(),"digest":"original-command"});
        std::fs::write(&prepared, original.to_string()).unwrap();
        std::fs::write(root.join("helper-drift"), "").unwrap();
        let failure = worker
            .incus
            .helper(
                &worker.binding(id).unwrap(),
                "console",
                json!({"job_id":original["job_id"],"line":"say original"}),
            )
            .await
            .unwrap_err();
        assert!(
            !failure
                .downcast_ref::<crate::incus::GuestFailure>()
                .unwrap()
                .no_effect
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&std::fs::read(&prepared).unwrap()).unwrap(),
            original
        );
        assert!(
            !std::fs::read_to_string(root.join("calls"))
                .unwrap()
                .contains("\"console\"")
        );
        drop(writer);
        drop(worker);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn lost_lease_never_dispatches_backup_barrier_or_prune_effects() {
        let root = std::env::temp_dir().join(format!("lkjmc-core-effect-fence-{}", Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let token = root.join("credential");
        std::fs::write(&token, "fixture-token-with-at-least-thirty-two-characters").unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = Client::new(
            &format!("http://{}/", listener.local_addr().unwrap()),
            &token,
            None,
        )
        .unwrap();
        let fence = Arc::new(LeaseFence::new());
        fence.lose();
        EFFECT_LEASE
            .scope(fence, async {
                for action in ["freeze", "dump", "release"] {
                    let failure = client
                        .effect_request(
                            "/internal/v1/jobs/fixture/backup",
                            Some(json!({"action":action})),
                        )
                        .await
                        .unwrap_err();
                    assert!(failure.to_string().contains("Job authority expired"));
                }
                let failure = client
                    .effect_request("/internal/v1/jobs/fixture/backup-prune", Some(json!({})))
                    .await
                    .unwrap_err();
                assert!(failure.to_string().contains("Job authority expired"));
            })
            .await;
        assert!(
            tokio::time::timeout(Duration::from_millis(50), listener.accept())
                .await
                .is_err()
        );
        std::fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn lost_or_expired_authority_cannot_launch_another_effect() {
        let fence = Arc::new(LeaseFence::new());
        EFFECT_LEASE
            .scope(fence.clone(), async {
                assert!(check_effect_lease().is_ok());
                *fence.deadline.lock().unwrap() = Instant::now() - Duration::from_secs(1);
                assert!(check_effect_lease().is_err());
                fence.renew();
                assert!(check_effect_lease().is_ok());
                fence.lose();
                fence.renew();
                assert!(check_effect_lease().is_err());
            })
            .await;
        // Read/observation tasks have no effect lease and retain their own bounds.
        assert!(check_effect_lease().is_ok());
    }
}

/// Old helpers, and upgraded helpers serving an old runner, have no readiness
/// signal. Require an active service plus a Minecraft ping during that transition.
/// An explicit false from a new runner must never take this compatibility path.
/// Console lines that set the game rules replacing ignored server properties.
/// 1.21.9 and 1.21.10 use camel-case names; 1.21.11 and later, including 26.x,
/// use snake case. Paper keeps game rules per world, so the Nether and the End
/// are set too; elsewhere the repeat is harmless. Unknown versions send nothing.
pub(crate) fn game_rule_lines(version: &str, properties: &Value) -> Vec<String> {
    let parts: Option<Vec<u32>> = version.split('.').map(|p| p.parse().ok()).collect();
    let Some(parts) = parts.filter(|p| (2..=3).contains(&p.len())) else {
        return Vec::new();
    };
    let at = |i: usize| parts.get(i).copied().unwrap_or(0);
    let version = (at(0), at(1), at(2));
    let snake = version >= (1, 21, 11);
    if version < (1, 21, 9) {
        return Vec::new();
    }
    let rules = [
        ("pvp", "pvp", "pvp"),
        ("spawn-monsters", "spawnMonsters", "spawn_monsters"),
        (
            "allow-nether",
            "allowEnteringNetherUsingPortals",
            "allow_entering_nether_using_portals",
        ),
    ];
    let mut lines = Vec::new();
    for (property, camel, snake_name) in rules {
        let Some(value) = properties[property]
            .as_str()
            .filter(|v| matches!(*v, "true" | "false"))
        else {
            continue;
        };
        let rule = if snake { snake_name } else { camel };
        lines.push(format!("gamerule {rule} {value}"));
        for dimension in ["minecraft:the_nether", "minecraft:the_end"] {
            lines.push(format!(
                "execute in {dimension} run gamerule {rule} {value}"
            ));
        }
    }
    lines
}

fn helper_ready(status: &Value) -> bool {
    status["active"] == true && (status["ready"] == true || status["ready"].is_null())
}

/// New runners need both their readiness marker and a Minecraft ping.
fn runtime_observed(
    vm_running: bool,
    inspecting: bool,
    ping: bool,
    game: Option<&Value>,
) -> &'static str {
    if !vm_running || inspecting {
        "stopped"
    } else if ping && game.is_some_and(helper_ready) {
        "running"
    } else if game.is_some_and(|s| s["active"] == true) {
        "starting"
    } else if game.is_some_and(|s| s["failed"] == true) {
        "error"
    } else {
        "unknown"
    }
}
#[cfg(test)]
mod runtime_state_tests {
    use super::*;
    #[test]
    fn readiness_survives_helper_and_runner_upgrade_without_skipping_new_markers() {
        for status in [json!({"active":true}), json!({"active":true,"ready":null})] {
            assert_eq!(
                runtime_observed(true, false, true, Some(&status)),
                "running"
            );
            assert_eq!(
                runtime_observed(true, false, false, Some(&status)),
                "starting"
            );
        }
        for status in [
            json!({"active":true,"ready":false}),
            json!({"active":false,"ready":true}),
            json!({"active":false}),
        ] {
            assert_ne!(
                runtime_observed(true, false, true, Some(&status)),
                "running"
            );
            assert!(!helper_ready(&status));
        }
        assert_eq!(runtime_observed(true, false, true, None), "unknown");
        assert_eq!(
            runtime_observed(
                true,
                false,
                true,
                Some(&json!({"active":true,"ready":true}))
            ),
            "running"
        );
    }

    #[test]
    fn legacy_create_with_empty_capabilities_establishes_verified_java_ingress() {
        let binding = Binding {
            server_id: Uuid::new_v4(),
            project: "fixture".into(),
            instance: "fixture".into(),
            address: "127.0.0.1".parse().unwrap(),
            custom: true,
        };
        let preset = serde_json::from_str::<Vec<crate::config::Preset>>(include_str!(
            "../../../ops/server-runtimes.lock.json"
        ))
        .unwrap()
        .into_iter()
        .find(|r| r.software == "paper")
        .unwrap();
        let server = json!({"software":"paper","runtime":null,"capabilities":{}});
        let result = Worker::create_result(&binding, &server, Some(&preset));
        assert_eq!(result["capabilities"]["proxy_join"], true);
        assert_eq!(result["capabilities"]["vanilla_client"], true);
        assert_eq!(result["capabilities"]["bedrock"], true);
        // Starting an unprovisioned guest or creating a custom jar cannot grant ingress.
        for result in [
            Worker::status_result(&binding, "running", &server),
            Worker::create_result(&binding, &server, None),
        ] {
            assert!(result["capabilities"]["proxy_join"].is_null());
        }
    }

    #[test]
    fn legacy_status_results_preserve_verified_capabilities_without_granting_new_ones() {
        let binding = Binding {
            server_id: Uuid::new_v4(),
            project: "fixture".into(),
            instance: "fixture".into(),
            address: "127.0.0.1".parse().unwrap(),
            custom: true,
        };
        for state in ["running", "stopped"] {
            for verified in [true, false] {
                let server = json!({"software":"paper","runtime":null,"capabilities":{
                    "proxy_join":verified,"vanilla_client":verified,"bedrock":verified,"description":"Owner text"
                }});
                let result = Worker::status_result(&binding, state, &server);
                let mut merged = server["capabilities"].clone();
                for (key, value) in result["capabilities"].as_object().unwrap() {
                    merged[key] = value.clone();
                }
                for key in ["proxy_join", "vanilla_client", "bedrock"] {
                    assert_eq!(merged[key], verified);
                }
                assert_eq!(merged["description"], "Owner text");
                assert_eq!(merged["official_progression"], false);
            }
        }
        let invalid = Worker::status_result(&binding, "running", &json!({"runtime":{}}));
        assert_eq!(invalid["capabilities"]["proxy_join"], false);
        let catalog: Vec<crate::server_runtime::Runtime> =
            serde_json::from_str(include_str!("../../../ops/server-runtimes.lock.json")).unwrap();
        for runtime in catalog {
            let result = Worker::status_result(&binding, "running", &json!({"runtime":runtime}));
            assert_eq!(
                result["capabilities"]["proxy_join"],
                runtime.capabilities()["proxy_join"]
            );
        }
    }

    #[test]
    fn custom_status_grants_bedrock_exactly_where_the_proxy_can_translate() {
        let binding = Binding {
            server_id: Uuid::nil(),
            project: "test".into(),
            instance: "test".into(),
            address: "10.0.0.2".parse().unwrap(),
            custom: true,
        };
        let catalog: Vec<crate::server_runtime::Runtime> =
            serde_json::from_str(include_str!("../../../ops/server-runtimes.lock.json")).unwrap();
        for runtime in catalog {
            for grant in [None, Some(false), Some(true)] {
                let mut before = json!({"proxy_join":true});
                if let Some(grant) = grant {
                    before["bedrock"] = json!(grant);
                }
                for state in ["running", "stopped"] {
                    let result = Worker::status_result(
                        &binding,
                        state,
                        &json!({"runtime":runtime,"capabilities":before}),
                    );
                    let mut merged = before.clone();
                    for (key, value) in result["capabilities"].as_object().unwrap() {
                        merged[key] = value.clone();
                    }
                    assert_eq!(merged["bedrock"], !runtime.required_client_mods);
                }
            }
        }
        let invalid = Worker::status_result(
            &binding,
            "running",
            &json!({"runtime":{},"capabilities":{"bedrock":true}}),
        );
        assert_eq!(invalid["capabilities"]["bedrock"], false);
    }

    #[test]
    fn startup_readiness_and_failure_are_distinct() {
        assert_eq!(runtime_observed(false, false, false, None), "stopped");
        assert_eq!(runtime_observed(true, true, false, None), "stopped");
        assert_eq!(
            runtime_observed(true, false, false, Some(&json!({"active":true}))),
            "starting"
        );
        assert_eq!(
            runtime_observed(true, false, true, Some(&json!({"active":true}))),
            "running"
        );
        assert_eq!(
            runtime_observed(
                true,
                false,
                false,
                Some(&json!({"active":false,"failed":true}))
            ),
            "error"
        );
        assert_eq!(runtime_observed(true, false, false, None), "unknown");
    }
}
