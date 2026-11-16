//! Root-only hosting maintenance through the normal command dispatcher.
//! No HTTP authentication shortcut, service-token substitution or session minting.
use crate::{
    App,
    commands::{self, Command, Request},
};
use anyhow::{Result, ensure};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};
use uuid::Uuid;

const MAX_REQUEST: u64 = 64 * 1024;

fn root(uid: u32) -> Result<()> {
    ensure!(
        uid == 0,
        "Local hosting maintenance requires effective uid 0"
    );
    Ok(())
}
fn require_root() -> Result<()> {
    // geteuid has no side effects and returns this process's kernel identity.
    root(unsafe { libc::geteuid() })
}
fn parents(path: &Path) -> Result<()> {
    ensure!(path.is_absolute(), "Maintenance paths must be absolute");
    for parent in path.parent().into_iter().flat_map(Path::ancestors) {
        let metadata = std::fs::symlink_metadata(parent)?;
        ensure!(
            metadata.is_dir() && metadata.uid() == 0 && metadata.mode() & 0o022 == 0,
            "Maintenance parents must be root-owned directories without shared write access"
        );
    }
    Ok(())
}
fn request_file(path: &Path) -> Result<File> {
    parents(path)?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let metadata = file.metadata()?;
    private_metadata(
        metadata.uid(),
        metadata.mode(),
        metadata.nlink(),
        metadata.len(),
    )?;
    Ok(file)
}
fn private_metadata(uid: u32, mode: u32, links: u64, bytes: u64) -> Result<()> {
    ensure!(
        uid == 0
            && mode & libc::S_IFMT == libc::S_IFREG
            && mode & 0o077 == 0
            && links == 1
            && bytes > 0
            && bytes <= MAX_REQUEST,
        "Maintenance requests must be bounded root-private regular files without links"
    );
    Ok(())
}
fn allowed(command: &Command) -> bool {
    matches!(
        command,
        Command::HostingAllowance { .. }
            | Command::ServerCreate { .. }
            | Command::ServerDelete { .. }
            | Command::ServerImport { .. }
            | Command::ServerSettings { .. }
            | Command::ServerStart { .. }
            | Command::ServerStop { .. }
            | Command::ServerConfigure { .. }
            | Command::ServerInspection { .. }
            | Command::ServerBackup { .. }
            | Command::ServerRestore { .. }
            | Command::ServerFileWrite { .. }
            | Command::ServerFiles { .. }
            | Command::ServerFileRead { .. }
            | Command::ServerLogs { .. }
    )
}

pub fn preflight(request: &Path, output: &Path) -> Result<()> {
    require_root()?;
    request_file(request)?;
    parents(output)?;
    ensure!(
        !output.exists() && request != output,
        "Use a new private maintenance receipt path"
    );
    Ok(())
}

pub async fn run(app: &App, account: Uuid, request: &Path, output: &Path) -> Result<Uuid> {
    preflight(request, output)?;
    let mut raw = Vec::new();
    request_file(request)?
        .take(MAX_REQUEST + 1)
        .read_to_end(&mut raw)?;
    ensure!(
        raw.len() as u64 <= MAX_REQUEST,
        "Maintenance request exceeds limit"
    );
    let request: Request = serde_json::from_slice(&raw)?;
    ensure!(
        allowed(&request.command),
        "Local maintenance supports hosting operations only"
    );
    // Reserve the receipt before the transaction. A crash can be retried with the
    // same request UUID and a different receipt path; dispatcher idempotency owns it.
    let mut receipt = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(output)?;
    let id = request.request_id;
    let result = commands::execute_administrator(app, account, request).await;
    let envelope = match &result {
        Ok(value) => serde_json::json!({"authority":"local-root","account":account,"request_id":id,
            "request_sha256":crate::auth::hash(std::str::from_utf8(&raw)?),"response":value}),
        Err(_) => {
            serde_json::json!({"authority":"local-root","account":account,"request_id":id,"status":"rejected"})
        }
    };
    serde_json::to_writer(&mut receipt, &envelope)?;
    receipt.write_all(b"\n")?;
    receipt.sync_all()?;
    File::open(output.parent().expect("absolute parent"))?.sync_all()?;
    result?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_kernel_root_and_private_regular_files_are_authority() {
        assert!(root(0).is_ok());
        assert!(root(1000).is_err());
        assert!(private_metadata(0, libc::S_IFREG | 0o600, 1, 100).is_ok());
        for (uid, mode, links, bytes) in [
            (1000, libc::S_IFREG | 0o600, 1, 100),
            (0, libc::S_IFREG | 0o644, 1, 100),
            (0, libc::S_IFLNK | 0o600, 1, 100),
            (0, libc::S_IFREG | 0o600, 2, 100),
            (0, libc::S_IFREG | 0o600, 1, MAX_REQUEST + 1),
        ] {
            assert!(private_metadata(uid, mode, links, bytes).is_err());
        }
    }
    #[test]
    fn local_root_cannot_impersonate_player_actions() {
        assert!(allowed(&Command::ServerStop { id: Uuid::nil() }));
        assert!(allowed(&Command::ServerDelete {
            id: Uuid::nil(),
            skip_backup: true
        }));
        assert!(!allowed(&Command::FriendRequest {
            target: Uuid::nil()
        }));
        assert!(!allowed(&Command::OfficialBackup));
    }
    #[sqlx::test(migrations = "../../migrations")]
    async fn local_administrator_uses_normal_idempotency_and_current_roles_without_sessions(
        pool: sqlx::PgPool,
    ) {
        use clap::Parser;
        use std::sync::Arc;
        let mut config = crate::config::Config::parse_from([
            "core",
            "--database-url",
            "postgres://fixture",
            "api",
        ]);
        config.development = true;
        let app = App {
            db: pool,
            presets: Arc::new(Vec::new()),
            config: Arc::new(config),
            http: reqwest::Client::new(),
        };
        let mut tx = app.db.begin().await.unwrap();
        let account = crate::auth::create_account(&mut tx, "Root maintenance fixture")
            .await
            .unwrap();
        sqlx::query("UPDATE accounts SET administrator=true WHERE id=$1")
            .bind(account)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let request = Request {
            request_id: Uuid::new_v4(),
            command: Command::HostingAllowance {
                target: account,
                server_count: 2,
                concurrent_servers: 1,
                memory_mib: 12288,
                cpu_millis: 4000,
                storage_mib: 16384,
                backup_mib: 65536,
            },
        };
        let first = commands::execute_administrator(&app, account, request.clone())
            .await
            .unwrap();
        assert_eq!(
            first,
            commands::execute_administrator(&app, account, request.clone())
                .await
                .unwrap()
        );
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM idempotency WHERE actor=$1")
            .bind(account)
            .fetch_one(&app.db)
            .await
            .unwrap();
        assert_eq!(count, 1);
        let sessions: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
            .fetch_one(&app.db)
            .await
            .unwrap();
        assert_eq!(sessions, 0);
        sqlx::query("UPDATE accounts SET administrator=false WHERE id=$1")
            .bind(account)
            .execute(&app.db)
            .await
            .unwrap();
        assert!(
            commands::execute_administrator(&app, account, request.clone())
                .await
                .is_err()
        );
        sqlx::query("UPDATE accounts SET administrator=true,banned_until=now()+interval '1 hour' WHERE id=$1").bind(account).execute(&app.db).await.unwrap();
        assert!(
            commands::execute_administrator(&app, account, request)
                .await
                .is_err()
        );
    }
}
