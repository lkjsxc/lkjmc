//! Narrow ingress contract: a per-server credential can wake only its own public
//! client-mod server. Minecraft online-mode/whitelist remains the login authority.
use super::Service;
use crate::{
    App,
    error::{Error, Result},
};
use axum::{
    Json,
    extract::{Path, State},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub public_address: String,
    #[serde(default)]
    pub wake: bool,
}
pub async fn route(
    State(app): State<App>,
    service: Service,
    Path(id): Path<Uuid>,
    Json(request): Json<Request>,
) -> Result<Json<Value>> {
    service.require("direct")?;
    if service.server_id != Some(id) {
        return Err(Error::forbidden());
    }
    let endpoint = reqwest::Url::parse(&format!("minecraft://{}", request.public_address))
        .map_err(|_| Error::forbidden())?;
    if endpoint.host_str().is_none()
        || endpoint.port().is_none()
        || !endpoint.username().is_empty()
        || endpoint.password().is_some()
        || !endpoint.path().is_empty()
        || endpoint.query().is_some()
        || endpoint.fragment().is_some()
        || request.public_address.len() > 255
    {
        return Err(Error::forbidden());
    }
    let mut tx = app.db.begin().await?;
    if request.wake {
        crate::deployment::enter(&mut tx).await?;
    }
    let server = sqlx::query("SELECT * FROM servers WHERE id=$1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(Error::missing)?;
    let runtime: Option<Value> = server.get("runtime");
    if server
        .get::<Option<chrono::DateTime<chrono::Utc>>, _>("deleted_at")
        .is_some()
        || server.get::<String, _>("kind") != "custom"
        || runtime
            .as_ref()
            .is_none_or(|r| r["required_client_mods"] != true)
    {
        return Err(Error::forbidden());
    }
    sqlx::query(
        "UPDATE servers SET capabilities=jsonb_set(capabilities,'{direct_address}',$2) WHERE id=$1",
    )
    .bind(id)
    .bind(json!(request.public_address))
    .execute(&mut *tx)
    .await?;
    let observed = server.get::<String, _>("observed");
    let fresh = server
        .get::<Option<chrono::DateTime<chrono::Utc>>, _>("last_observed_at")
        .is_some_and(|t| t > chrono::Utc::now() - chrono::Duration::seconds(45));
    let failure = server.get::<Option<String>, _>("error").is_some();
    let transition: Option<Value>=sqlx::query_scalar("SELECT jsonb_build_object('kind',kind,'state',state,'elapsed_seconds',extract(epoch FROM now()-created_at)::bigint) FROM jobs WHERE server_id=$1 AND kind IN ('server.create','server.start','server.stop','server.restore') AND state IN ('queued','leased','waiting') ORDER BY created_at LIMIT 1").bind(id).fetch_optional(&mut *tx).await?;
    let allowed = server.get::<String, _>("visibility") == "public"
        && server.get::<Option<Value>, _>("inspection").is_none();
    let maintenance = server.get::<bool, _>("maintenance");
    let ready = allowed && !maintenance && !failure && observed == "running" && fresh;
    let state = if !allowed {
        "unavailable"
    } else if failure || observed == "error" {
        "error"
    } else if ready {
        "running"
    } else if transition
        .as_ref()
        .is_some_and(|j| j["kind"] == "server.stop")
    {
        "stopping"
    } else if transition
        .as_ref()
        .is_some_and(|j| j["state"] == "queued" || j["state"] == "waiting")
    {
        "waiting"
    } else if transition.is_some() || observed == "starting" {
        "starting"
    } else if maintenance {
        "unavailable"
    } else {
        "sleeping"
    };
    let mut state = state;
    if request.wake && state == "sleeping" {
        let owner: Uuid = server.get("owner");
        crate::hosting::wake_for_join(&mut tx, owner, id).await?;
        state = "starting";
    }
    let timeout = runtime
        .as_ref()
        .and_then(|r| r["startup"].as_str())
        .map(|s| if s == "modded" { 600 } else { 180 })
        .unwrap_or(600);
    // Backend address is disclosed only to a scoped trusted ingress credential.
    let response = json!({"state":state,"ready":ready,"backend":if ready {server.get::<Option<String>,_>("address")}else{None},"retry_after_seconds":if state=="starting"{Some(10)}else{None},"startup_timeout_seconds":timeout,"startup":transition});
    tx.commit().await?;
    Ok(Json(response))
}
