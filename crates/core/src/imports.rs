//! Core authorizes imports and settles identity reservations; bytes stay on the host.
use crate::{
    auth::{Actor, audit},
    commands::{Command, job},
    error::{Error, Result},
};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::BTreeSet;
use uuid::Uuid;

pub async fn command(db: &mut PgConnection, actor: &Actor, command: &Command) -> Result<Value> {
    if !actor.admin {
        return Err(Error::forbidden());
    }
    match command {
        Command::HostingAllowance {
            target,
            server_count,
            concurrent_servers,
            memory_mib,
            cpu_millis,
            storage_mib,
            backup_mib,
        } => {
            if *server_count < 0
                || *concurrent_servers < 0
                || concurrent_servers > server_count
                || *memory_mib < 0
                || *cpu_millis < 0
                || *storage_mib < 0
                || *backup_mib < 0
                || *storage_mib > i64::MAX / 1048576
                || *backup_mib > i64::MAX / 1048576
            {
                return Err(Error::invalid("text.the_resource_allocation_is_too_small"));
            }
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(format!("quota:{target}"))
                .execute(&mut *db)
                .await?;
            // Do not revoke already allocated disks or live reservations implicitly.
            let usage = sqlx::query("SELECT count(*) AS count,coalesce(sum(storage_mib),0)::bigint AS storage,(count(*) FILTER(WHERE desired='running' OR inspection IS NOT NULL)) AS running,coalesce(sum(memory_mib) FILTER(WHERE desired='running' OR inspection IS NOT NULL),0)::bigint AS memory,coalesce(sum(cpu_millis) FILTER(WHERE desired='running' OR inspection IS NOT NULL),0)::bigint AS cpu FROM servers WHERE deleted_at IS NULL AND owner=$1").bind(target).fetch_one(&mut *db).await?;
            if usage.get::<i64, _>("count") > i64::from(*server_count)
                || usage.get::<i64, _>("storage") > *storage_mib
                || usage.get::<i64, _>("running") > i64::from(*concurrent_servers)
                || usage.get::<i64, _>("memory") > i64::from(*memory_mib)
                || usage.get::<i64, _>("cpu") > i64::from(*cpu_millis)
            {
                return Err(Error::conflict(
                    "text.this_exceeds_your_server_creation_allowance_ask_an_admi_34c36ec796",
                ));
            }
            sqlx::query("INSERT INTO hosting_allowances VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(account_id) DO UPDATE SET server_count=$2,concurrent_servers=$3,memory_mib=$4,cpu_millis=$5,storage_mib=$6,backup_mib=$7")
                .bind(target).bind(server_count).bind(concurrent_servers).bind(memory_mib).bind(cpu_millis).bind(storage_mib).bind(backup_mib).execute(&mut *db).await?;
            audit(db, actor.id, "hosting.allowance", target, json!(command)).await?;
            Ok(json!({"updated":true}))
        }
        Command::ServerImport {
            id,
            bundle,
            manifest_sha256,
            runtime_ref,
        } => {
            if manifest_sha256.len() != 64
                || !manifest_sha256
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                || runtime_ref.is_empty()
                || runtime_ref.len() > 240
                || runtime_ref.chars().any(char::is_control)
            {
                return Err(Error::invalid("text.the_file_id_is_invalid"));
            }
            let server = sqlx::query("SELECT * FROM servers WHERE id=$1 FOR UPDATE")
                .bind(id)
                .fetch_one(&mut *db)
                .await?;
            if server
                .get::<Option<chrono::DateTime<chrono::Utc>>, _>("deleted_at")
                .is_some()
                || server.get::<Option<Uuid>, _>("delete_job_id").is_some()
                || server.get::<String, _>("kind") != "custom"
                || server.get::<String, _>("desired") != "stopped"
                || server.get::<String, _>("observed") != "stopped"
                || server.get::<bool, _>("maintenance")
                || server.get::<Option<Value>, _>("inspection").is_some()
            {
                return Err(Error::conflict(
                    "text.stop_the_server_before_applying_files",
                ));
            }
            if let Some(runtime) = server.get::<Option<Value>, _>("runtime") {
                let runtime: crate::server_runtime::Runtime =
                    serde_json::from_value(runtime).map_err(Error::internal)?;
                if runtime_ref != &runtime.reference() {
                    return Err(Error::invalid("text.the_server_software_is_invalid"));
                }
            }
            let busy:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM jobs WHERE server_id=$1 AND worker='host' AND state IN ('queued','leased','waiting','delivery_unknown'))").bind(id).fetch_one(&mut *db).await?;
            if busy {
                return Err(Error::conflict(
                    "text.waiting_for_an_earlier_server_operation_to_recover",
                ));
            }
            let payload = json!({"bundle":bundle,"manifest_sha256":manifest_sha256,"runtime_ref":runtime_ref});
            let result = job(
                db,
                actor.id,
                Some(*id),
                "host",
                "server.import",
                payload.clone(),
            )
            .await?;
            let job_id =
                Uuid::parse_str(result["job_id"].as_str().unwrap()).map_err(Error::internal)?;
            sqlx::query("UPDATE servers SET import_state='pending',import_job_id=$2,import_runtime_ref=$3,maintenance=true,maintenance_job_id=$2 WHERE id=$1").bind(id).bind(job_id).bind(runtime_ref).execute(&mut *db).await?;
            audit(db, actor.id, "server.import", id, payload).await?;
            Ok(result)
        }
        _ => Err(Error::invalid("text.this_host_operation_is_not_supported")),
    }
}

/// Floodgate's unlinked UUID is the unsigned XUID in the low 64 bits.
/// Never use display names, and never convert a Java UUID into an offline UUID.
pub fn identity(native: Uuid) -> (&'static str, String) {
    if native.as_u128() >> 64 == 0 && native.as_u128() > 0 {
        ("bedrock", (native.as_u128() as u64).to_string())
    } else {
        ("java", native.to_string())
    }
}

pub async fn resolve(db: &mut PgConnection, native: Uuid) -> Result<()> {
    // An archived or linked-away UUID must stay pending; the unchanged source OP
    // would not apply to that user's current forwarded UUID.
    let account:Option<Uuid>=sqlx::query_scalar("SELECT p.account_id FROM profiles p JOIN accounts a ON a.id=p.account_id WHERE p.native_uuid=$1 AND p.status='active' AND a.merged_into IS NULL FOR SHARE OF p,a").bind(native).fetch_optional(&mut *db).await?;
    if let Some(account) = account {
        let entries=sqlx::query("UPDATE server_import_identities SET account_id=$2,status='mapped',reason=NULL WHERE native_uuid=$1 AND status='pending' AND job_id=(SELECT import_job_id FROM servers WHERE id=server_id) RETURNING server_id,source").bind(native).bind(account).fetch_all(&mut *db).await?;
        for entry in entries {
            let source: String = entry.get("source");
            if source == "banned-players.json" {
                continue;
            }
            let role = if source == "ops.json" {
                "operator"
            } else {
                "guest"
            };
            sqlx::query("INSERT INTO server_members(server_id,account_id,role) VALUES($1,$2,$3) ON CONFLICT(server_id,account_id) DO UPDATE SET role=CASE WHEN server_members.role='administrator' THEN 'administrator' WHEN server_members.role='operator' OR EXCLUDED.role='operator' THEN 'operator' ELSE 'guest' END")
                .bind(entry.get::<Uuid,_>("server_id")).bind(account).bind(role).execute(&mut *db).await?;
        }
    } else {
        let (issuer, subject) = identity(native);
        let candidates:Vec<Uuid>=sqlx::query_scalar("SELECT account_id FROM identities WHERE issuer=$1 AND subject=$2 UNION SELECT account_id FROM profiles WHERE native_uuid=$3")
            .bind(issuer).bind(subject).bind(native).fetch_all(&mut *db).await?;
        let known = if candidates.len() == 1 {
            Some(candidates[0])
        } else {
            None
        };
        let reason = match candidates.len() {
            0 => "unknown_uuid",
            1 => "native_uuid_mismatch",
            _ => "ambiguous_identity",
        };
        sqlx::query("UPDATE server_import_identities SET account_id=$2,reason=$3 WHERE native_uuid=$1 AND status='pending'").bind(native).bind(known).bind(reason).execute(&mut *db).await?;
    }
    Ok(())
}

pub async fn settle(
    db: &mut PgConnection,
    job: Uuid,
    server: Option<Uuid>,
    payload: &Value,
    result: &Value,
) -> Result<()> {
    let invalid = || Error::invalid("text.the_deployed_file_hashes_do_not_match");
    if result["effect"] != "committed"
        || result["verified"] != true
        || result["game_stopped"] != true
        || result["observed"] != "stopped"
        || result["manifest_sha256"] != payload["manifest_sha256"]
        || result["runtime_ref"] != payload["runtime_ref"]
        || result["file_count"]
            .as_u64()
            .filter(|n| *n > 0 && *n <= 200000)
            .is_none()
        || result["bytes"].as_u64().is_none()
        || !result["settings"]["properties"].is_object()
        || !result["settings"]["configs"].is_object()
        || !result["settings"]["jvm_args"].is_array()
        || !result["overrides"].is_array()
    {
        return Err(invalid());
    }
    let storage:i64=sqlx::query_scalar("SELECT storage_mib FROM servers WHERE id=$1 AND import_job_id=$2 AND import_state='pending' FOR UPDATE").bind(server).bind(job).fetch_optional(&mut *db).await?.ok_or_else(invalid)?;
    if u128::from(result["bytes"].as_u64().unwrap()) > storage as u128 * 1048576 {
        return Err(invalid());
    }
    let worlds = result["worlds"]
        .as_array()
        .filter(|v| !v.is_empty())
        .ok_or_else(invalid)?;
    if worlds.iter().any(|w| {
        w["data_version"].as_u64().is_none() || w["sha256"].as_str().is_none_or(|s| s.len() != 64)
    }) {
        return Err(invalid());
    }
    let entries = result["identities"]
        .as_array()
        .filter(|v| v.len() <= 3000)
        .ok_or_else(invalid)?;
    let mut identities = BTreeSet::new();
    for entry in entries {
        let native = entry["uuid"]
            .as_str()
            .and_then(|s| s.parse::<Uuid>().ok())
            .ok_or_else(invalid)?;
        let source = entry["source"]
            .as_str()
            .filter(|s| matches!(*s, "ops.json" | "whitelist.json" | "banned-players.json"))
            .ok_or_else(invalid)?;
        let name = entry["name"]
            .as_str()
            .filter(|s| s.len() <= 256)
            .ok_or_else(invalid)?;
        // UUID parsing normalizes alternate spellings. Preserve one reservation
        // per source/native UUID, including when the guest installed duplicates.
        if !identities.insert((source, native)) {
            continue;
        }
        let (issuer, subject) = identity(native);
        sqlx::query("INSERT INTO server_import_identities(job_id,server_id,source,native_uuid,display_name,issuer,subject,status) VALUES($1,$2,$3,$4,$5,$6,$7,'pending')").bind(job).bind(server).bind(source).bind(native).bind(name).bind(issuer).bind(subject).execute(&mut *db).await?;
        resolve(db, native).await?;
    }
    // Import has already installed these settings. Advance the generation so a
    // re-import cannot collide with an earlier guest settings-apply receipt.
    sqlx::query("UPDATE servers SET settings=$2,settings_revision=settings_revision+1,settings_applied_revision=settings_revision+1 WHERE id=$1")
        .bind(server).bind(&result["settings"]).execute(&mut *db).await?;
    let changed=sqlx::query("UPDATE servers SET import_state='verified',desired='stopped',observed='stopped',visibility=CASE WHEN $3 AND coalesce(runtime->>'required_client_mods','false')<>'true' AND coalesce(capabilities->>'connection_mode','proxy')<>'direct' THEN 'invite' ELSE visibility END,last_observed_at=now() WHERE id=$1 AND import_job_id=$2 AND import_state='pending'")
        .bind(server).bind(job).bind(result["properties"]["white-list"]=="true").execute(&mut *db).await?.rows_affected();
    if changed != 1 {
        return Err(invalid());
    }
    Ok(())
}

/// Current mapping status is read from reservations so first-login resolution is visible.
pub async fn report(
    axum::extract::State(app): axum::extract::State<crate::App>,
    actor: Actor,
    axum::extract::Path(server): axum::extract::Path<Uuid>,
) -> Result<axum::Json<Value>> {
    let mut tx = app.db.begin().await?;
    crate::hosting::server_permission(&mut tx, actor.id, server, true).await?;
    let report:Value=sqlx::query_scalar("SELECT jsonb_build_object('state',s.import_state,'runtime_ref',s.import_runtime_ref,'job_id',s.import_job_id,'job_state',j.state,'job',CASE WHEN j.id IS NOT NULL THEN jsonb_build_object('id',j.id,'kind',j.kind,'state',j.state,'progress',jsonb_build_object('phase',j.progress->'phase','bytes_done',j.progress->'bytes_done','bytes_total',j.progress->'bytes_total','percent',j.progress->'percent'),'can_inspect',(j.actor=$2 OR $3)) END,'verification',j.result,'identities',coalesce((SELECT jsonb_agg(to_jsonb(i) ORDER BY i.source,i.native_uuid) FROM server_import_identities i WHERE i.job_id=s.import_job_id),'[]'::jsonb)) FROM servers s LEFT JOIN jobs j ON j.id=s.import_job_id WHERE s.id=$1")
        .bind(server).bind(actor.id).bind(actor.admin).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(axum::Json(report))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn floodgate_xuid_is_unsigned_and_names_are_not_identity_keys() {
        assert_eq!(
            identity(Uuid::from_u128(2533274790395901)),
            ("bedrock", "2533274790395901".into())
        );
        let java = Uuid::new_v4();
        assert_eq!(identity(java), ("java", java.to_string()));
        assert_eq!(identity(Uuid::nil()).0, "java");
    }
}
