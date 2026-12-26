//! The Society's Discord bot, acting for a member who linked Discord to lkjmc in the game.
//!
//! The bot says which Discord user asked; Core decides which account that is and runs a few
//! server commands with that account's ordinary rights. Being an lkjmc administrator adds
//! nothing here: a leaked bot credential must not reach servers its members do not run.
use crate::{
    App,
    auth::{Actor, audit, hash, typed_code},
    commands::Command,
    error::{Error, Result},
    services::Service,
    system_message::SystemMessage,
};
use axum::{
    Json,
    extract::{FromRequest, Request as HttpRequest, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

const NO_ALLOWANCE: &str =
    "text.this_exceeds_your_server_creation_allowance_ask_an_admi_34c36ec796";

const TOO_MANY_RUNNING: &str =
    "text.this_exceeds_your_tier_s_concurrent_server_memory_or_cp_5b73617ecf";

/// A JSON body whose mistakes are answered like every other refusal, with a code.
pub struct Body<T>(T);
impl<T: DeserializeOwned> FromRequest<App> for Body<T> {
    type Rejection = Error;
    async fn from_request(request: HttpRequest, app: &App) -> Result<Self> {
        match Json::<T>::from_request(request, app).await {
            Ok(Json(value)) => Ok(Self(value)),
            Err(_) => Err(Error::invalid("text.the_request_is_malformed")),
        }
    }
}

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
async fn linked(db: &mut PgConnection, discord: &str) -> Result<Option<Uuid>> {
    Ok(sqlx::query_scalar("SELECT a.id FROM discord_links l JOIN accounts a ON a.id=l.account_id WHERE l.discord_id=$1 AND a.merged_into IS NULL AND (a.banned_until IS NULL OR a.banned_until<now())")
        .bind(discord_id(discord)?).fetch_optional(db).await?)
}
fn not_linked() -> Error {
    refuse(
        StatusCode::CONFLICT,
        "not_linked",
        "text.link_your_discord_account_in_the_game_first",
    )
}
async fn required(db: &mut PgConnection, discord: &str) -> Result<Uuid> {
    linked(db, discord).await?.ok_or_else(not_linked)
}
fn member(account: Uuid) -> Actor {
    Actor {
        id: account,
        admin: false,
        csrf: String::new(),
        session_hash: String::new(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkStart {
    discord_id: String,
    /// The unique username. A display name could be copied from someone else.
    discord_username: String,
}
/// A new code replaces the previous one for the same Discord user.
pub async fn link_start(
    State(app): State<App>,
    service: Service,
    Body(request): Body<LinkStart>,
) -> Result<Json<Value>> {
    service.require("society")?;
    let id = discord_id(&request.discord_id)?;
    let name = request.discord_username;
    if !(2..=32).contains(&name.len())
        || !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
    {
        return Err(refuse(
            StatusCode::BAD_REQUEST,
            "invalid_discord_username",
            "text.the_discord_account_is_invalid",
        ));
    }
    let code = typed_code();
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
    Body(request): Body<Member>,
) -> Result<Json<Value>> {
    service.require("society")?;
    let id = discord_id(&request.discord_id)?;
    let mut tx = app.db.begin().await?;
    crate::deployment::enter(&mut tx).await?;
    sqlx::query("DELETE FROM discord_link_codes WHERE discord_id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    // Lock the account before its link, in the same order as the member's own commands.
    let account: Option<Uuid> = sqlx::query_scalar("SELECT a.id FROM accounts a WHERE a.id=(SELECT account_id FROM discord_links WHERE discord_id=$1) FOR UPDATE")
        .bind(id).fetch_optional(&mut *tx).await?;
    if let Some(account) = account {
        let ended = sqlx::query("DELETE FROM discord_links WHERE discord_id=$1 AND account_id=$2")
            .bind(id)
            .bind(account)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if ended == 1 {
            // The audit log never expires, so it does not name the Discord user.
            audit(
                &mut tx,
                account,
                "discord.unlink",
                account,
                json!({"by":"bot"}),
            )
            .await?;
        }
    }
    tx.commit().await?;
    Ok(Json(json!({"linked":false})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Links {}
/// The Discord users linked now, so that the bot can end the links of those who left the Society.
pub async fn links(
    State(app): State<App>,
    service: Service,
    Body(Links {}): Body<Links>,
) -> Result<Json<Value>> {
    service.require("society")?;
    let ids: Vec<String> =
        sqlx::query_scalar("SELECT discord_id FROM discord_links ORDER BY linked_at,discord_id")
            .fetch_all(&app.db)
            .await?;
    Ok(Json(json!({"discord_ids":ids})))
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

/// Where this member may run commands: the servers above, and the official world or the lobby
/// only for those listed there as operators. Being an lkjmc administrator still adds nothing.
const COMMANDS_SQL: &str = "(s.deleted_at IS NULL AND s.delete_job_id IS NULL AND (s.owner=$1 OR EXISTS(SELECT 1 FROM server_members m WHERE m.server_id=s.id AND m.account_id=$1 AND (m.role='administrator' OR NOT $2 AND m.role='operator')) OR EXISTS(SELECT 1 FROM community_members m WHERE m.community_id=s.community_id AND m.account_id=$1 AND m.administrator)))";

pub async fn view(
    State(app): State<App>,
    service: Service,
    Body(request): Body<Member>,
) -> Result<Json<Value>> {
    service.require("society")?;
    let mut db = app.db.acquire().await?;
    let Some(account) = linked(&mut db, &request.discord_id).await? else {
        return Ok(Json(
            json!({"linked":false,"address":app.config.public_game_address()}),
        ));
    };
    let actor = member(account);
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
    let room = crate::hosting::room(&mut db).await?;
    let player = player_name(&mut db, account).await?;
    let commands: Vec<Uuid> =
        sqlx::query_scalar(&format!("SELECT s.id FROM servers s WHERE {COMMANDS_SQL}"))
            .bind(account)
            .bind(false)
            .fetch_all(&mut *db)
            .await?;
    let commands: Vec<String> = commands.iter().map(Uuid::to_string).collect();
    drop(db);
    let count = i64::from(row.get::<i32, _>("server_count"));
    let used: i64 = row.get("used");
    let free: i64 = row.get::<i64, _>("storage_mib") - row.get::<i64, _>("used_storage");
    // Only what would really be accepted, so that nobody picks a version and is then refused.
    let mut versions: Vec<Value> = offered(&app)
        .into_iter()
        .filter(|v| {
            used < count
                && v["memory_mib"].as_i64() <= Some(row.get::<i32, _>("memory_mib").into())
                && v["cpu_millis"].as_i64() <= Some(row.get::<i32, _>("cpu_millis").into())
                && v["storage_mib"].as_i64() <= Some(free)
        })
        .collect();
    let mut full = None;
    if let Some(room) = room {
        let need = |v: &Value, key: &str| v[key].as_i64().unwrap_or(i64::MAX);
        versions.retain(|v| {
            let refusal = room.refusal(
                need(v, "memory_mib"),
                need(v, "cpu_millis"),
                need(v, "storage_mib"),
            );
            full = full.or(refusal);
            refusal.is_none()
        });
    }
    let refusal = if !versions.is_empty() {
        Value::Null
    } else if let Some(code) = full {
        json!(code)
    } else if offered(&app).is_empty() {
        json!("no_versions")
    } else {
        json!("no_allowance")
    };
    let mut listed = crate::player_views::servers(&app, &actor, false).await?;
    listed.retain(|s| {
        s["kind"] != "lobby" && s["listed"] == true
            || commands.iter().any(|id| s["id"] == json!(id))
    });
    let name = |s: &Value| s["name"].as_str().unwrap_or_default().to_lowercase();
    let names: Vec<String> = listed.iter().map(name).collect();
    let servers: Vec<Value> = listed
        .into_iter()
        .map(|s| {
            let id = s["id"].as_str().unwrap_or_default().to_string();
            // What to type in the lobby. Two servers with one name need their IDs.
            let join = (s["kind"] != "lobby" && s["listing"]["connection_mode"] == "proxy").then(|| {
                let twice = names.iter().filter(|n| **n == name(&s)).count() > 1;
                format!("/join {}", if twice { &id } else { s["name"].as_str().unwrap_or(&id) })
            });
            json!({"id":id,"name":s["name"],"version":s["version"],"state":s["observed"],"players":s["players"],"join":join,
            "can_start_stop":runs[0].contains(&id),"can_invite":runs[1].contains(&id),"can_console":commands.contains(&id)})
        })
        .collect();
    Ok(Json(
        json!({"linked":true,"name":row.get::<String,_>("name"),"player":player,"address":app.config.public_game_address(),"servers":servers,
        "create":{"allowed":refusal.is_null(),"refusal":refusal,"used":used,"limit":count,"versions":versions}}),
    ))
}

#[derive(Serialize, Deserialize)]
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
    /// Any Minecraft command, as the server's console.
    Console {
        server: Uuid,
        line: String,
    },
}
#[derive(Serialize, Deserialize)]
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

async fn runs(db: &mut PgConnection, account: Uuid, server: Uuid, administer: bool) -> Result<()> {
    allowed(db, account, server, administer, RUNS_SQL).await
}
async fn allowed(
    db: &mut PgConnection,
    account: Uuid,
    server: Uuid,
    administer: bool,
    rule: &str,
) -> Result<()> {
    let allowed: bool = sqlx::query_scalar(&format!(
        "SELECT EXISTS(SELECT 1 FROM servers s WHERE s.id=$3 AND {rule})"
    ))
    .bind(account)
    .bind(administer)
    .bind(server)
    .fetch_one(db)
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
/// Locks the server before any right is checked: until commit nobody can open a file
/// inspection or take the member's role away. An unknown server is refused by `runs`.
async fn inspected(db: &mut PgConnection, server: Uuid) -> Result<bool> {
    Ok(
        sqlx::query_scalar("SELECT inspection IS NOT NULL FROM servers WHERE id=$1 FOR UPDATE")
            .bind(server)
            .fetch_optional(db)
            .await?
            .unwrap_or(false),
    )
}

/// The name a command must use for this member, or nothing before they have joined.
async fn player_name(db: &mut PgConnection, account: Uuid) -> Result<Option<String>> {
    let found: Option<(String, String)> = sqlx::query_as("SELECT i.issuer,i.display_name FROM profiles p JOIN identities i ON i.account_id=p.account_id WHERE p.account_id=$1 AND p.status='active' AND i.subject=CASE i.issuer WHEN 'java' THEN p.native_uuid::text WHEN 'bedrock' THEN ('x'||right(replace(p.native_uuid::text,'-',''),16))::bit(64)::bigint::text END")
        .bind(account).fetch_optional(db).await?;
    Ok(found.map(|(issuer, name)| {
        if issuer == "java" {
            return name;
        }
        // Floodgate's own rule, with the prefix and replaced spaces our servers configure.
        let name: String = name.chars().take(15).collect();
        format!(".{}", name.replace(' ', "_"))
    }))
}
/// Whether this member may type into that server's console from Discord.
pub(crate) async fn may_command(db: &mut PgConnection, account: Uuid, server: Uuid) -> Result<()> {
    allowed(db, account, server, false, COMMANDS_SQL).await
}
/// One line for the server's own console: Minecraft commands, never a shell.
async fn server_command(
    db: &mut PgConnection,
    account: Uuid,
    server: Uuid,
    line: &str,
) -> Result<Value> {
    let inspected = inspected(db, server).await?;
    may_command(db, account, server).await?;
    // People write the slash of the chat. The console takes the command without it.
    let line = line.trim();
    let line = line.strip_prefix('/').unwrap_or(line);
    // lkjmc has its own actions for these; the console would leave it believing something else.
    let mut before = "run";
    let ends = line.split_whitespace().any(|word| {
        let command = std::mem::replace(&mut before, word) == "run";
        let name = word.trim_start_matches('/');
        let name = name.rsplit(':').next().unwrap_or(name);
        command
            && ["stop", "restart"]
                .iter()
                .any(|w| name.eq_ignore_ascii_case(w))
    });
    if ends {
        return Err(refuse(
            StatusCode::CONFLICT,
            "use_stop",
            "text.use_the_stop_and_start_actions_instead",
        ));
    }
    if line.is_empty() || line.len() > 1024 || line.chars().any(char::is_control) {
        return Err(refuse(
            StatusCode::BAD_REQUEST,
            "invalid_command",
            "text.send_console_commands_one_line_at_a_time",
        ));
    }
    let running: bool = sqlx::query_scalar(
        "SELECT desired='running' AND observed='running' FROM servers WHERE id=$1",
    )
    .bind(server)
    .fetch_one(&mut *db)
    .await?;
    // The host works on one job at a time, for everybody.
    let waiting: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM jobs WHERE actor=$1 AND kind='server.console' AND payload->>'by'='bot' AND state IN ('queued','leased','waiting'))")
        .bind(account).fetch_one(&mut *db).await?;
    if waiting {
        return Err(refuse(
            StatusCode::CONFLICT,
            "command_pending",
            "text.your_last_command_is_still_running",
        ));
    }
    if inspected || !running {
        return Err(refuse(
            StatusCode::CONFLICT,
            "server_not_running",
            "text.start_the_server_before_sending_a_console_command",
        ));
    }
    audit(
        db,
        account,
        "server.console",
        server,
        json!({"command":line,"by":"bot"}),
    )
    .await?;
    crate::commands::job(
        db,
        account,
        Some(server),
        "host",
        "server.console",
        json!({"line":line,"by":"bot","output":true}),
    )
    .await
}

async fn invited(db: &mut PgConnection, target: &Target) -> Result<Uuid> {
    let unknown = || {
        refuse(
            StatusCode::NOT_FOUND,
            "player_not_found",
            "text.no_player_with_that_name_has_joined_yet",
        )
    };
    let name = match target {
        Target::DiscordId(id) => return linked(db, id).await?.ok_or_else(unknown),
        Target::JavaName(name) => name,
    };
    // A freed Java name can remain on an older account, so never guess between two.
    let found: Vec<Uuid> = sqlx::query_scalar("SELECT a.id FROM identities i JOIN accounts a ON a.id=i.account_id WHERE i.issuer='java' AND lower(i.display_name)=lower($1) AND a.merged_into IS NULL AND (a.banned_until IS NULL OR a.banned_until<now()) LIMIT 2")
        .bind(name).fetch_all(db).await?;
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

/// One transaction from the link to the action. Going through the ordinary command entry
/// would restore an administrator's rights and tie a retry to whichever account is linked now.
pub async fn command(
    State(app): State<App>,
    service: Service,
    Body(request): Body<BotRequest>,
) -> Result<Json<Value>> {
    service.require("society")?;
    let discord = discord_id(&request.discord_id)?;
    let digest = hash(&serde_json::to_string(&request.command).map_err(Error::internal)?);
    let mut tx = app.db.begin().await?;
    crate::deployment::enter(&mut tx).await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("society:{discord}"))
        .execute(&mut *tx)
        .await?;
    // A retry gets the first answer, whatever has changed since.
    if let Some(row) = sqlx::query(
        "SELECT request_hash,response FROM society_requests WHERE discord_id=$1 AND request_id=$2",
    )
    .bind(discord)
    .bind(request.request_id)
    .fetch_optional(&mut *tx)
    .await?
    {
        if row.get::<String, _>("request_hash") != digest {
            return Err(Error::conflict(
                "text.a_request_id_cannot_be_reused_with_different_content",
            ));
        }
        return Ok(Json(row.get("response")));
    }
    let recent: i64 = sqlx::query_scalar("SELECT count(*) FROM society_requests WHERE discord_id=$1 AND created_at>now()-interval '1 minute'")
        .bind(discord).fetch_one(&mut *tx).await?;
    if recent >= 20 {
        return Err(refuse(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "text.too_many_actions_please_wait_a_moment_and_try_again",
        ));
    }
    let account = required(&mut tx, discord).await?;
    sqlx::query("SELECT id FROM accounts WHERE id=$1 FOR UPDATE")
        .bind(account)
        .execute(&mut *tx)
        .await?;
    // Unlinking and bans take the same account lock, so this answer now holds until commit.
    if linked(&mut tx, discord).await? != Some(account) {
        return Err(not_linked());
    }
    crate::world::profile(&mut tx, account).await?;
    let result = act(&app, &mut tx, account, request.command).await?;
    let response = json!({"request_id":request.request_id,"result":result});
    sqlx::query("INSERT INTO society_requests(discord_id,request_id,account_id,request_hash,response) VALUES($1,$2,$3,$4,$5)")
        .bind(discord).bind(request.request_id).bind(account).bind(digest).bind(&response).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(response))
}
async fn act(
    app: &App,
    db: &mut PgConnection,
    account: Uuid,
    command: BotCommand,
) -> Result<Value> {
    let command = match command {
        BotCommand::Console { server, line } => {
            return server_command(db, account, server, &line).await;
        }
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
            // Starting ends an open file inspection, which only its administrators may do.
            let administer = inspected(db, id).await?;
            runs(db, account, id, administer).await?;
            Command::ServerStart { id }
        }
        BotCommand::ServerStop { id } => {
            let open = inspected(db, id).await?;
            runs(db, account, id, false).await?;
            if open {
                return Err(Error::conflict(
                    "text.close_file_inspection_before_stopping_the_guest",
                ));
            }
            Command::ServerStop { id }
        }
        BotCommand::Invite { server, target } => {
            runs(db, account, server, true).await?;
            Command::Invite {
                kind: "server".into(),
                resource: server,
                target: invited(db, &target).await?,
            }
        }
    };
    let actor = member(account);
    if matches!(command, Command::Invite { .. }) {
        crate::social::command(db, &actor, &command)
            .await
            .map_err(|mut error| {
                // Our own rights were just checked, so this is about the invited player. The
                // answer does not say whether they blocked the member.
                if error.status == StatusCode::FORBIDDEN {
                    error.code = "player_unavailable";
                }
                error
            })
    } else {
        crate::hosting::command(app, db, &actor, &command)
            .await
            .map_err(|mut error| {
                match error.message.id.as_str() {
                    NO_ALLOWANCE => error.code = "no_allowance",
                    TOO_MANY_RUNNING => error.code = "too_many_running",
                    _ => {}
                }
                error
            })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobRequest {
    discord_id: String,
    id: Uuid,
}
/// Progress of the member's own requests, and of others' on servers they run, because a start
/// can join one already under way. A command and what the server answered are only for the
/// member who sent it. Files, logs and the website's console stay in lkjmc.
pub async fn job(
    State(app): State<App>,
    service: Service,
    Body(request): Body<JobRequest>,
) -> Result<Json<Value>> {
    service.require("society")?;
    let mut db = app.db.acquire().await?;
    let account = required(&mut db, &request.discord_id).await?;
    let mut value: Value = sqlx::query_scalar(&format!("SELECT jsonb_build_object('id',j.id,'kind',j.kind,'server_id',j.server_id,'state',j.state,'error',j.error,'updated_at',j.updated_at)||CASE WHEN j.kind='server.console' THEN jsonb_build_object('output',j.result->'output') ELSE '{{}}' END FROM jobs j LEFT JOIN servers s ON s.id=j.server_id WHERE j.id=$3 AND (j.kind IN ('server.create','server.start','server.stop') AND (j.actor=$1 OR {RUNS_SQL}) OR j.kind='server.console' AND j.actor=$1 AND j.payload->>'by'='bot')"))
        .bind(account).bind(false).bind(request.id).fetch_optional(&mut *db).await?.ok_or_else(Error::missing)?;
    if !value["error"].is_null() {
        // Raw host diagnostics stay in lkjmc; the job ID finds them.
        value["error"] = SystemMessage::from_record(&value["error"], &request.id.to_string());
    }
    Ok(Json(value))
}

/// A link is never replaced: whoever holds it has to end it first.
async fn link_is_free(db: &mut PgConnection, discord: &str, account: Uuid) -> Result<()> {
    let held: Vec<Uuid> = sqlx::query_scalar(
        "SELECT account_id FROM discord_links WHERE (discord_id=$1)<>(account_id=$2)",
    )
    .bind(discord)
    .bind(account)
    .fetch_all(db)
    .await?;
    if held.contains(&account) {
        return Err(Error::conflict(
            "text.your_account_is_linked_to_another_discord_account",
        ));
    }
    if !held.is_empty() {
        return Err(Error::conflict(
            "text.that_discord_account_is_linked_to_another_player",
        ));
    }
    Ok(())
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
            let (id, name): (String, String) = sqlx::query_as(
                "SELECT discord_id,discord_name FROM discord_link_codes WHERE code_hash=$1 AND expires_at>now()",
            )
            .bind(clean(code))
            .fetch_optional(&mut *db)
            .await?
            .ok_or_else(invalid)?;
            link_is_free(db, &id, actor.id).await?;
            Ok(json!({"discord_name":name}))
        }
        Command::DiscordLinkConfirm { code } => {
            // Only the game shows whose Discord it is, and a stolen Web session must not
            // leave a link that outlives it.
            if !actor.session_hash.starts_with("game:") {
                return Err(Error::forbidden());
            }
            let row = sqlx::query("DELETE FROM discord_link_codes WHERE code_hash=$1 AND expires_at>now() RETURNING discord_id,discord_name")
                .bind(clean(code)).fetch_optional(&mut *db).await?.ok_or_else(invalid)?;
            let (id, name): (String, String) = (row.get("discord_id"), row.get("discord_name"));
            // A refusal rolls back, so the code still works after unlinking.
            link_is_free(db, &id, actor.id).await?;
            // Linking the same pair again only refreshes the name.
            sqlx::query("INSERT INTO discord_links(discord_id,account_id,discord_name) VALUES($1,$2,$3) ON CONFLICT(discord_id) DO UPDATE SET discord_name=excluded.discord_name,linked_at=now()")
            .bind(&id)
            .bind(actor.id)
            .bind(&name)
            .execute(&mut *db)
            .await?;
            audit(db, actor.id, "discord.link", actor.id, json!({})).await?;
            Ok(json!({"linked":true}))
        }
        Command::DiscordLinkEnd => {
            let ended = sqlx::query("DELETE FROM discord_links WHERE account_id=$1")
                .bind(actor.id)
                .execute(&mut *db)
                .await?
                .rows_affected();
            if ended == 1 {
                audit(
                    db,
                    actor.id,
                    "discord.unlink",
                    actor.id,
                    json!({"by":"member"}),
                )
                .await?;
            }
            Ok(json!({"linked":false}))
        }
        _ => Err(Error::missing()),
    }
}
