use crate::{
    App,
    auth::{Actor, audit},
    commands::{Command, job, label},
    error::{Error, Result},
};
use axum::{
    Json,
    extract::{Multipart, Path, State},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

pub async fn server_permission(
    db: &mut PgConnection,
    actor: Uuid,
    id: Uuid,
    administer: bool,
) -> Result<()> {
    let allowed:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM servers s WHERE s.id=$1 AND s.deleted_at IS NULL AND s.delete_job_id IS NULL AND (s.owner=$2 OR EXISTS(SELECT 1 FROM accounts a WHERE a.id=$2 AND a.administrator) OR EXISTS(SELECT 1 FROM server_members m WHERE m.server_id=s.id AND m.account_id=$2 AND (m.role='administrator' OR (NOT $3 AND m.role='operator'))) OR EXISTS(SELECT 1 FROM communities c JOIN community_members m ON m.community_id=c.id WHERE c.id=s.community_id AND m.account_id=$2 AND m.administrator)))")
        .bind(id).bind(actor).bind(administer).fetch_one(db).await?;
    if !allowed {
        return Err(Error::forbidden());
    }
    Ok(())
}
pub async fn can_join(db: &mut PgConnection, actor: Uuid, id: Uuid) -> Result<()> {
    can_remain(db, actor, id).await?;
    let maintenance: bool = sqlx::query_scalar("SELECT maintenance FROM servers WHERE id=$1")
        .bind(id)
        .fetch_one(&mut *db)
        .await?;
    if maintenance && !join_start_in_progress(db, id).await? {
        return Err(Error::unavailable(
            "text.saving_stopping_or_maintenance_is_in_progress_please_wa_e376ea519e",
        ));
    }
    Ok(())
}
/// Also projected into the player views, so that a list offers exactly what joining accepts.
pub(crate) const START_IN_PROGRESS_SQL: &str = "(s.desired='running' AND s.inspection IS NULL AND EXISTS(SELECT 1 FROM jobs sj WHERE sj.id=s.maintenance_job_id AND sj.server_id=s.id AND sj.worker='host' AND sj.kind='server.start' AND sj.state IN ('leased','waiting') AND sj.host_authorized_at IS NOT NULL))";
// Only the exact host-authorized start may keep a queued join waiting through
// the maintenance fence. Backups, restores, inspections, stops and manual
// maintenance remain closed. The route still requires fresh runtime readiness.
pub(crate) async fn join_start_in_progress(db: &mut PgConnection, id: Uuid) -> Result<bool> {
    Ok(sqlx::query_scalar(&format!(
        "SELECT {START_IN_PROGRESS_SQL} FROM servers s WHERE s.id=$1"
    ))
    .bind(id)
    .fetch_one(db)
    .await?)
}
pub async fn can_remain(db: &mut PgConnection, actor: Uuid, id: Uuid) -> Result<()> {
    let server = sqlx::query("SELECT server_enterable(s,$2) AS allowed,s.visibility='society' AS society FROM servers s WHERE s.id=$1 AND s.deleted_at IS NULL AND s.delete_job_id IS NULL")
        .bind(id).bind(actor).fetch_optional(db).await?.ok_or_else(Error::forbidden)?;
    if server.get::<bool, _>("allowed") {
        return Ok(());
    }
    // Say what to do instead of only refusing: anyone in the Society can get in.
    Err(if server.get::<bool, _>("society") {
        Error {
            message: "text.only_for_the_society_link_discord_first".into(),
            ..Error::forbidden()
        }
    } else {
        Error::forbidden()
    })
}
pub async fn wake(db: &mut PgConnection, actor: Uuid, id: Uuid) -> Result<Value> {
    wake_request(db, actor, id, false).await
}
pub(crate) async fn wake_for_join(db: &mut PgConnection, actor: Uuid, id: Uuid) -> Result<Value> {
    wake_request(db, actor, id, true).await
}
async fn wake_request(
    db: &mut PgConnection,
    actor: Uuid,
    id: Uuid,
    automatic: bool,
) -> Result<Value> {
    let row = sqlx::query("SELECT * FROM servers WHERE id=$1 AND deleted_at IS NULL AND delete_job_id IS NULL FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut *db)
        .await?
        .ok_or_else(Error::missing)?;
    // The host checks this again. Refused only there, the request would keep its allowance.
    if row.get::<String, _>("visibility") == "closed" {
        server_permission(db, actor, id, false).await?;
        return Err(Error::conflict(
            "text.nobody_can_join_this_server_choose_who_can_before_starting",
        ));
    }
    can_remain(db, actor, id).await?;
    let inspection: Option<Value> = row.get("inspection");
    if inspection.is_some() {
        server_permission(db, actor, id, true).await?;
        let busy: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM jobs WHERE server_id=$1 AND worker='host' AND state='leased')").bind(id).fetch_one(&mut *db).await?;
        if busy || row.get::<Option<Uuid>, _>("maintenance_job_id").is_some() {
            return Err(Error::conflict(
                "text.wait_for_the_current_file_operation_before_starting_minecraft",
            ));
        }
        // Transfer guest ownership under the server row lock; stale cleanup cannot stop the game.
        sqlx::query("UPDATE servers SET inspection=NULL,maintenance=false WHERE id=$1")
            .bind(id)
            .execute(&mut *db)
            .await?;
        sqlx::query("UPDATE jobs SET state='cancelled',result='{\"effect\":\"superseded\"}'::jsonb,progress='{\"phase\":\"cancelled\"}'::jsonb,updated_at=now() WHERE server_id=$1 AND kind='server.inspection' AND state IN ('queued','waiting')").bind(id).execute(&mut *db).await?;
    }
    if row.get::<bool, _>("maintenance")
        && inspection.is_none()
        && !(automatic && join_start_in_progress(db, id).await?)
    {
        return Err(Error::unavailable("text.this_server_is_under_maintenance"));
    }
    let observed: String = row.get("observed");
    if observed == "running"
        && row
            .get::<Option<chrono::DateTime<chrono::Utc>>, _>("last_observed_at")
            .is_some_and(|t| t > chrono::Utc::now() - chrono::Duration::seconds(45))
    {
        return Ok(json!({"server_id":id,"state":"running"}));
    }
    if let Some(job_id)=sqlx::query_scalar::<_,Uuid>("SELECT id FROM jobs WHERE server_id=$1 AND kind IN ('server.create','server.start','server.stop','server.restore') AND state IN ('queued','leased','waiting')").bind(id).fetch_optional(&mut *db).await? {
        return Ok(json!({"job_id":job_id,"state":"waiting"}));
    }
    reserve_capacity(db, id).await?;
    // The official servers keep their own reserve. One already meant to run, or whose files were
    // just open, is in the host's report already.
    if row.get::<String, _>("kind") == "custom"
        && row.get::<String, _>("desired") != "running"
        && inspection.is_none()
    {
        room_for(
            db,
            row.get::<i32, _>("memory_mib").into(),
            row.get::<i32, _>("cpu_millis").into(),
            0,
        )
        .await?;
    }
    if observed == "unprovisioned" {
        return Err(Error::conflict("text.server_creation_has_not_finished"));
    }
    sqlx::query("UPDATE servers SET desired='running',error=NULL WHERE id=$1")
        .bind(id)
        .execute(&mut *db)
        .await?;
    job(
        db,
        actor,
        Some(id),
        "host",
        "server.start",
        json!({"server_id":id,"automatic":automatic}),
    )
    .await
}
/// What the host last said it can still take. Core never works this out from its own records.
#[derive(sqlx::FromRow)]
pub(crate) struct Room {
    memory_mib: i64,
    cpu_millis: i64,
    storage_mib: i64,
    backup_mib: Option<i64>,
    restore_mib: Option<i64>,
    busy: bool,
}
impl Room {
    pub(crate) fn refusal(&self, memory: i64, cpu: i64, storage: i64) -> Option<&'static str> {
        if self.busy {
            Some("host_busy")
        } else if memory > self.memory_mib || cpu > self.cpu_millis || storage > self.storage_mib {
            Some("host_full")
        } else {
            None
        }
    }
}
/// None without a report that is recent and newer than the last operation that shut a guest down,
/// whose room it would miss: the request is then queued, and the host decides. Creating a server
/// and opening its files run its guest for a while, and so does a start that failed.
pub(crate) async fn room(db: &mut PgConnection) -> Result<Option<Room>> {
    Ok(sqlx::query_as("SELECT memory_mib,cpu_millis,storage_mib,backup_mib,restore_mib,busy OR EXISTS(SELECT 1 FROM jobs WHERE worker='host' AND kind IN ('server.backup','official.backup') AND state='leased' AND lease_until>now()) AS busy FROM host_room WHERE observed_at>now()-interval '2 minutes' AND NOT EXISTS(SELECT 1 FROM jobs WHERE worker='host' AND updated_at>observed_at AND (kind IN ('server.stop','server.delete') OR state IN ('succeeded','failed') AND kind IN ('server.create','server.inspection','server.import','server.install','server.file.write','server.file.delete','server.directory.create','server.operator') OR state='failed' AND kind='server.start')) ORDER BY observed_at DESC LIMIT 1")
        .fetch_optional(db).await?)
}
async fn room_for(db: &mut PgConnection, memory: i64, cpu: i64, storage: i64) -> Result<()> {
    let refusal = room(db)
        .await?
        .and_then(|r| r.refusal(memory, cpu, storage));
    match refusal {
        None => Ok(()),
        Some(code) => Err(Error {
            code,
            ..Error::conflict(if code == "host_busy" {
                "text.a_backup_is_running_try_again_when_it_is_over"
            } else {
                "text.there_is_no_room_for_another_server_now"
            })
        }),
    }
}
/// Declines a backup that the host has no room for, before anything is queued or stopped.
pub(crate) async fn backup_room_for(db: &mut PgConnection, server: Uuid) -> Result<()> {
    let storage: i64 = sqlx::query_scalar("SELECT storage_mib::bigint FROM servers WHERE id=$1")
        .bind(server)
        .fetch_one(&mut *db)
        .await?;
    match room(db).await?.and_then(|r| r.backup_mib) {
        Some(room) if storage > room => {
            Err(Error::conflict("text.there_is_no_room_for_this_backup_now"))
        }
        _ => Ok(()),
    }
}
/// Declines a restore that the host has no room for, before a server is made or anything queued.
pub(crate) async fn restore_room_for(
    db: &mut PgConnection,
    archive_bytes: Option<i64>,
    storage: i64,
) -> Result<()> {
    let Some(room) = room(db).await? else {
        return Ok(());
    };
    let archive = archive_bytes.unwrap_or(0).max(0) as u64;
    let fits = room
        .restore_mib
        .is_none_or(|r| archive.div_ceil(1048576) <= r.max(0) as u64);
    if fits && storage <= room.storage_mib {
        Ok(())
    } else {
        Err(Error::conflict(
            "text.there_is_no_room_to_restore_this_backup_now",
        ))
    }
}
/// Running games and admitted file guests share the same owner resource allowance.
pub(crate) async fn reserve_capacity(db: &mut PgConnection, id: Uuid) -> Result<()> {
    let row = sqlx::query("SELECT * FROM servers WHERE id=$1")
        .bind(id)
        .fetch_one(&mut *db)
        .await?;
    if row.get::<String, _>("kind") != "custom" {
        return Ok(());
    }
    let owner: Uuid = row.get("owner");
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("quota:{owner}"))
        .execute(&mut *db)
        .await?;
    let rank = sqlx::query("SELECT * FROM effective_hosting_allowances WHERE account_id=$1")
        .bind(owner)
        .fetch_one(&mut *db)
        .await?;
    let usage = sqlx::query("SELECT count(*) AS count,coalesce(sum(memory_mib),0)::bigint AS memory,coalesce(sum(cpu_millis),0)::bigint AS cpu FROM servers WHERE deleted_at IS NULL AND owner=$1 AND id<>$2 AND (desired='running' OR inspection IS NOT NULL)").bind(owner).bind(id).fetch_one(&mut *db).await?;
    if usage.get::<i64, _>("count") >= rank.get::<i32, _>("concurrent_servers") as i64
        || usage.get::<i64, _>("memory") + row.get::<i32, _>("memory_mib") as i64
            > rank.get::<i32, _>("memory_mib") as i64
        || usage.get::<i64, _>("cpu") + row.get::<i32, _>("cpu_millis") as i64
            > rank.get::<i32, _>("cpu_millis") as i64
    {
        return Err(Error::conflict(
            "text.this_exceeds_your_tier_s_concurrent_server_memory_or_cp_5b73617ecf",
        ));
    }
    Ok(())
}
fn visibility(s: &str) -> Result<()> {
    if !matches!(s, "public" | "society" | "invite" | "private" | "closed") {
        return Err(Error::invalid("text.the_visibility_setting_is_invalid"));
    }
    Ok(())
}
pub fn safe_path(path: &str) -> Result<()> {
    if path.len() > 240
        || path.is_empty()
        || path.contains('\\')
        || path.starts_with('/')
        || path.chars().any(char::is_control)
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == ".." || part.starts_with('.'))
    {
        return Err(Error::invalid("text.the_file_destination_is_invalid"));
    }
    if crate::server_tools::protected(path) {
        return Err(Error::invalid(
            "text.system_managed_files_cannot_be_changed",
        ));
    }
    Ok(())
}

pub async fn command(
    app: &App,
    db: &mut PgConnection,
    actor: &Actor,
    command: &Command,
) -> Result<Value> {
    use Command::*;
    let me = actor.id;
    match command {
        ServerCreate {
            name,
            software,
            version,
            loader_version,
            memory_mib,
            cpu_millis,
            storage_mib,
            visibility: v,
            community,
            settings,
        } => {
            visibility(v)?;
            let name = label(name, 64)?;
            let version = label(version, 32)?;
            if !matches!(
                software.as_str(),
                "paper" | "purpur" | "folia" | "fabric" | "forge" | "neoforge" | "custom"
            ) {
                return Err(Error::invalid("text.the_server_software_is_invalid"));
            }
            if *memory_mib < 512 || *cpu_millis < 100 || *storage_mib < 1024 {
                return Err(Error::invalid("text.the_resource_allocation_is_too_small"));
            }
            if *cpu_millis % 1000 != 0 {
                return Err(Error::invalid(
                    "text.specify_whole_cpu_cores_for_virtual_machines",
                ));
            }
            if let Some(community) = community {
                let member:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM community_members WHERE community_id=$1 AND account_id=$2 AND administrator)").bind(community).bind(me).fetch_one(&mut *db).await?;
                if !member {
                    return Err(Error::forbidden());
                }
            }
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(format!("quota:{me}"))
                .execute(&mut *db)
                .await?;
            let rank =
                sqlx::query("SELECT * FROM effective_hosting_allowances WHERE account_id=$1")
                    .bind(me)
                    .fetch_one(&mut *db)
                    .await?;
            let usage=sqlx::query("SELECT count(*) AS count,coalesce(sum(storage_mib),0)::bigint AS storage FROM servers WHERE deleted_at IS NULL AND owner=$1").bind(me).fetch_one(&mut *db).await?;
            if usage.get::<i64, _>("count") >= rank.get::<i32, _>("server_count") as i64
                || usage.get::<i64, _>("storage") + storage_mib > rank.get::<i64, _>("storage_mib")
                || memory_mib > &rank.get::<i32, _>("memory_mib")
                || cpu_millis > &rank.get::<i32, _>("cpu_millis")
            {
                return Err(Error::conflict(
                    "text.this_exceeds_your_server_creation_allowance_ask_an_admi_34c36ec796",
                ));
            }
            room_for(db, (*memory_mib).into(), (*cpu_millis).into(), *storage_mib).await?;
            // Starting settings are an ordinary first revision: the first start
            // applies them before Minecraft generates the world (seed, mode).
            let (settings, settings_revision) = match settings {
                Some(doc) => {
                    let mut doc = doc.clone();
                    if let Some(object) = doc.as_object_mut() {
                        object.entry("jvm_args").or_insert(Value::Null);
                    }
                    crate::server_settings::validate(&doc, *memory_mib)?;
                    (doc, 1_i64)
                }
                None => (json!({"properties":{},"configs":{},"jvm_args":null}), 0),
            };
            let id = Uuid::new_v4();
            let runtime =
                crate::presets::select(app, software, &version, loader_version.as_deref())?;
            sqlx::query("INSERT INTO servers(id,owner,community_id,name,kind,visibility,version,software,memory_mib,cpu_millis,storage_mib,runtime,capabilities,idle_seconds,settings,settings_revision) VALUES($1,$2,$3,$4,'custom',$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15)")
                .bind(id).bind(me).bind(community).bind(name).bind(v).bind(version).bind(software).bind(memory_mib).bind(cpu_millis).bind(storage_mib).bind(runtime.map(|r| serde_json::to_value(r).expect("runtime serialization"))).bind(runtime.map(|r| {let mut c=r.capabilities();c["proxy_join"]=json!(false);c["bedrock"]=json!(false);c}).unwrap_or(json!({}))).bind(runtime.map(|r|if r.required_client_mods {1800} else {r.memory_profile.idle_seconds() as i32}).unwrap_or(600)).bind(&settings).bind(settings_revision).execute(&mut *db).await?;
            let result = job(
                db,
                me,
                Some(id),
                "host",
                "server.create",
                json!({"server_id":id}),
            )
            .await?;
            Ok(json!({"server_id":id,"job_id":result["job_id"],"state":"queued"}))
        }
        ServerRuntimeMetadata {
            id,
            description,
            category,
            modpack,
            idle_seconds,
        } => {
            server_permission(db, me, *id, true).await?;
            if description.len() > 2048
                || category.len() > 64
                || !(60..=86400).contains(idle_seconds)
            {
                return Err(Error::invalid("text.the_resource_allocation_is_too_small"));
            }
            if let Some(pack) = modpack
                && (pack.name.is_empty()
                    || pack.name.len() > 200
                    || pack.version.is_empty()
                    || pack.version.len() > 64
                    || pack.url.as_ref().is_some_and(|u| {
                        reqwest::Url::parse(u).map_or(true, |v| v.scheme() != "https")
                    }))
            {
                return Err(Error::invalid("text.the_server_software_is_invalid"));
            }
            sqlx::query(
                "UPDATE servers SET capabilities=capabilities || $2,idle_seconds=$3 WHERE id=$1",
            )
            .bind(id)
            .bind(json!({"description":description,"category":category,"modpack":modpack.as_ref().map(crate::server_runtime::Modpack::listing)}))
            .bind(*idle_seconds as i32)
            .execute(db)
            .await?;
            Ok(json!({"server_id":id}))
        }
        ServerStart { id } => {
            server_permission(db, me, *id, false).await?;
            wake(db, me, *id).await
        }
        ServerStop { id } => {
            server_permission(db, me, *id, false).await?;
            let kind: String =
                sqlx::query_scalar("SELECT kind FROM servers WHERE id=$1 FOR UPDATE")
                    .bind(id)
                    .fetch_one(&mut *db)
                    .await?;
            if kind == "lobby" {
                return Err(Error::conflict(
                    "text.the_lobby_stays_running_use_the_host_maintenance_proced_2ee344616e",
                ));
            }
            let busy:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM jobs WHERE server_id=$1 AND worker='official' AND state IN ('queued','leased','waiting'))").bind(id).fetch_one(&mut *db).await?;
            if busy {
                return Err(Error::conflict(
                    "text.wait_for_world_operations_to_finish_before_stopping",
                ));
            }
            sqlx::query("UPDATE servers SET desired='stopped',maintenance=true WHERE id=$1")
                .bind(id)
                .execute(&mut *db)
                .await?;
            let queued = job(
                db,
                me,
                Some(*id),
                "host",
                "server.stop",
                json!({"server_id":id}),
            )
            .await?;
            sqlx::query("UPDATE servers SET maintenance_job_id=$2 WHERE id=$1 AND maintenance_job_id IS NULL").bind(id).bind(super::services::uuid(&queued,"job_id")?).execute(&mut *db).await?;
            Ok(queued)
        }
        ServerJoin { id } => {
            // Commands already hold the account lock. Bind to the live session while
            // holding its row, including a game adapter's originally verified session.
            let session = sqlx::query(
                "SELECT * FROM game_sessions WHERE account_id=$1 AND lease_until>now() FOR UPDATE",
            )
            .bind(me)
            .fetch_optional(&mut *db)
            .await?
            .ok_or_else(|| {
                Error::conflict(match app.config.public_game_address() {
                    Some(address) => crate::system_message::SystemMessage::new(
                        "text.connect_to_0_first_and_wait_in_the_lobby",
                    )
                    .with("0", address),
                    None => "text.connect_to_the_lobby_first".into(),
                })
            })?;
            let session_id: Uuid = session.get("session_id");
            if actor
                .session_hash
                .strip_prefix("game:")
                .is_some_and(|value| Uuid::parse_str(value).ok() != Some(session_id))
            {
                return Err(Error::conflict(
                    "text.your_game_session_has_changed_choose_the_destination_again",
                ));
            }
            can_join(db, me, *id).await?;
            crate::world::not_in_combat(db, me).await?;
            let server = sqlx::query("SELECT name,software,capabilities FROM servers WHERE id=$1")
                .bind(id)
                .fetch_one(&mut *db)
                .await?;
            let capabilities: Value = server.get("capabilities");
            if !crate::server_listing::supports_proxy(&capabilities) {
                return Err(Error::conflict(
                    "text.this_server_does_not_yet_support_joining_through_the_lo_230baeb850",
                ));
            }
            if session.get::<String, _>("client") == "bedrock"
                && !crate::server_listing::supports_bedrock(
                    &json!({"software":server.get::<String, _>("software"),"capabilities":capabilities}),
                )
            {
                return Err(Error::conflict(
                    "text.this_server_does_not_support_bedrock_players",
                ));
            }
            let pending = sqlx::query("SELECT * FROM jobs WHERE actor=$1 AND kind='player.join' AND state IN ('queued','waiting','leased') ORDER BY created_at FOR UPDATE")
                .bind(me).fetch_all(&mut *db).await?;
            for previous in &pending {
                let observed: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM game_session_history h WHERE h.account_id=$1 AND h.session_id=$2 AND h.server_id=$3 AND h.profile_id=$4 AND h.last_seen_at >= $5 AND h.last_seen_at <= now() AND h.started_at <= h.last_seen_at)")
                    .bind(me).bind(session_id).bind(previous.get::<Option<Uuid>,_>("server_id"))
                    .bind(session.get::<Uuid,_>("profile_id")).bind(previous.get::<chrono::DateTime<chrono::Utc>,_>("created_at"))
                    .fetch_one(&mut *db).await?;
                if previous.get::<Value, _>("payload")["session_id"] == json!(session_id)
                    && (observed
                        || session.get::<Option<Uuid>, _>("server_id")
                            == previous.get::<Option<Uuid>, _>("server_id"))
                    && previous.get::<Option<Uuid>, _>("server_id") != Some(*id)
                {
                    return Err(Error::conflict(
                        "text.your_arrival_is_still_being_confirmed_wait_before_choos_f9bcbb55a1",
                    ));
                }
                if previous.get::<Value, _>("payload")["session_id"] == json!(session_id)
                    && previous.get::<Option<Uuid>, _>("server_id") == Some(*id)
                {
                    return Ok(
                        json!({"job_id":previous.get::<Uuid,_>("id"),"state":previous.get::<String,_>("state"),"coalesced":true,"server_name":server.get::<String,_>("name")}),
                    );
                }
                if previous.get::<Value, _>("payload")["session_id"] == json!(session_id)
                    && previous.get::<Value, _>("progress")["phase"] == "connecting"
                {
                    return Err(Error::conflict(
                        "text.a_transfer_is_already_connecting_wait_for_arrival_or_fa_542445d40d",
                    ));
                }
            }
            let mut superseded = Vec::new();
            for previous in pending {
                if previous.get::<Value, _>("payload")["session_id"] == json!(session_id) {
                    superseded.push(previous.get::<Value, _>("payload")["server_name"].clone());
                }
                sqlx::query("UPDATE jobs SET state='cancelled',error='A newer destination or game session replaced this request.',result=$2,progress=progress||'{\"phase\":\"cancelled\"}'::jsonb,lease_until=NULL,updated_at=now() WHERE id=$1")
                    .bind(previous.get::<Uuid,_>("id")).bind(json!({"effect":"none","reason":"superseded"})).execute(&mut *db).await?;
            }
            sqlx::query("UPDATE game_sessions SET pending_server_id=NULL,route_expires_at=NULL WHERE account_id=$1 AND session_id=$2")
                .bind(me).bind(session_id).execute(&mut *db).await?;
            // Bound the global proxy queue, including sleeping destinations.
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('player.join.queue',0))")
                .execute(&mut *db)
                .await?;
            let queued: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind='player.join' AND state IN ('queued','waiting','leased')")
                .fetch_one(&mut *db).await?;
            if queued >= 256 {
                return Err(Error::conflict(
                    "text.the_travel_queue_is_full_stay_connected_and_try_again_shortly",
                ));
            }
            wake_for_join(db, me, *id).await?;
            let mut result = job(
                db,
                me,
                Some(*id),
                "proxy",
                "player.join",
                json!({"server_id":id,"server_name":server.get::<String,_>("name"),
                    "session_id":session_id,"native_uuid":session.get::<Uuid,_>("native_uuid"),
                    "profile_id":session.get::<Uuid,_>("profile_id"),"superseded":superseded}),
            )
            .await?;
            result["server_name"] = json!(server.get::<String, _>("name"));
            Ok(result)
        }
        ServerConfigure {
            id,
            name,
            visibility: v,
        } => {
            server_permission(db, me, *id, true).await?;
            visibility(v)?;
            // Everyone passes through the lobby, and the official world is for everyone.
            let changed = sqlx::query("UPDATE servers SET name=$2,visibility=$3 WHERE id=$1 AND (kind='custom' OR $3 NOT IN ('society','closed'))")
                .bind(id)
                .bind(label(name, 64)?)
                .bind(v)
                .execute(db)
                .await?;
            if changed.rows_affected() == 0 {
                return Err(Error::invalid("text.the_visibility_setting_is_invalid"));
            }
            Ok(json!({"updated":true}))
        }
        ServerMember { id, member, role } => {
            server_permission(db, me, *id, true).await?;
            let owner: Option<Uuid> =
                sqlx::query_scalar("SELECT owner FROM servers WHERE id=$1 FOR UPDATE")
                    .bind(id)
                    .fetch_one(&mut *db)
                    .await?;
            if Some(*member) == owner {
                return Err(Error::conflict(
                    "text.the_server_owner_cannot_be_removed_or_demoted",
                ));
            }
            if let Some(role) = role {
                if !matches!(role.as_str(), "guest" | "operator" | "administrator") {
                    return Err(Error::invalid("text.the_role_is_invalid"));
                }
                sqlx::query("INSERT INTO server_members(server_id,account_id,role) VALUES($1,$2,$3) ON CONFLICT(server_id,account_id) DO UPDATE SET role=$3").bind(id).bind(member).bind(role).execute(&mut *db).await?;
            } else {
                sqlx::query("DELETE FROM server_members WHERE server_id=$1 AND account_id=$2")
                    .bind(id)
                    .bind(member)
                    .execute(&mut *db)
                    .await?;
            }
            audit(
                db,
                me,
                "server.member",
                id,
                json!({"member":member,"role":role}),
            )
            .await?;
            Ok(json!({"updated":true}))
        }
        ServerConsole { id, line } => {
            server_permission(db, me, *id, true).await?;
            let line = label(line, 1024)?;
            if line.contains(['\n', '\r', '\0']) {
                return Err(Error::invalid(
                    "text.send_console_commands_one_line_at_a_time",
                ));
            }
            let kind: String = sqlx::query_scalar("SELECT kind FROM servers WHERE id=$1")
                .bind(id)
                .fetch_one(&mut *db)
                .await?;
            if kind != "custom" && !actor.admin {
                return Err(Error::forbidden());
            }
            audit(db, me, "server.console", id, json!({"command":line})).await?;
            job(
                db,
                me,
                Some(*id),
                "host",
                "server.console",
                json!({"line":line}),
            )
            .await
        }
        ServerLogs { .. }
        | ServerFiles { .. }
        | ServerFileRead { .. }
        | ServerFileWrite { .. }
        | ServerDirectoryCreate { .. }
        | ServerFileDelete { .. }
        | ServerOperator { .. } => crate::server_tools::command(db, actor, command).await,
        ServerInstall { id, artifact, path } => {
            server_permission(db, me, *id, true).await?;
            safe_path(path)?;
            let row=sqlx::query("SELECT a.id,a.kind,s.kind AS server_kind,s.desired,s.observed FROM artifacts a JOIN servers s ON s.id=a.server_id WHERE a.id=$1 AND a.server_id=$2").bind(artifact).bind(id).fetch_optional(&mut *db).await?.ok_or_else(Error::missing)?;
            if row.get::<String, _>("kind") != "world" && crate::server_tools::world_data(path) {
                return Err(Error::invalid(
                    "text.individual_world_data_files_are_protected_upload_a_comp_f94fab7c78",
                ));
            }
            if row.get::<String, _>("server_kind") != "custom" {
                return Err(Error::forbidden());
            }
            if row.get::<String, _>("observed") != "stopped"
                || row.get::<String, _>("desired") != "stopped"
            {
                return Err(Error::conflict(
                    "text.stop_the_server_before_applying_files",
                ));
            }
            job(
                db,
                me,
                Some(*id),
                "host",
                "server.install",
                json!({"artifact_id":artifact,"path":path}),
            )
            .await
        }
        ServerBackup { id } => {
            server_permission(db, me, *id, true).await?;
            let kind: String = sqlx::query_scalar("SELECT kind FROM servers WHERE id=$1")
                .bind(id)
                .fetch_one(&mut *db)
                .await?;
            if kind == "official" {
                return Err(Error::invalid(
                    "text.use_an_official_backup_to_save_official_server_data",
                ));
            }
            backup_room_for(db, *id).await?;
            let backup = Uuid::new_v4();
            sqlx::query(
                "INSERT INTO backups(id,server_id,kind,state) VALUES($1,$2,'server','queued')",
            )
            .bind(backup)
            .bind(id)
            .execute(&mut *db)
            .await?;
            job(
                db,
                me,
                Some(*id),
                "host",
                "server.backup",
                json!({"backup_id":backup}),
            )
            .await
        }
        ServerRestore { id, backup } => {
            crate::server_lifecycle::restore(db, actor, *id, *backup).await
        }
        OfficialBackup => {
            if !actor.admin {
                return Err(Error::forbidden());
            }
            let server = crate::world::official_server(db).await?;
            backup_room_for(db, server).await?;
            crate::services::queue_official_backup(db, me, server, None).await
        }
        BackupPin { id, pinned } => {
            if !actor.admin {
                return Err(Error::forbidden());
            }
            let changed = sqlx::query(
                "UPDATE backups SET pinned=$2 WHERE id=$1 AND kind='official' AND state='ready'",
            )
            .bind(id)
            .bind(pinned)
            .execute(&mut *db)
            .await?
            .rows_affected();
            if changed != 1 {
                return Err(Error::conflict(
                    "text.choose_a_completed_official_backup_that_has_not_started_pruning",
                ));
            }
            audit(db, me, "backup.pin", id, json!({"pinned":pinned})).await?;
            Ok(json!({"backup_id":id,"pinned":pinned}))
        }
        _ => Err(Error::invalid(
            "text.this_is_not_a_server_management_action",
        )),
    }
}

pub async fn upload(
    State(app): State<App>,
    actor: Actor,
    Path(server): Path<Uuid>,
    multipart: Multipart,
) -> Result<Json<Value>> {
    upload_checked(app, actor, server, multipart, false).await
}

/// Local-root transport only; the normal multipart permission/quota/storage path is shared.
/// No HTTP route or credential accepts this administrator flag.
pub async fn upload_administrator(
    app: App,
    account: Uuid,
    server: Uuid,
    multipart: Multipart,
) -> Result<Json<Value>> {
    let actor = Actor {
        id: account,
        admin: false,
        csrf: String::new(),
        session_hash: String::new(),
    };
    upload_checked(app, actor, server, multipart, true).await
}
async fn upload_checked(
    app: App,
    actor: Actor,
    server: Uuid,
    mut multipart: Multipart,
    administrator_required: bool,
) -> Result<Json<Value>> {
    let mut db = app.db.begin().await?;
    crate::deployment::enter(&mut db).await?;
    if administrator_required {
        let current=sqlx::query("SELECT administrator,merged_into,banned_until>now() AS banned FROM accounts WHERE id=$1 FOR UPDATE")
            .bind(actor.id).fetch_optional(&mut *db).await?.ok_or_else(Error::unauthorized)?;
        if !current.get::<bool, _>("administrator")
            || current.get::<Option<Uuid>, _>("merged_into").is_some()
            || current.get::<Option<bool>, _>("banned") == Some(true)
        {
            return Err(Error::forbidden());
        }
    }
    server_permission(&mut db, actor.id, server, true).await?;
    let quota: i64 = sqlx::query_scalar(
        "SELECT storage_mib*1024*1024 FROM servers WHERE id=$1 AND kind='custom'",
    )
    .bind(server)
    .fetch_optional(&mut *db)
    .await?
    .ok_or_else(Error::forbidden)?;
    let mut field = multipart
        .next_field()
        .await
        .map_err(|_| Error::invalid("text.the_file_could_not_be_read"))?
        .ok_or_else(|| Error::invalid("text.choose_a_file"))?;
    let name = field
        .file_name()
        .ok_or_else(|| Error::invalid("text.the_file_name_is_missing"))?
        .to_string();
    safe_path(&name)?;
    if name.contains('/') {
        return Err(Error::invalid("text.file_names_cannot_contain"));
    }
    let id = Uuid::new_v4();
    let temp = app
        .config
        .storage
        .join("artifacts")
        .join(format!("{id}.upload"));
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .await
        .map_err(Error::internal)?;
    let outcome=async {
        let mut digest=Sha256::new();let mut size=0_i64;
        while let Some(chunk)=field.chunk().await.map_err(|_|Error::invalid("text.the_upload_was_interrupted"))? {
            size+=chunk.len() as i64;if size>quota || size>1024*1024*1024 {return Err(Error::invalid("text.the_file_exceeds_the_size_limit"));}
            digest.update(&chunk);file.write_all(&chunk).await.map_err(Error::internal)?;
        }
        if size==0 {return Err(Error::invalid("text.empty_files_cannot_be_saved"));}
        file.sync_all().await.map_err(Error::internal)?;drop(file);
        let mut tx=db;server_permission(&mut tx,actor.id,server,true).await?;
        sqlx::query("SELECT id FROM servers WHERE id=$1 FOR UPDATE").bind(server).fetch_one(&mut *tx).await?;
        let used:i64=sqlx::query_scalar("SELECT coalesce(sum(bytes),0)::bigint FROM artifacts WHERE server_id=$1").bind(server).fetch_one(&mut *tx).await?;
        if used+size>quota {return Err(Error::conflict("text.stored_files_exceed_the_server_s_storage_allowance_remo_843d845370"));}
        let digest=hex::encode(digest.finalize());
        let kind=if name.ends_with(".jar"){"jar"}else if name.ends_with(".zip")||name.ends_with(".tar.gz"){"world"}else{"file"};
        // Object name is generated by the service and is never derived from the submitted filename.
        tokio::fs::rename(&temp,app.config.storage.join("artifacts").join(id.to_string())).await.map_err(Error::internal)?;
        sqlx::query("INSERT INTO artifacts(id,server_id,owner,sha256,bytes,name,kind) VALUES($1,$2,$3,$4,$5,$6,$7)").bind(id).bind(server).bind(actor.id).bind(&digest).bind(size).bind(&name).bind(kind).execute(&mut *tx).await?;
        tx.commit().await?;Ok(Json(json!({"id":id,"sha256":digest,"bytes":size,"name":name,"kind":kind})))
    }.await;
    if outcome.is_err() {
        let _ = tokio::fs::remove_file(temp).await;
    }
    outcome
}
