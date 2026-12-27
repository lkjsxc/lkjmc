//! Destructive lifecycle operations retain history and default to a final backup.
use crate::{
    auth::{Actor, audit},
    commands::{Command, job},
    error::{Error, Result},
};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

pub async fn delete(db: &mut PgConnection, actor: &Actor, command: &Command) -> Result<Value> {
    let Command::ServerDelete { id, skip_backup } = command else {
        return Err(Error::forbidden());
    };
    let row = sqlx::query("SELECT * FROM servers WHERE id=$1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut *db)
        .await?
        .ok_or_else(Error::missing)?;
    // The original owner or platform administrator can retry after tombstoning.
    if row.get::<Option<Uuid>, _>("owner") != Some(actor.id) && !actor.admin {
        return Err(Error::forbidden());
    }
    if let Some(job_id) = row.get::<Option<Uuid>, _>("delete_job_id") {
        let stored: Value = sqlx::query_scalar("SELECT payload FROM jobs WHERE id=$1")
            .bind(job_id)
            .fetch_one(&mut *db)
            .await?;
        if stored["skip_backup"] != json!(skip_backup) {
            return Err(Error::conflict(
                "text.waiting_for_an_earlier_server_operation_to_recover",
            ));
        }
        return Ok(
            json!({"job_id":job_id,"deleted":row.get::<Option<chrono::DateTime<chrono::Utc>>,_>("deleted_at").is_some()}),
        );
    }
    let busy:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM jobs WHERE server_id=$1 AND worker='host' AND state IN ('queued','leased','waiting'))").bind(id).fetch_one(&mut *db).await?;
    if row.get::<String, _>("kind") != "custom"
        || row.get::<bool, _>("maintenance")
        || row.get::<Option<Value>, _>("inspection").is_some()
        || row.get::<String, _>("observed") == "unprovisioned"
        || busy
    {
        return Err(Error::conflict(
            "text.waiting_for_an_earlier_server_operation_to_recover",
        ));
    }
    let backup = if *skip_backup {
        None
    } else {
        crate::hosting::backup_room_for(db, *id).await?;
        Some(Uuid::new_v4())
    };
    if let Some(backup) = backup {
        sqlx::query("INSERT INTO backups(id,server_id,kind,state,pinned) VALUES($1,$2,'server','queued',true)").bind(backup).bind(id).execute(&mut *db).await?;
    }
    let payload = json!({"skip_backup":skip_backup,"backup_id":backup});
    let result = job(
        db,
        actor.id,
        Some(*id),
        "host",
        "server.delete",
        payload.clone(),
    )
    .await?;
    sqlx::query("UPDATE servers SET desired='stopped',maintenance=true,maintenance_job_id=$2,delete_job_id=$2 WHERE id=$1").bind(id).bind(result["job_id"].as_str().and_then(|s|s.parse::<Uuid>().ok())).execute(&mut *db).await?;
    audit(db, actor.id, "server.delete", id, payload).await?;
    Ok(result)
}

pub async fn restore(
    db: &mut PgConnection,
    actor: &Actor,
    source: Uuid,
    backup: Uuid,
) -> Result<Value> {
    let source_row = sqlx::query("SELECT owner,kind FROM servers WHERE id=$1 FOR SHARE")
        .bind(source)
        .fetch_optional(&mut *db)
        .await?
        .ok_or_else(Error::missing)?;
    let owner: Uuid = source_row
        .get::<Option<Uuid>, _>("owner")
        .ok_or_else(Error::forbidden)?;
    if (actor.id != owner && !actor.admin) || source_row.get::<String, _>("kind") != "custom" {
        return Err(Error::forbidden());
    }
    let manifest:Value=sqlx::query_scalar("SELECT manifest FROM backups WHERE id=$1 AND server_id=$2 AND kind='server' AND state='ready' FOR SHARE").bind(backup).bind(source).fetch_optional(&mut *db).await?.ok_or_else(||Error::conflict("text.backup_verification_is_missing"))?;
    let c = &manifest["configuration"];
    // Never guess a runtime or settings revision for a historical archive.
    if c["software"].as_str().is_none()
        || c["version"].as_str().is_none()
        || c["memory_mib"].as_i64().is_none()
        || c["cpu_millis"].as_i64().is_none()
        || c["storage_mib"].as_i64().is_none()
        || c["settings"].as_object().is_none()
        || c["settings_revision"].as_i64().is_none()
        || c["settings_applied_revision"].as_i64().is_none()
    {
        return Err(Error::conflict("text.backup_verification_is_missing"));
    }
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("quota:{owner}"))
        .execute(&mut *db)
        .await?;
    let available:bool=sqlx::query_scalar("SELECT (SELECT count(*) FROM servers WHERE owner=$1 AND deleted_at IS NULL)<a.server_count AND (SELECT coalesce(sum(storage_mib),0) FROM servers WHERE owner=$1 AND deleted_at IS NULL)+$2<=a.storage_mib AND $3<=a.memory_mib AND $4<=a.cpu_millis FROM effective_hosting_allowances a WHERE account_id=$1")
        .bind(owner).bind(c["storage_mib"].as_i64()).bind(c["memory_mib"].as_i64()).bind(c["cpu_millis"].as_i64()).fetch_one(&mut *db).await?;
    if !available {
        return Err(Error::conflict(
            "text.this_exceeds_your_server_creation_allowance_ask_an_admi_34c36ec796",
        ));
    }
    crate::hosting::restore_room_for(
        db,
        manifest["bytes"].as_i64(),
        c["storage_mib"].as_i64().unwrap_or(0),
    )
    .await?;
    let target = Uuid::new_v4();
    let name = format!(
        "{} restore",
        c["name"]
            .as_str()
            .unwrap_or("Server")
            .chars()
            .take(48)
            .collect::<String>()
    );
    // Legacy guests cannot reconstruct these grants from a runtime descriptor.
    // Historical archives without grants stay unverified; never infer them from software.
    let capabilities = if c["runtime"].is_null() {
        crate::server_runtime::legacy_ingress_capabilities(&c["capabilities"])
    } else {
        json!({})
    };
    sqlx::query("INSERT INTO servers(id,owner,name,kind,visibility,software,version,memory_mib,cpu_millis,storage_mib,runtime,settings,settings_revision,settings_applied_revision,restored_from_backup,maintenance,capabilities) VALUES($1,$2,$3,'custom','private',$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,true,$14)")
        .bind(target).bind(owner).bind(name).bind(c["software"].as_str()).bind(c["version"].as_str()).bind(c["memory_mib"].as_i64().and_then(|n|i32::try_from(n).ok())).bind(c["cpu_millis"].as_i64().and_then(|n|i32::try_from(n).ok())).bind(c["storage_mib"].as_i64()).bind(c.get("runtime").filter(|v|!v.is_null())).bind(&c["settings"]).bind(c["settings_revision"].as_i64()).bind(c["settings_applied_revision"].as_i64()).bind(backup).bind(capabilities).execute(&mut *db).await?;
    let payload = json!({"backup_id":backup,"source_server_id":source});
    let queued = job(
        db,
        actor.id,
        Some(target),
        "host",
        "server.restore",
        payload.clone(),
    )
    .await?;
    sqlx::query("UPDATE servers SET maintenance_job_id=$2 WHERE id=$1")
        .bind(target)
        .bind(
            queued["job_id"]
                .as_str()
                .and_then(|s| s.parse::<Uuid>().ok()),
        )
        .execute(&mut *db)
        .await?;
    audit(db, actor.id, "server.restore", target, payload).await?;
    Ok(json!({"server_id":target,"job_id":queued["job_id"],"state":"queued"}))
}

pub async fn backups(
    axum::extract::State(app): axum::extract::State<crate::App>,
    actor: Actor,
    axum::extract::Path(id): axum::extract::Path<Uuid>,
) -> Result<axum::Json<Value>> {
    let allowed:bool=sqlx::query_scalar("SELECT owner=$2 OR EXISTS(SELECT 1 FROM accounts WHERE id=$2 AND administrator) FROM servers WHERE id=$1 AND kind='custom'").bind(id).bind(actor.id).fetch_optional(&app.db).await?.unwrap_or(false);
    if !allowed {
        return Err(Error::forbidden());
    }
    let list:Value=sqlx::query_scalar("SELECT coalesce(jsonb_agg(jsonb_build_object('id',id,'state',state,'pinned',pinned,'created_at',created_at,'completed_at',completed_at) ORDER BY created_at DESC),'[]') FROM backups WHERE server_id=$1 AND kind='server'").bind(id).fetch_one(&app.db).await?;
    Ok(axum::Json(json!({"server_id":id,"backups":list})))
}

/// Deleted servers whose retained backups their owner or a platform administrator
/// can still restore. The tombstone is renamed, so the name comes from the backup.
pub async fn retained(db: &sqlx::PgPool, actor: Uuid) -> Result<Value> {
    Ok(sqlx::query_scalar("SELECT coalesce(jsonb_agg(jsonb_build_object('id',s.id,'deleted_at',s.deleted_at,'name',(SELECT b.manifest->'configuration'->>'name' FROM backups b WHERE b.server_id=s.id AND b.kind='server' AND b.state='ready' ORDER BY b.created_at DESC LIMIT 1),'backups',(SELECT count(*) FROM backups b WHERE b.server_id=s.id AND b.kind='server' AND b.state='ready')) ORDER BY s.deleted_at DESC,s.id),'[]') FROM servers s WHERE s.deleted_at IS NOT NULL AND s.kind='custom' AND (s.owner=$1 OR EXISTS(SELECT 1 FROM accounts WHERE id=$1 AND administrator)) AND EXISTS(SELECT 1 FROM backups b WHERE b.server_id=s.id AND b.kind='server' AND b.state='ready')").bind(actor).fetch_one(db).await?)
}
