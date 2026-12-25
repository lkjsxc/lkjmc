//! The Society's Discord bot, acting for a member who linked Discord to lkjmc in the game.
//!
//! The bot says which Discord user asked; Core decides which account that is and runs a few
//! server commands with that account's ordinary rights. Being an lkjmc administrator adds
//! nothing here: a leaked bot credential must not reach servers its members do not run.
use crate::{
    App,
    auth::{Actor, audit, hash, random_token},
    commands::{Command, Request},
    error::{Error, Result},
    services::Service,
};
use axum::{Json, extract::State, http::StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

const NO_ALLOWANCE: &str =
    "text.this_exceeds_your_server_creation_allowance_ask_an_admi_34c36ec796";

fn refuse(status: StatusCode, code: &'static str, message: &str) -> Error {
    Error {
        status,
        code,
        message: message.into(),
    }
}

fn discord_id(value: &str) -> Result<&str> {
    if (17..=20).contains(&value.len())
        && !value.starts_with('0')
        && value.bytes().all(|b| b.is_ascii_digit())
    {
        return Ok(value);
    }
    Err(refuse(
        StatusCode::BAD_REQUEST,
        "invalid_discord_id",
        "text.the_discord_account_is_invalid",
    ))
}

/// The linked account, only while it may use lkjmc at all.
async fn linked(app: &App, discord: &str) -> Result<Option<Uuid>> {
    Ok(sqlx::query_scalar("SELECT a.id FROM discord_links l JOIN accounts a ON a.id=l.account_id WHERE l.discord_id=$1 AND a.merged_into IS NULL AND (a.banned_until IS NULL OR a.banned_until<now())")
        .bind(discord_id(discord)?).fetch_optional(&app.db).await?)
}
async fn required(app: &App, discord: &str) -> Result<Uuid> {
    linked(app, discord).await?.ok_or_else(|| {
        refuse(
            StatusCode::CONFLICT,
            "not_linked",
            "text.link_your_discord_account_in_the_game_first",
        )
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkStart {
    discord_id: String,
    discord_name: String,
}
/// A new code replaces the previous one for the same Discord user.
pub async fn link_start(
    State(app): State<App>,
    service: Service,
    Json(request): Json<LinkStart>,
) -> Result<Json<Value>> {
    service.require("society")?;
    let id = discord_id(&request.discord_id)?;
    let name = crate::commands::label(&request.discord_name.replace(['\n', '\t'], " "), 64)?;
    let code = random_token()[..12].to_uppercase();
    let mut tx = app.db.begin().await?;
    crate::deployment::enter(&mut tx).await?;
    sqlx::query("DELETE FROM discord_link_codes WHERE expires_at<=now()")
        .execute(&mut *tx)
        .await?;
    let expires: chrono::DateTime<chrono::Utc> = sqlx::query_scalar("INSERT INTO discord_link_codes(discord_id,discord_name,code_hash,expires_at) VALUES($1,$2,$3,now()+interval '10 minutes') ON CONFLICT(discord_id) DO UPDATE SET discord_name=excluded.discord_name,code_hash=excluded.code_hash,expires_at=excluded.expires_at RETURNING expires_at")
        .bind(id).bind(name).bind(hash(&code)).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(json!({"code":code,"expires_at":expires})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Member {
    discord_id: String,
}
/// Also discards an unused code. Unlinking twice is the same as once.
pub async fn link_end(
    State(app): State<App>,
    service: Service,
    Json(request): Json<Member>,
) -> Result<Json<Value>> {
    service.require("society")?;
    let id = discord_id(&request.discord_id)?;
    let mut tx = app.db.begin().await?;
    crate::deployment::enter(&mut tx).await?;
    sqlx::query("DELETE FROM discord_link_codes WHERE discord_id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let account: Option<Uuid> =
        sqlx::query_scalar("DELETE FROM discord_links WHERE discord_id=$1 RETURNING account_id")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    if let Some(account) = account {
        audit(&mut tx, account, "discord.unlink", id, json!({"by":"bot"})).await?;
    }
    tx.commit().await?;
    Ok(Json(json!({"linked":false})))
}

/// Offered here: ready-made servers that a player can join with an unmodified game.
fn offered(app: &App) -> Vec<Value> {
    app.presets
        .iter()
        .filter(|p| !p.required_client_mods)
        .map(|p| {
            json!({"runtime_ref":p.reference(),"software":p.software,"version":p.version,
            "memory_mib":p.memory_profile.memory_mib(),"cpu_millis":p.memory_profile.cpu_millis(),
            "storage_mib":crate::hosting_limits::MIN_SERVER_STORAGE_MIB})
        })
        .collect()
}

/// Servers this member runs. An administrator's wider reach is left out on purpose.
const RUNS_SQL: &str = "(s.kind='custom' AND s.deleted_at IS NULL AND s.delete_job_id IS NULL AND (s.owner=$1 OR EXISTS(SELECT 1 FROM server_members m WHERE m.server_id=s.id AND m.account_id=$1 AND (m.role='administrator' OR NOT $2 AND m.role='operator')) OR EXISTS(SELECT 1 FROM community_members m WHERE m.community_id=s.community_id AND m.account_id=$1 AND m.administrator)))";

pub async fn view(
    State(app): State<App>,
    service: Service,
    Json(request): Json<Member>,
) -> Result<Json<Value>> {
    service.require("society")?;
    let Some(account) = linked(&app, &request.discord_id).await? else {
        return Ok(Json(json!({"linked":false})));
    };
    let actor = Actor {
        id: account,
        admin: false,
        csrf: String::new(),
        session_hash: String::new(),
    };
    let mut db = app.db.acquire().await?;
    let mut runs = Vec::new();
    for administer in [false, true] {
        let ids: Vec<Uuid> =
            sqlx::query_scalar(&format!("SELECT s.id FROM servers s WHERE {RUNS_SQL}"))
                .bind(account)
                .bind(administer)
                .fetch_all(&mut *db)
                .await?;
        runs.push(ids.iter().map(Uuid::to_string).collect::<Vec<_>>());
    }
    let row = sqlx::query("SELECT h.server_count,h.memory_mib,h.cpu_millis,h.storage_mib,(SELECT count(*) FROM servers WHERE deleted_at IS NULL AND owner=$1) AS used,(SELECT coalesce(sum(storage_mib),0)::bigint FROM servers WHERE deleted_at IS NULL AND owner=$1) AS used_storage,p.name FROM effective_hosting_allowances h JOIN principals p ON p.id=h.account_id WHERE h.account_id=$1")
        .bind(account).fetch_one(&mut *db).await?;
    drop(db);
    let count = i64::from(row.get::<i32, _>("server_count"));
    let used: i64 = row.get("used");
    let free: i64 = row.get::<i64, _>("storage_mib") - row.get::<i64, _>("used_storage");
    // Only what would really be accepted, so that nobody picks a version and is then refused.
    let versions: Vec<Value> = offered(&app)
        .into_iter()
        .filter(|v| {
            used < count
                && v["memory_mib"].as_i64() <= Some(row.get::<i32, _>("memory_mib").into())
                && v["cpu_millis"].as_i64() <= Some(row.get::<i32, _>("cpu_millis").into())
                && v["storage_mib"].as_i64() <= Some(free)
        })
        .collect();
    let refusal = if !versions.is_empty() {
        Value::Null
    } else if offered(&app).is_empty() {
        json!("no_versions")
    } else {
        json!("no_allowance")
    };
    let servers: Vec<Value> = crate::player_views::servers(&app, &actor, false)
        .await?
        .into_iter()
        .filter(|s| s["kind"] != "lobby" && s["listed"] == true)
        .map(|s| {
            let id = s["id"].as_str().unwrap_or_default().to_string();
            json!({"id":id,"name":s["name"],"version":s["version"],"state":s["observed"],"players":s["players"],
            "can_start_stop":runs[0].contains(&id),"can_invite":runs[1].contains(&id)})
        })
        .collect();
    Ok(Json(
        json!({"linked":true,"name":row.get::<String,_>("name"),"servers":servers,
        "create":{"allowed":refusal.is_null(),"refusal":refusal,"used":used,"limit":count,"versions":versions}}),
    ))
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum BotCommand {
    /// Invite-only, with the size the offered version is made for.
    ServerCreate {
        name: String,
        runtime_ref: String,
    },
    ServerStart {
        id: Uuid,
    },
    ServerStop {
        id: Uuid,
    },
    /// The invited player still accepts it in lkjmc.
    Invite {
        server: Uuid,
        target: Target,
    },
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Target {
    JavaName(String),
    DiscordId(String),
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BotRequest {
    discord_id: String,
    request_id: Uuid,
    command: BotCommand,
}

async fn runs(app: &App, account: Uuid, server: Uuid, administer: bool) -> Result<()> {
    let allowed: bool = sqlx::query_scalar(&format!(
        "SELECT EXISTS(SELECT 1 FROM servers s WHERE s.id=$3 AND {RUNS_SQL})"
    ))
    .bind(account)
    .bind(administer)
    .bind(server)
    .fetch_one(&app.db)
    .await?;
    if !allowed {
        return Err(refuse(
            StatusCode::FORBIDDEN,
            "not_your_server",
            "error.forbidden",
        ));
    }
    Ok(())
}

async fn invited(app: &App, target: &Target) -> Result<Uuid> {
    let unknown = || {
        refuse(
            StatusCode::NOT_FOUND,
            "player_not_found",
            "text.no_player_with_that_name_has_joined_yet",
        )
    };
    let name = match target {
        Target::DiscordId(id) => return linked(app, id).await?.ok_or_else(unknown),
        Target::JavaName(name) => name,
    };
    // A freed Java name can remain on an older account, so never guess between two.
    let found: Vec<Uuid> = sqlx::query_scalar("SELECT a.id FROM identities i JOIN accounts a ON a.id=i.account_id WHERE i.issuer='java' AND lower(i.display_name)=lower($1) AND a.merged_into IS NULL AND (a.banned_until IS NULL OR a.banned_until<now()) LIMIT 2")
        .bind(name).fetch_all(&app.db).await?;
    match found[..] {
        [id] => Ok(id),
        [] => Err(unknown()),
        _ => Err(refuse(
            StatusCode::CONFLICT,
            "player_ambiguous",
            "text.more_than_one_player_has_used_that_name",
        )),
    }
}

pub async fn command(
    State(app): State<App>,
    service: Service,
    Json(request): Json<BotRequest>,
) -> Result<Json<Value>> {
    service.require("society")?;
    let account = required(&app, &request.discord_id).await?;
    let command = match request.command {
        BotCommand::ServerCreate { name, runtime_ref } => {
            let preset = app
                .presets
                .iter()
                .find(|p| !p.required_client_mods && p.reference() == runtime_ref)
                .ok_or_else(|| {
                    refuse(
                        StatusCode::CONFLICT,
                        "version_unavailable",
                        "text.this_server_software_and_version_are_not_available_on_the_host",
                    )
                })?;
            Command::ServerCreate {
                name,
                software: preset.software.clone(),
                version: preset.version.clone(),
                loader_version: preset.loader_version.clone(),
                memory_mib: preset.memory_profile.memory_mib() as i32,
                cpu_millis: preset.memory_profile.cpu_millis() as i32,
                storage_mib: crate::hosting_limits::MIN_SERVER_STORAGE_MIB,
                visibility: "invite".into(),
                community: None,
                settings: None,
            }
        }
        BotCommand::ServerStart { id } => {
            runs(&app, account, id, false).await?;
            Command::ServerStart { id }
        }
        BotCommand::ServerStop { id } => {
            runs(&app, account, id, false).await?;
            Command::ServerStop { id }
        }
        BotCommand::Invite { server, target } => {
            runs(&app, account, server, true).await?;
            Command::Invite {
                kind: "server".into(),
                resource: server,
                target: invited(&app, &target).await?,
            }
        }
    };
    let actor = Actor {
        id: account,
        admin: false,
        csrf: String::new(),
        session_hash: String::new(),
    };
    let request = Request {
        request_id: request.request_id,
        command,
    };
    crate::commands::execute(&app, &actor, request)
        .await
        .map(Json)
        .map_err(|mut error| {
            if error.message.id == NO_ALLOWANCE {
                error.code = "no_allowance";
            }
            error
        })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobRequest {
    discord_id: String,
    id: Uuid,
}
/// Progress of something this member asked for. Files, logs and console output stay in lkjmc.
pub async fn job(
    State(app): State<App>,
    service: Service,
    Json(request): Json<JobRequest>,
) -> Result<Json<Value>> {
    service.require("society")?;
    let account = required(&app, &request.discord_id).await?;
    let mut value: Value = sqlx::query_scalar("SELECT jsonb_build_object('id',id,'kind',kind,'server_id',server_id,'state',state,'error',error,'updated_at',updated_at) FROM jobs WHERE id=$1 AND actor=$2 AND kind IN ('server.create','server.start','server.stop')")
        .bind(request.id).bind(account).fetch_optional(&app.db).await?.ok_or_else(Error::missing)?;
    crate::system_message::project_system_content(&mut value);
    Ok(Json(value))
}

/// The member's half of linking, sent from the game as ordinary commands.
pub async fn link_command(
    db: &mut PgConnection,
    actor: &Actor,
    command: &Command,
) -> Result<Value> {
    let invalid = || Error::invalid("text.the_link_code_is_invalid_or_has_expired");
    let clean = |code: &str| hash(&code.trim().to_uppercase());
    match command {
        // Shows whose Discord this is and changes nothing.
        Command::DiscordLinkShow { code } => {
            let name: String = sqlx::query_scalar(
                "SELECT discord_name FROM discord_link_codes WHERE code_hash=$1 AND expires_at>now()",
            )
            .bind(clean(code))
            .fetch_optional(db)
            .await?
            .ok_or_else(invalid)?;
            Ok(json!({"discord_name":name}))
        }
        Command::DiscordLinkConfirm { code } => {
            let row = sqlx::query("DELETE FROM discord_link_codes WHERE code_hash=$1 AND expires_at>now() RETURNING discord_id,discord_name")
                .bind(clean(code)).fetch_optional(&mut *db).await?.ok_or_else(invalid)?;
            let (id, name): (String, String) = (row.get("discord_id"), row.get("discord_name"));
            // One Discord user and one account at a time; the newest confirmed link wins.
            sqlx::query("DELETE FROM discord_links WHERE account_id=$1 OR discord_id=$2")
                .bind(actor.id)
                .bind(&id)
                .execute(&mut *db)
                .await?;
            sqlx::query(
                "INSERT INTO discord_links(discord_id,account_id,discord_name) VALUES($1,$2,$3)",
            )
            .bind(&id)
            .bind(actor.id)
            .bind(&name)
            .execute(&mut *db)
            .await?;
            audit(db, actor.id, "discord.link", &id, json!({})).await?;
            Ok(json!({"discord_name":name,"linked":true}))
        }
        Command::DiscordLinkEnd => {
            let id: Option<String> = sqlx::query_scalar(
                "DELETE FROM discord_links WHERE account_id=$1 RETURNING discord_id",
            )
            .bind(actor.id)
            .fetch_optional(&mut *db)
            .await?;
            if let Some(id) = id {
                audit(db, actor.id, "discord.unlink", id, json!({"by":"member"})).await?;
            }
            Ok(json!({"linked":false}))
        }
        _ => Err(Error::missing()),
    }
}
