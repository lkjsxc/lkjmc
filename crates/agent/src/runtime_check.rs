//! Compare only the rendered runtime inputs, before any host or guest is started.
use crate::server_runtime::{Runtime, validate_catalog};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

#[derive(clap::Args)]
pub struct Inputs {
    /// JSON array configured as Core's server presets.
    #[arg(long)]
    core_presets: PathBuf,
    /// JSON array exported from the host agent's presets field.
    #[arg(long)]
    host_presets: PathBuf,
    /// Root of the unpacked guest image containing opt/lkjmc/java.
    #[arg(long)]
    guest_root: PathBuf,
}

fn catalog(path: &Path) -> Result<Vec<Runtime>> {
    let rows: Vec<Runtime> = serde_json::from_slice(&fs::read(path)?)?;
    // An optional catalogue may be empty at service startup. A release explicitly
    // requesting this check must have actual offers to verify.
    ensure!(!rows.is_empty(), "Empty runtime catalogue");
    validate_catalog(&rows)?;
    Ok(rows)
}

impl Inputs {
    pub fn check(&self) -> Result<()> {
        let offers = catalog(&self.core_presets).context("Invalid Core presets")?;
        let host = catalog(&self.host_presets).context("Invalid host presets")?;
        let admitted: BTreeMap<_, _> = host.iter().map(|row| (row.reference(), row)).collect();
        let root = self
            .guest_root
            .canonicalize()
            .context("Missing guest root")?;
        let mut java = BTreeSet::new();
        for offer in &offers {
            let key = offer.reference();
            let descriptor = admitted
                .get(&key)
                .with_context(|| format!("Host is missing {key}"))?;
            ensure!(*descriptor == offer, "Host descriptor differs for {key}");
            if java.insert(offer.java) {
                let command = offer.command(offer.memory_profile.memory_mib())?;
                let executable = Path::new(&command[0]);
                let path = root.join(executable.strip_prefix("/")?);
                // A link resolving outside the extracted image could select the build host's JDK.
                ensure!(
                    path.canonicalize().is_ok_and(|file| file.starts_with(&root)
                        && file.metadata().is_ok_and(
                            |info| info.is_file() && info.permissions().mode() & 0o111 != 0
                        )),
                    "Guest requires executable {} for {key}",
                    executable.display()
                );
            }
        }
        println!(
            "Verified {} Core offers against {} host presets and guest Java {java:?}",
            offers.len(),
            host.len()
        );
        Ok(())
    }
}
