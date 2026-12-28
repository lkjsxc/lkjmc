mod direct;
pub use direct::route as direct_route;
mod backup;
mod backup_policy;
pub(crate) use backup_policy::queue as queue_official_backup;
pub use backup_policy::{maintenance as backup_maintenance, prune as backup_prune};
mod game;
pub(crate) mod join_state;
pub use backup::{control as backup_control, download as backup_download};
mod host;
mod identity;
pub use host::{context as host_context, host_room};
pub use identity::{ready as identity_ready, status as identity_status};
mod projection;
mod settlement;
pub use projection::projection;
mod voice;
pub use game::{
    game_command, game_connect, game_disconnect, game_event, game_heartbeat, game_linked,
    game_profile, game_route, game_view,
};
pub use voice::voice_token;

use crate::{
    App,
    auth::hash,
    error::{Error, Result},
};
use axum::{
    Json,
    extract::{FromRequestParts, Path, State},
    http::{header, request::Parts},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

#[derive(Clone)]
pub struct Service {
    pub id: Uuid,
    pub role: String,
    pub server_id: Option<Uuid>,
}
impl Service {
    pub fn require(&self, role: &str) -> Result<()> {
        if self.role != role {
            return Err(Error::forbidden());
        }
        Ok(())
    }
}
impl FromRequestParts<App> for Service {
    type Rejection = Error;
    async fn from_request_parts(parts: &mut Parts, app: &App) -> Result<Self> {
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or_else(Error::unauthorized)?;
        let row=sqlx::query("UPDATE service_credentials SET last_seen_at=now() WHERE token_hash=$1 AND revoked_at IS NULL RETURNING id,role,server_id").bind(hash(token)).fetch_optional(&app.db).await?.ok_or_else(Error::unauthorized)?;
        Ok(Self {
            id: row.get("id"),
            role: row.get("role"),
            server_id: row.get("server_id"),
        })
    }
}
pub async fn poll(State(app): State<App>, service: Service) -> Result<Json<Value>> {
    let mut tx = app.db.begin().await?;
    if service.role == "host" {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('host-job-dispatch',0))")
            .execute(&mut *tx)
            .await?;
    }
    let row=sqlx::query("SELECT j.id FROM jobs j LEFT JOIN servers s ON s.id=j.server_id WHERE j.worker=$1 AND (j.server_id=$2 OR $1 IN ('host','proxy')) AND (j.state='queued' OR j.state='waiting' AND j.updated_at<now()-interval '5 seconds' OR j.state='leased' AND j.lease_until<now()) AND ($1 NOT IN ('official','lobby') OR s.observed='running') AND ($1<>'host' OR ((j.kind='server.logs' OR s.maintenance_job_id IS NULL OR s.maintenance_job_id=j.id) AND NOT EXISTS(SELECT 1 FROM jobs other WHERE other.id<>j.id AND other.worker='host' AND other.server_id=j.server_id AND other.state='leased' AND other.lease_until>now()))) ORDER BY CASE WHEN j.kind='official.backup.prune' THEN 1 ELSE 0 END,j.updated_at,j.created_at FOR UPDATE OF j SKIP LOCKED LIMIT 1")
        .bind(&service.role).bind(service.server_id).fetch_optional(&mut *tx).await?;
    let Some(row) = row else {
        return Ok(Json(json!({"job":null})));
    };
    let lease = Uuid::new_v4();
    let id: Uuid = row.get("id");
    let value:Value=sqlx::query_scalar("UPDATE jobs SET state='leased',lease_token=$2,lease_owner=$3,lease_until=now()+interval '90 seconds',attempts=attempts+1,updated_at=now() WHERE id=$1 RETURNING to_jsonb(jobs)").bind(id).bind(lease).bind(service.id).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(json!({"job":value})))
}
#[derive(Deserialize)]
pub struct Ack {
    lease_token: Uuid,
    state: String,
    #[serde(default)]
    progress: Value,
    #[serde(default)]
    result: Value,
    error: Option<String>,
}
pub async fn ack(
    State(app): State<App>,
    service: Service,
    Path(id): Path<Uuid>,
    Json(request): Json<Ack>,
) -> Result<Json<Value>> {
    let mut tx = app.db.begin().await?;
    if service.role == "official" && matches!(request.state.as_str(), "succeeded" | "failed") {
        crate::economy::unpaused(&mut tx).await?;
    }
    let row = sqlx::query(
        "SELECT * FROM jobs WHERE id=$1 AND lease_owner=$2 AND lease_token=$3 FOR UPDATE",
    )
    .bind(id)
    .bind(service.id)
    .bind(request.lease_token)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| Error::conflict("text.the_job_lease_has_changed_recheck_the_result"))?;
    let old_state: String = row.get("state");
    if matches!(
        old_state.as_str(),
        "succeeded" | "failed" | "cancelled" | "delivery_unknown"
    ) {
        if matches!(
            request.state.as_str(),
            "succeeded" | "failed" | "delivery_unknown"
        ) && (old_state != request.state || row.get::<Value, _>("result") != request.result)
        {
            return Err(Error::conflict(
                "text.the_committed_result_does_not_match_the_world_save_reco_385005d976",
            ));
        }
        return Ok(Json(json!({"id":id,"state":old_state})));
    }
    if old_state != "leased" {
        return Err(Error::conflict("text.this_job_cannot_be_updated_right_now"));
    }
    // Expiry removes authority to begin another effect. A matching-generation
    // durable receipt may still settle below; it must never be discarded/replayed.
    if request.state == "leased"
        && row
            .get::<Option<chrono::DateTime<chrono::Utc>>, _>("lease_until")
            .is_none_or(|t| t <= chrono::Utc::now())
    {
        return Err(Error::conflict(
            "text.the_job_lease_expired_reconcile_saved_receipts_under_a_64e81ffc1d",
        ));
    }
    if !matches!(
        request.state.as_str(),
        "leased" | "waiting" | "succeeded" | "failed" | "delivery_unknown"
    ) {
        return Err(Error::invalid("text.the_job_state_is_invalid"));
    }
    let kind: String = row.get("kind");
    let actor: Uuid = row.get("actor");
    let payload: Value = row.get("payload");
    let server: Option<Uuid> = row.get("server_id");
    if request.state == "delivery_unknown" {
        service.require("host")?;
        let authorized = row.get::<Option<chrono::DateTime<chrono::Utc>>, _>("host_authorized_at");
        let receipt_authorized = request.result["authorized_at"]
            .as_str()
            .and_then(|s| s.parse::<chrono::DateTime<chrono::Utc>>().ok());
        let command = payload["line"]
            .as_str()
            .ok_or_else(|| Error::invalid("text.the_console_command_is_missing"))?;
        if kind != "server.console"
            || authorized.is_none()
            || authorized != receipt_authorized
            || request.result["effect"] != "uncertain"
            || request.result["job_id"] != json!(id)
            || request.result["command_sha256"] != json!(hash(&format!("{command}\n")))
            // A machine that is down cannot show its receipt, and must not wait for it either.
            || request.result["machine_stopped"] != true
                && (request.result["prepared_receipt"] != true
                    || request.result["prepared_lease_token"]
                        .as_str()
                        .and_then(|s| s.parse::<Uuid>().ok())
                        .is_none())
        {
            return Err(Error::invalid(
                "text.the_saved_console_delivery_receipt_does_not_match_this_ce5e798cad",
            ));
        }
    }
    if kind == "player.join" && !payload["session_id"].is_null() {
        if matches!(request.state.as_str(), "succeeded" | "failed") {
            return Err(Error::conflict(
                "text.confirm_the_session_bound_arrival_or_fence_through_the_b69fb81d3d",
            ));
        }
        if row.get::<Value, _>("progress")["phase"] == "connecting"
            && (request.state != "leased"
                || (request.progress != json!({}) && request.progress["phase"] != "connecting"))
        {
            return Err(Error::conflict(
                "text.a_connecting_transfer_must_retain_its_phase_until_fenced",
            ));
        }
    }
    if request.state == "succeeded" {
        settlement::success(&mut tx, id, actor, server, &kind, &payload, &request.result).await?;
    } else if request.state == "failed" {
        if kind == "official.backup.prune" {
            return Err(Error::conflict(
                "text.recover_interrupted_pruning_with_the_same_job",
            ));
        }
        if kind == "official.backup" {
            let started: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM official_backup_steps WHERE job_id=$1)",
            )
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
            if started {
                return Err(Error::conflict(
                    "text.recover_the_job_holding_the_save_barrier_instead_of_mar_4d78b2ca8d",
                ));
            }
        }
        if matches!(service.role.as_str(), "official" | "host")
            && !matches!(
                request.result.get("effect").and_then(Value::as_str),
                Some("none" | "rolled_back")
            )
        {
            return Err(Error::conflict(
                "text.finish_recovering_changes_before_marking_this_job_failed",
            ));
        }
        settlement::failure(&mut tx, id, actor, server, &kind, &payload).await?;
        if kind == "server.start"
            && request.result["effect"] == "rolled_back"
            && request.result["observed"] == "stopped"
        {
            sqlx::query("UPDATE servers SET desired='stopped',observed='stopped',last_observed_at=now(),empty_since=NULL WHERE id=$1").bind(server).execute(&mut *tx).await?;
        }
        // Refused before anything began: give back the allowance and host room `wake` reserved.
        if kind == "server.start"
            && row
                .get::<Option<chrono::DateTime<chrono::Utc>>, _>("host_authorized_at")
                .is_none()
        {
            sqlx::query("UPDATE servers SET desired='stopped' WHERE id=$1 AND observed<>'running'")
                .bind(server)
                .execute(&mut *tx)
                .await?;
        }
    }
    if service.role == "host"
        && matches!(
            request.state.as_str(),
            "succeeded" | "failed" | "delivery_unknown"
        )
    {
        sqlx::query("UPDATE servers s SET maintenance=s.inspection IS NOT NULL OR EXISTS(SELECT 1 FROM jobs j WHERE j.server_id=s.id AND j.id<>$1 AND j.kind='server.stop' AND j.state IN ('queued','leased','waiting')),maintenance_job_id=NULL WHERE maintenance_job_id=$1").bind(id).execute(&mut *tx).await?;
    }
    // A capture preview is persisted before requesting each pet owner's consent, before removal.
    if kind == "asset.capture" && request.state == "leased" {
        let asset = uuid(&payload, "asset_id")?;
        let cancellation: bool =
            sqlx::query_scalar("SELECT cancel_requested FROM assets WHERE id=$1 FOR UPDATE")
                .bind(asset)
                .fetch_one(&mut *tx)
                .await?;
        if cancellation && request.progress["phase"] == "removing" {
            return Err(Error::conflict(
                "text.packing_awaiting_pet_owner_consent_was_cancelled_releas_5f44339c33",
            ));
        }
        if let Some(manifest) = request.progress.get("manifest") {
            let digest = hash(&serde_json::to_string(manifest).map_err(Error::internal)?);
            let previous: Option<String> =
                sqlx::query_scalar("SELECT manifest_sha256 FROM assets WHERE id=$1")
                    .bind(asset)
                    .fetch_one(&mut *tx)
                    .await?;
            if previous.as_ref().is_some_and(|old| old != &digest) {
                return Err(Error::conflict(
                    "text.the_saved_building_information_cannot_be_replaced_while_53ca35ab99",
                ));
            }
            sqlx::query("UPDATE assets SET manifest=$2,manifest_sha256=$3 WHERE id=$1 AND state='capturing' AND job_id=$4").bind(asset).bind(manifest).bind(&digest).bind(id).execute(&mut *tx).await?;
            if previous.is_none() {
                for owner in manifest["required_consents"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    let owner = owner
                        .as_str()
                        .and_then(|s| Uuid::parse_str(s).ok())
                        .ok_or_else(|| Error::invalid("text.the_pet_owner_id_is_invalid"))?;
                    crate::commands::notify(
                        &mut tx,
                        owner,
                        "asset_consent",
                        json!({"asset_id":asset,"manifest_sha256":digest}),
                    )
                    .await?;
                }
            }
            if request.progress["phase"] == "removing" {
                let allowed:bool=sqlx::query_scalar("SELECT NOT EXISTS(SELECT 1 FROM jsonb_array_elements_text($2::jsonb->'required_consents') r(owner) WHERE NOT EXISTS(SELECT 1 FROM asset_consents c WHERE c.asset_id=$1 AND c.owner::text=r.owner AND c.manifest_sha256=$3))").bind(asset).bind(manifest).bind(&digest).fetch_one(&mut *tx).await?;
                if !allowed {
                    return Err(Error::conflict(
                        "text.some_pet_owners_have_not_consented_yet",
                    ));
                }
            }
        }
    }
    let error = request
        .error
        .map(|s| s.chars().take(2000).collect::<String>());
    sqlx::query("UPDATE jobs SET state=$2,progress=CASE WHEN $2='leased' AND $3='{}'::jsonb THEN progress ELSE $3 END,result=CASE WHEN $2 IN ('succeeded','failed','delivery_unknown') THEN $4 ELSE result END,error=$5,lease_until=CASE WHEN $2='leased' THEN now()+interval '90 seconds' ELSE NULL END,updated_at=now() WHERE id=$1")
        .bind(id).bind(&request.state).bind(request.progress).bind(request.result).bind(error).execute(&mut *tx).await?;
    // Passive reads are displayed in their panel, not as completed user actions.
    if matches!(
        request.state.as_str(),
        "succeeded" | "failed" | "delivery_unknown"
    ) && payload["automatic"] != true
        && !matches!(
            kind.as_str(),
            "server.logs" | "server.files" | "server.file.read"
        )
    {
        crate::commands::notify(
            &mut tx,
            actor,
            "job_finished",
            json!({"id":id,"kind":kind,"state":request.state,"server_id":server}),
        )
        .await?;
    }
    if kind == "player.teleport"
        && matches!(
            request.state.as_str(),
            "succeeded" | "failed" | "delivery_unknown"
        )
    {
        // Both people explicitly participated in the accepted request. Only
        // its immutable invitation binding authorizes the second result notice.
        let other: Option<Uuid> = sqlx::query_scalar("SELECT CASE WHEN sender=$2 THEN recipient ELSE sender END FROM invitations WHERE kind='teleport' AND state='accepted' AND id::text=$1 AND $2 IN (sender,recipient)")
            .bind(payload["invitation"].as_str()).bind(actor).fetch_optional(&mut *tx).await?;
        if let Some(other) = other {
            crate::commands::notify(
                &mut tx,
                other,
                "job_finished",
                json!({"id":id,"kind":kind,"state":request.state,"server_id":server}),
            )
            .await?;
        }
    }
    tx.commit().await?;
    Ok(Json(json!({"id":id,"state":request.state})))
}
pub(super) fn uuid(value: &Value, key: &str) -> Result<Uuid> {
    value
        .get(key)
        .and_then(Value::as_str)
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| {
            Error::invalid(
                crate::system_message::SystemMessage::new("text.the_result_field_key_is_invalid")
                    .with("key", key),
            )
        })
}
pub(super) fn receipt(result: &Value) -> Result<()> {
    if result.get("effect").and_then(Value::as_str) != Some("committed") {
        return Err(Error::invalid(
            "text.a_durably_saved_operation_result_is_required",
        ));
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct Observation {
    pub server_id: Option<Uuid>,
    pub observed: Option<String>,
    pub machine_observed: Option<String>,
    #[serde(default)]
    pub players: i32,
    #[serde(default)]
    pub metrics: Value,
    pub address: Option<String>,
    pub capabilities: Option<Value>,
}
pub async fn observe(
    State(app): State<App>,
    service: Service,
    Json(request): Json<Observation>,
) -> Result<Json<Value>> {
    if !matches!(
        service.role.as_str(),
        "host" | "proxy" | "official" | "lobby"
    ) || service.role != "host"
        && service.role != "proxy"
        && request.server_id != service.server_id
    {
        return Err(Error::forbidden());
    }
    if request.players < 0
        || request.observed.as_deref().is_some_and(|s| {
            !matches!(
                s,
                "running" | "stopped" | "starting" | "stopping" | "unknown" | "error"
            )
        })
        || request
            .machine_observed
            .as_deref()
            .is_some_and(|s| !matches!(s, "running" | "stopped" | "unknown"))
    {
        return Err(Error::invalid("text.the_observed_state_is_invalid"));
    }
    if request.machine_observed.is_some() && service.role != "host"
        || request.observed.is_none() && request.machine_observed.is_none()
    {
        return Err(Error::forbidden());
    }
    let mut tx = app.db.begin().await?;
    sqlx::query("INSERT INTO observations(credential,payload) VALUES($1,$2) ON CONFLICT(credential) DO UPDATE SET payload=$2,observed_at=now()").bind(service.id).bind(&request.metrics).execute(&mut *tx).await?;
    if let Some(server) = request.server_id {
        if let Some(observed) = request.observed {
            sqlx::query("UPDATE servers SET observed=$2,players=$3,last_observed_at=now(),empty_since=CASE WHEN $2<>'running' OR $3>0 THEN NULL ELSE coalesce(empty_since,now()) END,address=coalesce($4,address) WHERE id=$1").bind(server).bind(observed).bind(request.players).bind(request.address).execute(&mut *tx).await?;
        }
        if let Some(machine) = request.machine_observed {
            sqlx::query(
                "UPDATE servers SET machine_observed=$2,machine_observed_at=now() WHERE id=$1",
            )
            .bind(server)
            .bind(machine)
            .execute(&mut *tx)
            .await?;
        }
        if let Some(capabilities) = request.capabilities {
            if !matches!(service.role.as_str(), "host" | "official" | "lobby")
                || !capabilities.is_object()
            {
                return Err(Error::forbidden());
            }
            sqlx::query("UPDATE servers SET capabilities=capabilities || $2 WHERE id=$1")
                .bind(server)
                .bind(capabilities)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    Ok(Json(json!({"recorded":true})))
}

#[derive(Deserialize)]
pub struct WorldIdentity {
    id: Uuid,
    name: String,
    native_uuid: Uuid,
}

pub async fn world_ready(
    State(app): State<App>,
    service: Service,
    Json(worlds): Json<Vec<WorldIdentity>>,
) -> Result<Json<Value>> {
    if !matches!(service.role.as_str(), "official" | "lobby") || worlds.len() > 4096 {
        return Err(Error::forbidden());
    }
    let mut tx = app.db.begin().await?;
    if service.role == "official" {
        crate::economy::unpaused(&mut tx).await?;
    }
    for world in worlds {
        let changed=sqlx::query("UPDATE worlds SET native_uuid=$4 WHERE id=$1 AND server_id=$2 AND name=$3 AND enabled AND (native_uuid IS NULL OR native_uuid=$4)")
            .bind(world.id).bind(service.server_id).bind(world.name).bind(world.native_uuid).execute(&mut *tx).await?.rows_affected();
        if changed != 1 {
            return Err(Error::conflict(
                "text.the_registered_world_id_does_not_match_the_actual_files_60228ba35d",
            ));
        }
    }
    tx.commit().await?;
    Ok(Json(json!({"registered":true})))
}
pub async fn artifact(
    State(app): State<App>,
    service: Service,
    Path(id): Path<Uuid>,
) -> Result<Response> {
    service.require("host")?;
    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM artifacts WHERE id=$1)")
        .bind(id)
        .fetch_one(&app.db)
        .await?;
    if !exists {
        return Err(Error::missing());
    }
    let file = tokio::fs::File::open(app.config.storage.join("artifacts").join(id.to_string()))
        .await
        .map_err(Error::internal)?;
    Ok((
        [(header::CONTENT_TYPE, "application/octet-stream")],
        axum::body::Body::from_stream(tokio_util::io::ReaderStream::new(file)),
    )
        .into_response())
}
pub async fn maintenance(app: App) {
    let mut interval = tokio::time::interval(std::time::Duration::from_secs(10));
    loop {
        interval.tick().await;
        if let Err(e) = tick(&app).await {
            tracing::error!(error=%e,"maintenance failed");
        }
    }
}
/// Apart from the other work, so that a failure there cannot keep these longer than promised.
async fn forget_discord_users(app: &App) -> Result<()> {
    let mut tx = app.db.begin().await?;
    if !crate::deployment::permits(&mut tx).await? {
        return Ok(());
    }
    // Both name a Discord user; a retry needs its answer only briefly.
    sqlx::query("DELETE FROM society_requests WHERE created_at<now()-interval '30 days'")
        .execute(&mut *tx)
        .await?;
    // What a server logged can be about anybody. It is read once, right after the command.
    sqlx::query("UPDATE jobs SET result=result-'output' WHERE kind='server.console' AND result ? 'output' AND updated_at<now()-interval '1 day'")
        .execute(&mut *tx)
        .await?;
    // The bot writes both copies in the same transaction. Count 180 elapsed
    // days from submission, even if the job finished later or the member relinked.
    // The website also uses server.console, without the bot marker.
    sqlx::query(
        "DELETE FROM audit WHERE action='server.console' AND detail->>'by'='bot'
         AND created_at < now() - interval '4320 hours'",
    )
    .execute(&mut *tx)
    .await?;
    // Keep work in progress until settlement, including the host's lease.
    sqlx::query(
        "DELETE FROM jobs WHERE kind='server.console' AND payload->>'by'='bot'
         AND state IN ('succeeded','failed','cancelled','delivery_unknown')
         AND created_at < now() - interval '4320 hours'",
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM discord_link_codes WHERE expires_at<now()")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}
async fn tick(app: &App) -> Result<()> {
    forget_discord_users(app).await?;
    let mut tx = app.db.begin().await?;
    if !crate::deployment::permits(&mut tx).await? {
        return Ok(());
    }
    let lock: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(918740021)")
        .fetch_one(&mut *tx)
        .await?;
    if !lock {
        return Ok(());
    }
    let paused: bool = sqlx::query_scalar(
        "SELECT value='true' FROM settings WHERE key='official_mutations_paused' FOR SHARE",
    )
    .fetch_one(&mut *tx)
    .await?;
    let expired = if paused {
        Vec::new()
    } else {
        sqlx::query("SELECT id,owner FROM adventures WHERE state='active' AND expires_at<=now() FOR UPDATE SKIP LOCKED").fetch_all(&mut *tx).await?
    };
    for row in expired {
        let id: Uuid = row.get("id");
        let owner: Uuid = row.get("owner");
        let server = crate::world::official_server(&mut tx).await?;
        crate::hosting::wake(&mut tx, owner, server).await?;
        sqlx::query("UPDATE adventures SET state='closing' WHERE id=$1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        crate::commands::job(
            &mut tx,
            owner,
            Some(server),
            "official",
            "adventure.close",
            json!({"adventure_id":id}),
        )
        .await?;
    }
    let idle=sqlx::query("SELECT s.id,coalesce(s.owner,(SELECT id FROM accounts WHERE administrator ORDER BY created_at LIMIT 1)) AS actor FROM servers s WHERE s.kind IN ('official','custom') AND s.observed='running' AND s.desired='running' AND s.players=0 AND s.empty_since<now()-make_interval(secs=>s.idle_seconds) AND s.last_observed_at>now()-interval '45 seconds' AND NOT s.maintenance AND NOT EXISTS(SELECT 1 FROM jobs j WHERE j.server_id=s.id AND j.state IN ('queued','leased','waiting')) AND NOT EXISTS(SELECT 1 FROM adventures a WHERE s.kind='official' AND a.state IN ('preparing','activating','active','closing','refunding')) FOR UPDATE OF s SKIP LOCKED").fetch_all(&mut *tx).await?;
    for row in idle {
        let Some(actor) = row.get::<Option<Uuid>, _>("actor") else {
            continue;
        };
        let id: Uuid = row.get("id");
        sqlx::query("UPDATE servers SET desired='stopped',maintenance=true WHERE id=$1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        let queued = crate::commands::job(
            &mut tx,
            actor,
            Some(id),
            "host",
            "server.stop",
            json!({"idle":true}),
        )
        .await?;
        sqlx::query(
            "UPDATE servers SET maintenance_job_id=$2 WHERE id=$1 AND maintenance_job_id IS NULL",
        )
        .bind(id)
        .bind(uuid(&queued, "job_id")?)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("DELETE FROM oidc_flows WHERE expires_at<now()")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM sessions WHERE expires_at<now()")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    backup_maintenance(app, chrono::Utc::now()).await?;
    voice::revoke(app).await?;
    Ok(())
}
