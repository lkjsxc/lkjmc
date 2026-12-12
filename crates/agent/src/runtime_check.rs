//! Compare only the rendered runtime inputs, before any host or guest is started.
use crate::server_runtime::{Runtime, validate_catalog};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Component, Path, PathBuf},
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

/// Follow `path` inside `root` the way the booted guest sees it. The image links
/// /opt/lkjmc/java/N to absolute targets, which start again at `root`, and `..`
/// stops at `root`, so no step can reach the build host's files.
fn resolve_in(root: &Path, path: &Path) -> Result<PathBuf> {
    // Remaining names, last first; `None` stands for `..`.
    fn push(pending: &mut Vec<Option<OsString>>, path: &Path) {
        for part in path.components().rev() {
            match part {
                Component::Normal(name) => pending.push(Some(name.to_owned())),
                Component::ParentDir => pending.push(None),
                _ => (),
            }
        }
    }
    let mut pending = Vec::new();
    push(&mut pending, path);
    let mut resolved = PathBuf::new();
    let mut links = 0;
    while let Some(part) = pending.pop() {
        let Some(name) = part else {
            resolved.pop();
            continue;
        };
        let candidate = resolved.join(name);
        let full = root.join(&candidate);
        if full.symlink_metadata()?.file_type().is_symlink() {
            links += 1;
            ensure!(links <= 40, "Too many links below the guest root");
            let target = fs::read_link(&full)?;
            if target.is_absolute() {
                resolved = PathBuf::new();
            }
            push(&mut pending, &target);
        } else {
            resolved = candidate;
        }
    }
    Ok(root.join(resolved))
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
                // Resolve as the guest would, so the build host's JDK is never selected.
                ensure!(
                    resolve_in(&root, executable).is_ok_and(|file| {
                        file.symlink_metadata().is_ok_and(|info| {
                            info.is_file() && info.permissions().mode() & 0o111 != 0
                        })
                    }),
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
