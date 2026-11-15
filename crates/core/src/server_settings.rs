//! Editable configuration is versioned in Core and installed only on explicit start.
use crate::{
    App,
    auth::{Actor, audit},
    commands::Command,
    error::{Error, Result},
};
use axum::{
    Json,
    extract::{Path, State},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

const CONFIGS: &[&str] = &[
    "commands.yml",
    "help.yml",
    "permissions.yml",
    "purpur.yml",
    "config/paper-global.yml",
    "config/paper-world-defaults.yml",
    "paper.yml",
    "bukkit.yml",
    "spigot.yml",
];
const MANAGED: &[&str] = &[
    "server-ip",
    "server-port",
    "query.port",
    "enable-query",
    "enable-rcon",
    "rcon.port",
    "rcon.password",
    "management-server-enabled",
    "management-server-secret",
    "management-server-port",
    "management-server-host",
    "management-server-tls-enabled",
    "online-mode",
    "prevent-proxy-connections",
    "enforce-secure-profile",
    "accepts-transfers",
];
fn invalid() -> Error {
    Error::invalid("text.the_server_software_is_invalid")
}
pub fn validate(settings: &Value, memory: i32) -> Result<()> {
    let object = settings.as_object().ok_or_else(invalid)?;
    if object
        .keys()
        .any(|k| !matches!(k.as_str(), "properties" | "configs" | "jvm_args"))
        || settings.to_string().len() > 262144
    {
        return Err(invalid());
    }
    let properties = settings["properties"].as_object().ok_or_else(invalid)?;
    for (key, value) in properties {
        let value = value.as_str().ok_or_else(invalid)?;
        if key.is_empty()
            || key.len() > 1024
            || key.chars().any(char::is_control)
            || MANAGED.contains(&key.as_str())
            || value.len() > 1024
            || value
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            return Err(invalid());
        }
        match key.as_str() {
            "difficulty" if !["peaceful", "easy", "normal", "hard"].contains(&value) => {
                return Err(invalid());
            }
            "gamemode" if !["survival", "creative", "adventure", "spectator"].contains(&value) => {
                return Err(invalid());
            }
            "pvp"
            | "allow-flight"
            | "allow-nether"
            | "hardcore"
            | "force-gamemode"
            | "generate-structures"
            | "spawn-monsters"
            | "white-list"
            | "enforce-whitelist"
                if !["true", "false"].contains(&value) =>
            {
                return Err(invalid());
            }
            "view-distance" | "simulation-distance" => range(value, 2, 32)?,
            "max-players" => range(value, 1, 1000)?,
            "spawn-protection" => range(value, 0, 100000)?,
            "max-world-size" => range(value, 1, 29999984)?,
            "level-name"
                if (value.is_empty()
                    || value.starts_with('/')
                    || value.len() > 240
                    || value.contains('\\')
                    || value.split('/').any(|p| p.is_empty() || p.starts_with('.'))) =>
            {
                return Err(invalid());
            }
            _ => (),
        }
    }
    let encoded_len = |s: &str| {
        s.chars()
            .map(|c| {
                if matches!(c, '\\' | '\n' | '\r' | '\t' | '=' | ':' | ' ' | '#' | '!') {
                    2
                } else {
                    c.len_utf8()
                }
            })
            .sum::<usize>()
    };
    let file_len: usize = properties
        .iter()
        .map(|(key, value)| encoded_len(key) + encoded_len(value.as_str().unwrap()) + 2)
        .sum();
    if file_len > 65536 || settings["properties"].to_string().len() > 60000 {
        return Err(invalid());
    }
    validate_depth(settings, 0)?;
    let configs = settings["configs"].as_object().ok_or_else(invalid)?;
    for (name, value) in configs {
        if name.ends_with("/paper-world.yml") {
            crate::hosting::safe_path(name)?;
        }
        if (!CONFIGS.contains(&name.as_str()) && !name.ends_with("/paper-world.yml"))
            || !value.is_object()
            || value.to_string().len() > 60000
        {
            return Err(invalid());
        }
        let locked: &[&str] = match name.as_str() {
            "config/paper-global.yml" => &[
                "/proxies/velocity/enabled",
                "/proxies/velocity/online-mode",
                "/proxies/velocity/secret",
                "/proxies/bungee-cord/online-mode",
                "/proxies/proxy-protocol",
            ],
            "paper.yml" => &[
                "/settings/velocity-support/enabled",
                "/settings/velocity-support/online-mode",
                "/settings/velocity-support/secret",
            ],
            "spigot.yml" => &["/settings/bungeecord"],
            "bukkit.yml" => &["/settings/query-plugins"],
            _ => &[],
        };
        if locked.iter().any(|path| {
            let mut parent = *path;
            while let Some((prefix, _)) = parent.rsplit_once('/') {
                if !prefix.is_empty() && value.pointer(prefix).is_some_and(|v| !v.is_object()) {
                    return true;
                }
                parent = prefix;
            }
            value.pointer(path).is_some()
        }) {
            return Err(invalid());
        }
    }
    if !settings["jvm_args"].is_null() {
        let args = settings["jvm_args"].as_array().ok_or_else(invalid)?;
        if args.len() > 256 || settings["jvm_args"].to_string().len() > 16384 {
            return Err(invalid());
        }
        let memory = i64::from(memory);
        let heap = (memory - 1024.max((memory * 15 + 99) / 100)).max(256) * 1048576;
        let mut sizes = [None, None];
        for arg in args {
            let arg = arg.as_str().ok_or_else(invalid)?;
            if arg.starts_with("--module=")
                || arg.starts_with("--class-path=")
                || arg.starts_with("--module-path=")
                || !arg.starts_with('-')
                || arg.chars().any(char::is_control)
                || [
                    "-jar",
                    "-cp",
                    "-classpath",
                    "--class-path",
                    "--module-path",
                    "-p",
                    "-m",
                    "--module",
                ]
                .contains(&arg)
                || [
                    "-XX:MaxRAM",
                    "-XX:InitialRAM",
                    "-XX:MinRAM",
                    "-XX:MaxHeapSize",
                    "-XX:InitialHeapSize",
                    "-XX:Flags=",
                    "-XX:VMOptionsFile=",
                ]
                .iter()
                .any(|prefix| arg.starts_with(prefix))
            {
                return Err(invalid());
            }
            for (i, prefix) in ["-Xms", "-Xmx"].iter().enumerate() {
                if let Some(value) = arg.strip_prefix(prefix) {
                    let (value, multiplier) =
                        match value.as_bytes().last().map(u8::to_ascii_lowercase) {
                            Some(b'k') => (&value[..value.len() - 1], 1024),
                            Some(b'm') => (&value[..value.len() - 1], 1048576),
                            Some(b'g') => (&value[..value.len() - 1], 1073741824),
                            _ => (value, 1),
                        };
                    if sizes[i].is_some() || !value.bytes().all(|b| b.is_ascii_digit()) {
                        return Err(invalid());
                    }
                    sizes[i] = Some(
                        value
                            .parse::<i64>()
                            .ok()
                            .and_then(|n| n.checked_mul(multiplier))
                            .filter(|n| *n > 0 && *n <= heap)
                            .ok_or_else(invalid)?,
                    );
                }
            }
        }
        if sizes[0].is_none() || sizes[1].is_none() || sizes[0] > sizes[1] {
            return Err(invalid());
        }
    }
    Ok(())
}
fn validate_depth(value: &Value, depth: usize) -> Result<()> {
    if depth > 32 {
        return Err(invalid());
    }
    match value {
        Value::Object(map) => {
            for child in map.values() {
                validate_depth(child, depth + 1)?;
            }
        }
        Value::Array(list) => {
            for child in list {
                validate_depth(child, depth + 1)?;
            }
        }
        _ => (),
    }
    Ok(())
}
fn range(value: &str, min: i64, max: i64) -> Result<()> {
    if !value.bytes().all(|b| b.is_ascii_digit())
        || value.parse::<i64>().ok().is_none_or(|n| n < min || n > max)
    {
        return Err(invalid());
    }
    Ok(())
}
pub async fn read(
    State(app): State<App>,
    actor: Actor,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    let mut tx = app.db.begin().await?;
    crate::hosting::server_permission(&mut tx, actor.id, id, true).await?;
    let value=sqlx::query_scalar("SELECT jsonb_build_object('settings',settings,'revision',settings_revision,'applied_revision',settings_applied_revision,'restart_needed',settings_revision<>settings_applied_revision) FROM servers WHERE id=$1").bind(id).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(value))
}
pub async fn command(db: &mut PgConnection, actor: &Actor, command: &Command) -> Result<Value> {
    let Command::ServerSettings {
        id,
        expected_revision,
        settings,
    } = command
    else {
        return Err(invalid());
    };
    crate::hosting::server_permission(db, actor.id, *id, true).await?;
    let row = sqlx::query("SELECT * FROM servers WHERE id=$1 FOR UPDATE")
        .bind(id)
        .fetch_one(&mut *db)
        .await?;
    let busy: bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM jobs WHERE server_id=$1 AND worker='host' AND state IN ('queued','leased','waiting','delivery_unknown'))").bind(id).fetch_one(&mut *db).await?;
    if row.get::<String, _>("kind") != "custom"
        || row.get::<bool, _>("maintenance")
        || row.get::<Option<Value>, _>("inspection").is_some()
        || busy
        || row.get::<i64, _>("settings_revision") != *expected_revision
    {
        return Err(Error::conflict(
            "text.waiting_for_an_earlier_server_operation_to_recover",
        ));
    }
    validate(settings, row.get("memory_mib"))?;
    let revision: i64=sqlx::query_scalar("UPDATE servers SET settings=$2,settings_revision=settings_revision+1 WHERE id=$1 RETURNING settings_revision").bind(id).bind(settings).fetch_one(&mut *db).await?;
    audit(
        db,
        actor.id,
        "server.settings",
        id,
        json!({"revision":revision,"sha256":hex::encode(Sha256::digest(settings.to_string()))}),
    )
    .await?;
    Ok(json!({"revision":revision,"restart_needed":true}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_managed_keys_memory_overflow_and_accepts_custom_data() {
        let settings = json!({"properties":{"custom":"kept","difficulty":"hard"},"configs":{"spigot.yml":{"world-settings":{"default":{"mob-spawn-range":6}}}},"jvm_args":["-Xms1G","-Xmx2G","-XX:+UseG1GC"]});
        assert!(validate(&settings, 4096).is_ok());
        for (pointer, value) in [
            ("/properties/server-port", json!("1")),
            ("/properties/view-distance", json!("999")),
            ("/jvm_args", json!(["-Xms1G", "-Xmx9G"])),
            (
                "/jvm_args",
                json!(["-Xms1G", "-Xmx2G", "-XX:MaxHeapSize=9G"]),
            ),
        ] {
            let mut bad = settings.clone();
            if pointer.starts_with("/properties/") {
                bad["properties"][pointer.trim_start_matches("/properties/")] = value;
            } else {
                bad["jvm_args"] = value;
            }
            assert!(validate(&bad, 4096).is_err());
        }
    }
}
