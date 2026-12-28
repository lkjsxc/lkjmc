const MEMBER: &str = "123456789012345678";
const GUEST: &str = "223456789012345678";

async fn society(app: &App, path: &str, body: Value) -> (StatusCode, Value) {
    internal(app, "society", None, &format!("/internal/v1/society/{path}"), body).await
}
async fn society_link(app: &App, actor: &Actor, discord: &str) {
    let (status, start) =
        society(app, "link/start", json!({"discord_id":discord,"discord_username":"member.name"})).await;
    assert_eq!(status, StatusCode::OK, "{start}");
    let code = start["code"].as_str().unwrap().to_string();
    // Showing the name neither links nor uses up the code.
    let shown = run(app, actor, Command::DiscordLinkShow { code: code.to_lowercase() }).await;
    assert_eq!(shown["discord_name"], "member.name");
    let (_, view) = society(app, "view", json!({"discord_id":discord})).await;
    assert_eq!(view["linked"], false);
    // The website cannot confirm: it does not show whose Discord this is.
    let confirm = || Request { request_id: Uuid::new_v4(), command: Command::DiscordLinkConfirm { code: code.clone() } };
    let website = Actor { session_hash: "website-session".into(), ..actor.clone() };
    assert!(commands::execute(app, &website, confirm()).await.is_err());
    commands::execute(app, &in_game(actor), confirm()).await.unwrap();
}
fn in_game(actor: &Actor) -> Actor {
    Actor { session_hash: "game:test".into(), ..actor.clone() }
}
async fn society_server(app: &App, owner: &Actor, name: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO servers(id,name,kind,visibility,owner,desired,observed,version,software,memory_mib,cpu_millis,storage_mib,last_observed_at,machine_observed,machine_observed_at) VALUES($1,$2,'custom','invite',$3,'running','running','26.2','paper',4096,2000,16384,now(),'running',now())")
        .bind(id).bind(name).bind(owner.id).execute(&app.db).await.unwrap();
    id
}
fn society_command(discord: &str, command: Value) -> Value {
    json!({"discord_id":discord,"request_id":Uuid::new_v4(),"command":command})
}

#[sqlx::test(migrations = "../../migrations")]
async fn society_link_needs_the_latest_unused_code_and_ends_from_both_sides(pool: PgPool) {
    let app = app(pool);
    let member = account(&app, "Member", false).await;
    let other = account(&app, "Other", false).await;
    let (member, other) = (in_game(&member), in_game(&other));
    let start = json!({"discord_id":MEMBER,"discord_username":"name"});
    // No other service credential can ask, and a player cannot either.
    assert_eq!(internal(&app, "proxy", None, "/internal/v1/society/link/start", start.clone()).await.0, StatusCode::FORBIDDEN);
    let (_, old) = society(&app, "link/start", start.clone()).await;
    let (_, new) = society(&app, "link/start", start).await;
    let confirm = |code: &Value| Request {
        request_id: Uuid::new_v4(),
        command: Command::DiscordLinkConfirm { code: code["code"].as_str().unwrap().into() },
    };
    assert!(commands::execute(&app, &member, confirm(&old)).await.is_err(), "replaced code");
    sqlx::query("UPDATE discord_link_codes SET expires_at=now()").execute(&app.db).await.unwrap();
    assert!(commands::execute(&app, &member, confirm(&new)).await.is_err(), "expired code");
    let (_, code) = society(&app, "link/start", json!({"discord_id":MEMBER,"discord_username":"name"})).await;
    commands::execute(&app, &member, confirm(&code)).await.unwrap();
    assert!(commands::execute(&app, &other, confirm(&code)).await.is_err(), "used code");
    let view = society(&app, "view", json!({"discord_id":MEMBER})).await.1;
    assert_eq!((&view["linked"], &view["name"]), (&json!(true), &json!("Member")));
    run(&app, &member, Command::DiscordLinkEnd).await;
    assert_eq!(society(&app, "view", json!({"discord_id":MEMBER})).await.1["linked"], false);
    society_link(&app, &member, MEMBER).await;
    // A link is never replaced, from either side, and a refusal does not use up the code.
    let (_, code) = society(&app, "link/start", json!({"discord_id":MEMBER,"discord_username":"name"})).await;
    let show = |code: &Value| Request {
        request_id: Uuid::new_v4(),
        command: Command::DiscordLinkShow { code: code["code"].as_str().unwrap().into() },
    };
    for request in [show(&code), confirm(&code)] {
        let error = commands::execute(&app, &other, request).await.unwrap_err();
        assert_eq!((error.status, error.code), (StatusCode::CONFLICT, "conflict"), "Discord user linked elsewhere");
    }
    let (_, second) = society(&app, "link/start", json!({"discord_id":GUEST,"discord_username":"name"})).await;
    for request in [show(&second), confirm(&second)] {
        let error = commands::execute(&app, &member, request).await.unwrap_err();
        assert_eq!((error.status, error.code), (StatusCode::CONFLICT, "conflict"), "account linked elsewhere");
    }
    assert_eq!(society(&app, "view", json!({"discord_id":MEMBER})).await.1["name"], "Member");
    assert_eq!(society(&app, "view", json!({"discord_id":GUEST})).await.1["linked"], false);
    run(&app, &member, Command::DiscordLinkEnd).await;
    commands::execute(&app, &other, confirm(&code)).await.unwrap();
    // The same pair may link again.
    society_link_again(&app, &other).await;
    assert_eq!(society(&app, "view", json!({"discord_id":MEMBER})).await.1["name"], "Other");
    for _ in 0..2 {
        assert_eq!(society(&app, "link/end", json!({"discord_id":MEMBER})).await.0, StatusCode::OK);
    }
    let refused = society(&app, "command", society_command(MEMBER, json!({"type":"server_start","id":Uuid::new_v4()}))).await;
    assert_eq!((refused.0, &refused.1["error"]["code"]), (StatusCode::CONFLICT, &json!("not_linked")));
    for bad in ["Display Name", "a", "na\u{202e}me"] {
        let (_, body) = society(&app, "link/start", json!({"discord_id":MEMBER,"discord_username":bad})).await;
        assert_eq!(body["error"]["code"], "invalid_discord_username");
    }
    for bad in [json!({}), json!({"discord_id":MEMBER,"extra":1})] {
        let (status, body) = society(&app, "view", bad).await;
        assert_eq!((status, &body["error"]["code"]), (StatusCode::BAD_REQUEST, &json!("invalid_request")));
    }
    for bad in ["1", "012345678901234567", "12345678901234567x"] {
        let (status, body) = society(&app, "view", json!({"discord_id":bad})).await;
        assert_eq!((status, &body["error"]["code"]), (StatusCode::BAD_REQUEST, &json!("invalid_discord_id")));
    }
}
#[sqlx::test(migrations = "../../migrations")]
async fn society_forgets_an_unlinked_discord_user(pool: PgPool) {
    let app = app(pool);
    let member = account(&app, "Member", false).await;
    let own = society_server(&app, &member, "Own").await;
    society_link(&app, &member, MEMBER).await;
    let stop = society_command(MEMBER, json!({"type":"server_stop","id":own}));
    assert_eq!(society(&app, "command", stop).await.0, StatusCode::OK);
    run(&app, &in_game(&member), Command::DiscordLinkEnd).await;
    // A code that is never used, and the one answer kept for retries.
    society(&app, "link/start", json!({"discord_id":GUEST,"discord_username":"member.name"})).await;
    sqlx::query("UPDATE discord_link_codes SET expires_at=now()-interval '1 second'").execute(&app.db).await.unwrap();
    let kept = "SELECT count(*) FROM society_requests";
    sqlx::query("UPDATE society_requests SET created_at=now()-interval '29 days'").execute(&app.db).await.unwrap();
    let maintenance = tokio::spawn(lkjmc_core::services::maintenance(app.clone()));
    for _ in 0..100 {
        if sqlx::query_scalar::<_, i64>("SELECT count(*) FROM discord_link_codes").fetch_one(&app.db).await.unwrap() == 0 { break; }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    maintenance.abort();
    assert_eq!(sqlx::query_scalar::<_, i64>(kept).fetch_one(&app.db).await.unwrap(), 1, "retries within 30 days");
    sqlx::query("UPDATE society_requests SET created_at=now()-interval '31 days'").execute(&app.db).await.unwrap();
    // The other periodic work fails without this setting; forgetting must not wait for it.
    sqlx::query("DELETE FROM settings WHERE key='official_mutations_paused'").execute(&app.db).await.unwrap();
    let maintenance = tokio::spawn(lkjmc_core::services::maintenance(app.clone()));
    for _ in 0..100 {
        if sqlx::query_scalar::<_, i64>(kept).fetch_one(&app.db).await.unwrap() == 0 { break; }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    maintenance.abort();
    // No table still names the Discord user or the username.
    let tables: Vec<String> = sqlx::query_scalar("SELECT tablename::text FROM pg_tables WHERE schemaname='public'").fetch_all(&app.db).await.unwrap();
    for table in tables {
        let left: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM \"{table}\" t WHERE t::text LIKE '%'||$1||'%' OR t::text LIKE '%'||$2||'%' OR t::text LIKE '%member.name%'"))
            .bind(MEMBER).bind(GUEST).fetch_one(&app.db).await.unwrap();
        assert_eq!(left, 0, "{table}");
    }
}
async fn society_link_again(app: &App, actor: &Actor) {
    let (_, start) = society(app, "link/start", json!({"discord_id":MEMBER,"discord_username":"name"})).await;
    run(app, &in_game(actor), Command::DiscordLinkConfirm { code: start["code"].as_str().unwrap().into() }).await;
}

#[sqlx::test(migrations = "../../migrations")]
async fn society_commands_reach_only_servers_the_member_runs(pool: PgPool) {
    let app = app(pool);
    // An lkjmc administrator gains nothing here over an ordinary member.
    let member = account(&app, "Member", true).await;
    let stranger = account(&app, "Stranger", false).await;
    let guest = account(&app, "Guest", false).await;
    society_link(&app, &member, MEMBER).await;
    let own = society_server(&app, &member, "Own").await;
    let foreign = society_server(&app, &stranger, "Foreign").await;
    let (smp, _) = official(&app).await;
    for id in [foreign, smp] {
        for kind in ["server_start", "server_stop"] {
            let (status, body) = society(&app, "command", society_command(MEMBER, json!({"type":kind,"id":id}))).await;
            assert_eq!((status, &body["error"]["code"]), (StatusCode::FORBIDDEN, &json!("not_your_server")));
        }
    }
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM jobs").fetch_one(&app.db).await.unwrap(), 0);
    let view = society(&app, "view", json!({"discord_id":MEMBER})).await.1;
    let row = |id: Uuid| view["servers"].as_array().unwrap().iter().find(|s| s["id"] == json!(id)).cloned();
    assert!(row(foreign).is_none(), "private server seen only as administrator");
    assert_eq!(row(own).unwrap()["can_invite"], true);
    assert_eq!(row(smp).unwrap()["can_start_stop"], false);

    // The same request twice is one action.
    let stop = society_command(MEMBER, json!({"type":"server_stop","id":own}));
    let first = society(&app, "command", stop.clone()).await;
    assert_eq!(first.0, StatusCode::OK, "{}", first.1);
    assert_eq!(society(&app, "command", stop).await.1, first.1);
    let job = first.1["result"]["job_id"].clone();
    let (status, state) = society(&app, "job", json!({"discord_id":MEMBER,"id":job})).await;
    assert_eq!((status, &state["state"]), (StatusCode::OK, &json!("queued")));
    society_link(&app, &guest, GUEST).await;
    assert_eq!(society(&app, "job", json!({"discord_id":GUEST,"id":job})).await.0, StatusCode::NOT_FOUND);

    // Raw host diagnostics never reach the bot, and an operator can follow another's job.
    sqlx::query("UPDATE jobs SET state='failed',error='/srv/private path'").execute(&app.db).await.unwrap();
    sqlx::query("INSERT INTO server_members(server_id,account_id,role) VALUES($1,$2,'operator')").bind(own).bind(guest.id).execute(&app.db).await.unwrap();
    let (_, state) = society(&app, "job", json!({"discord_id":GUEST,"id":job})).await;
    assert_eq!((&state["state"], &state["error"]["id"]), (&json!("failed"), &json!("system.unknown")), "{state}");
    // An operator cannot end a file inspection by starting, even as an lkjmc administrator.
    sqlx::query("UPDATE accounts SET administrator=true WHERE id=$1").bind(guest.id).execute(&app.db).await.unwrap();
    sqlx::query("UPDATE servers SET maintenance=true,maintenance_job_id=NULL,observed='stopped',inspection='{}'::jsonb WHERE id=$1").bind(own).execute(&app.db).await.unwrap();
    let (_, body) = society(&app, "command", society_command(GUEST, json!({"type":"server_start","id":own}))).await;
    assert_eq!(body["error"]["code"], "not_your_server");
    sqlx::query("DELETE FROM server_members WHERE server_id=$1").bind(own).execute(&app.db).await.unwrap();

    // Invitations: by linked Discord user or exact Java name, and never a guess.
    let invite = |target: Value| society_command(MEMBER, json!({"type":"invite","server":own,"target":target}));
    let by_link = invite(json!({"discord_id":GUEST}));
    let (status, body) = society(&app, "command", by_link.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // The guest unlinks before the retry: still the first answer.
    society(&app, "link/end", json!({"discord_id":GUEST})).await;
    assert_eq!(society(&app, "command", by_link).await.1, body);
    let (_, myself) = society(&app, "command", invite(json!({"discord_id":MEMBER}))).await;
    assert_eq!(myself["error"]["code"], "player_unavailable");
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM server_members WHERE server_id=$1").bind(own).fetch_one(&app.db).await.unwrap(), 0, "the guest still has to accept");
    for (who, subject) in [(&stranger, "a"), (&guest, "b")] {
        sqlx::query("INSERT INTO identities(account_id,issuer,subject,display_name) VALUES($1,'java',$2,'Steve')").bind(who.id).bind(subject).execute(&app.db).await.unwrap();
    }
    let (_, body) = society(&app, "command", invite(json!({"java_name":"steve"}))).await;
    assert_eq!(body["error"]["code"], "player_ambiguous");
    let (_, body) = society(&app, "command", invite(json!({"java_name":"stev"}))).await;
    assert_eq!(body["error"]["code"], "player_not_found");
    sqlx::query("UPDATE identities SET display_name='Alex' WHERE account_id=$1").bind(guest.id).execute(&app.db).await.unwrap();
    assert_eq!(society(&app, "command", invite(json!({"java_name":"steve"}))).await.0, StatusCode::OK);

    // A banned account keeps its link but can do nothing.
    sqlx::query("UPDATE accounts SET banned_until=now()+interval '1 day' WHERE id=$1").bind(member.id).execute(&app.db).await.unwrap();
    let (_, body) = society(&app, "command", invite(json!({"java_name":"steve"}))).await;
    assert_eq!(body["error"]["code"], "not_linked");
}

#[sqlx::test(migrations = "../../migrations")]
async fn society_create_offers_only_what_the_allowance_accepts(pool: PgPool) {
    let mut app = app(pool);
    Arc::make_mut(&mut app.config).development = false;
    app.presets = Arc::new(vec![serde_json::from_value(json!({"software":"paper","version":"1.21.11","java":21,"url":"https://example.com/paper.jar","sha256":"a".repeat(64)})).unwrap()]);
    let member = account(&app, "Member", false).await;
    society_link(&app, &member, MEMBER).await;
    let create = |version: &str| society_command(MEMBER, json!({"type":"server_create","name":"Survival","runtime_ref":version}));
    let view = society(&app, "view", json!({"discord_id":MEMBER})).await.1;
    assert_eq!((&view["create"]["allowed"], &view["create"]["refusal"]), (&json!(false), &json!("no_allowance")));
    let version = app.presets[0].reference();
    let (status, body) = society(&app, "command", create(&version)).await;
    assert_eq!((status, &body["error"]["code"]), (StatusCode::CONFLICT, &json!("no_allowance")));
    let (_, body) = society(&app, "command", create("paper:0:")).await;
    assert_eq!(body["error"]["code"], "version_unavailable");

    // The link alone gives what the Society's rank allows; an allowance set for the account decides over it.
    sqlx::query("INSERT INTO trust_ranks(id,name,server_count,concurrent_servers,memory_mib,cpu_millis,storage_mib) VALUES(3,'Society',1,1,4096,2000,16384)").execute(&app.db).await.unwrap();
    let limits = async |account: Uuid| -> (i32, i64) {
        sqlx::query_as("SELECT server_count,storage_mib FROM effective_hosting_allowances WHERE account_id=$1").bind(account).fetch_one(&app.db).await.unwrap()
    };
    assert_eq!(limits(member.id).await, (1, 16384));
    let unlinked = account(&app, "Unlinked", false).await;
    assert_eq!(limits(unlinked.id).await.0, 0);
    sqlx::query("INSERT INTO hosting_allowances(account_id,server_count,concurrent_servers,memory_mib,cpu_millis,storage_mib,backup_mib) VALUES($1,0,0,0,0,0,0)").bind(member.id).execute(&app.db).await.unwrap();
    assert_eq!(limits(member.id).await, (0, 0));
    sqlx::query("DELETE FROM hosting_allowances").execute(&app.db).await.unwrap();
    let view = society(&app, "view", json!({"discord_id":MEMBER})).await.1;
    assert_eq!((&view["create"]["allowed"], &view["address"]), (&json!(true), &json!("127.0.0.1:25691")));

    // A full or busy host declines at once and keeps nothing; an old report declines nothing.
    let room = async |memory: i64, busy: bool| {
        let body = json!({"memory_mib":memory,"cpu_millis":8000,"storage_mib":65536,"busy":busy});
        assert_eq!(internal(&app, "host", None, "/internal/v1/host-room", body).await.0, StatusCode::OK);
    };
    let body = json!({"memory_mib":0,"cpu_millis":0,"storage_mib":0,"busy":true});
    assert_eq!(internal(&app, "society", None, "/internal/v1/host-room", body).await.0, StatusCode::FORBIDDEN);
    for (memory, busy, code) in [(1024, false, "host_full"), (65536, true, "host_busy")] {
        room(memory, busy).await;
        let view = society(&app, "view", json!({"discord_id":MEMBER})).await.1;
        assert_eq!((&view["create"]["allowed"], &view["create"]["refusal"]), (&json!(false), &json!(code)));
        let (status, body) = society(&app, "command", create(&version)).await;
        assert_eq!((status, &body["error"]["code"]), (StatusCode::CONFLICT, &json!(code)));
    }
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM servers").fetch_one(&app.db).await.unwrap(), 0);
    let asleep = society_server(&app, &member, "Asleep").await;
    sqlx::query("UPDATE servers SET desired='stopped',observed='stopped' WHERE id=$1").bind(asleep).execute(&app.db).await.unwrap();
    let start = || society_command(MEMBER, json!({"type":"server_start","id":asleep}));
    assert_eq!(society(&app, "command", start()).await.1["error"]["code"], "host_busy");
    // A report from before a server stopped does not know the room that stop gave back.
    room(1024, false).await;
    assert_eq!(society(&app, "command", start()).await.1["error"]["code"], "host_full");
    sqlx::query("INSERT INTO jobs(id,actor,worker,kind,payload,state) VALUES($1,$2,'host','server.stop','{}','succeeded')").bind(Uuid::new_v4()).bind(member.id).execute(&app.db).await.unwrap();
    assert_eq!(society(&app, "command", start()).await.0, StatusCode::OK);
    sqlx::query("DELETE FROM jobs").execute(&app.db).await.unwrap();
    sqlx::query("UPDATE servers SET desired='stopped' WHERE id=$1").bind(asleep).execute(&app.db).await.unwrap();
    room(65536, true).await;
    sqlx::query("UPDATE host_room SET observed_at=now()-interval '3 minutes'").execute(&app.db).await.unwrap();
    let (status, body) = society(&app, "command", start()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    sqlx::query("DELETE FROM jobs").execute(&app.db).await.unwrap();
    sqlx::query("DELETE FROM servers").execute(&app.db).await.unwrap();
    room(65536, false).await;
    sqlx::query("INSERT INTO trust_ranks(id,name,server_count,concurrent_servers,memory_mib,cpu_millis,storage_mib) VALUES(99,'Test',1,1,8192,4000,40960)").execute(&app.db).await.unwrap();
    sqlx::query("UPDATE accounts SET trust_rank=99 WHERE id=$1").bind(member.id).execute(&app.db).await.unwrap();
    let view = society(&app, "view", json!({"discord_id":MEMBER})).await.1;
    assert_eq!(view["create"]["versions"][0]["runtime_ref"], json!(version));
    let request = create(&version);
    let (status, body) = society(&app, "command", request.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let visibility: String = sqlx::query_scalar("SELECT visibility FROM servers WHERE owner=$1").bind(member.id).fetch_one(&app.db).await.unwrap();
    assert_eq!(visibility, "invite");
    let view = society(&app, "view", json!({"discord_id":MEMBER})).await.1;
    assert_eq!((&view["create"]["allowed"], &view["create"]["used"]), (&json!(false), &json!(1)));
    // Relinked to another account in between, a retry must not create a second server.
    let other = account(&app, "Other", false).await;
    sqlx::query("UPDATE accounts SET trust_rank=99 WHERE id=$1").bind(other.id).execute(&app.db).await.unwrap();
    society(&app, "link/end", json!({"discord_id":MEMBER})).await;
    society_link_again(&app, &other).await;
    assert_eq!(society(&app, "command", request).await.1, body);
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM servers").fetch_one(&app.db).await.unwrap(), 1);
}

#[sqlx::test(migrations = "../../migrations")]
async fn society_servers_open_by_link_only_and_closed_ones_to_nobody(pool: PgPool) {
    let app = app(pool);
    let proxy = join_proxy(&app).await;
    let owner = account(&app, "Owner", false).await;
    let admin = account(&app, "Admin", true).await;
    let other = account(&app, "Other", false).await;
    let session = join_connect(&app, &proxy, Uuid::from_u128(77), "java").await;
    let player = Actor { id: id(&session, "account_id"), ..other.clone() };
    let server = join_server(&app, "official", "running").await;
    let set = async |visibility: &str| {
        run(&app, &owner, Command::ServerConfigure { id: server, name: "Circle".into(), visibility: visibility.into() }).await;
    };
    sqlx::query("UPDATE servers SET kind='custom',owner=$2 WHERE id=$1").bind(server).bind(owner.id).execute(&app.db).await.unwrap();
    // An invitation accepted earlier does not count.
    sqlx::query("INSERT INTO server_members(server_id,account_id,role) VALUES($1,$2,'guest')").bind(server).bind(player.id).execute(&app.db).await.unwrap();
    let enters = async |account: Uuid| lkjmc_core::hosting::can_join(&mut app.db.acquire().await.unwrap(), account, server).await;
    let web = async |actor: &Actor| {
        let (status, play) = http(&app, actor, "GET", "/api/v1/view/play", json!({}), false).await;
        assert_eq!(status, StatusCode::OK, "{play}");
        play["servers"].as_array().unwrap().iter().find(|s| s["id"] == server.to_string()).cloned()
    };
    let game = async || {
        let body = json!({"account_id":session["account_id"],"session_id":session["session_id"],"view":"play","query":{}});
        let (status, play) = host_http(&app, &proxy, "/internal/v1/game/view", body).await;
        assert_eq!(status, StatusCode::OK, "{play}");
        play["servers"].as_array().unwrap().iter().find(|s| s["id"] == server.to_string()).cloned()
    };
    let join = async || {
        host_http(&app, &proxy, "/internal/v1/game/command", json!({"account_id":session["account_id"],"session_id":session["session_id"],"request_id":Uuid::new_v4(),"command":{"type":"server_join","id":server}})).await
    };

    set("society").await;
    let (status, refused) = join().await;
    assert_eq!((status, &refused["error"]["message"]["id"]), (StatusCode::FORBIDDEN, &json!("text.only_for_the_society_link_discord_first")));
    assert!(web(&player).await.is_none(), "not on the website");
    // The game gets the name and how to get in, and nothing else about the server.
    let hint = game().await.unwrap();
    assert_eq!(hint, json!({"id":server,"name":"Circle","kind":"custom","listed":false,"status":{"actions":{"join":{"allowed":false,"reason":"society_link_required"}}}}));
    assert!(enters(owner.id).await.is_ok() && enters(admin.id).await.is_ok() && enters(other.id).await.is_err());
    assert_eq!(web(&owner).await.unwrap()["listed"], true);
    assert_eq!(web(&admin).await.unwrap()["listed"], false);

    society_link(&app, &player, MEMBER).await;
    assert_eq!(society(&app, "links", json!({})).await.1, json!({"discord_ids":[MEMBER]}));
    assert_eq!(internal(&app, "proxy", None, "/internal/v1/society/links", json!({})).await.0, StatusCode::FORBIDDEN);
    assert_eq!(game().await.unwrap()["listed"], true);
    let (status, joined) = join().await;
    assert_eq!(status, StatusCode::OK, "{joined}");

    // The end of the link closes it again, also for someone who is inside.
    assert_eq!(society(&app, "link/end", json!({"discord_id":MEMBER})).await.0, StatusCode::OK);
    assert!(lkjmc_core::hosting::can_remain(&mut app.db.acquire().await.unwrap(), player.id, server).await.is_err());
    assert_eq!(join().await.0, StatusCode::FORBIDDEN);

    society_link(&app, &player, MEMBER).await;
    set("closed").await;
    for account in [owner.id, admin.id, player.id] {
        assert!(enters(account).await.is_err());
    }
    for actor in [&owner, &admin, &player] {
        assert!(web(actor).await.is_none(), "{} still sees it", actor.id);
    }
    assert!(game().await.is_none());
    // Its owner still finds it in Hosting and can open it again.
    let (_, hosting) = http(&app, &owner, "GET", "/api/v1/view/servers", json!({}), false).await;
    assert!(hosting["servers"].as_array().unwrap().iter().any(|s| s["id"] == server.to_string()), "{hosting}");
    // Starting it would only hold the allowance: the host refuses a server nobody can join.
    sqlx::query("UPDATE servers SET desired='stopped',observed='stopped' WHERE id=$1").bind(server).execute(&app.db).await.unwrap();
    for (actor, status) in [(&owner, StatusCode::CONFLICT), (&other, StatusCode::FORBIDDEN)] {
        assert_eq!(multi_team_command(&app, actor, Command::ServerStart { id: server }).await.0, status);
    }
    assert_eq!(sqlx::query_scalar::<_, String>("SELECT desired FROM servers WHERE id=$1").bind(server).fetch_one(&app.db).await.unwrap(), "stopped");
    // The lobby and the official world stay open to everyone.
    for kind in ["official", "lobby"] {
        sqlx::query("UPDATE servers SET kind=$2,visibility='public' WHERE id=$1").bind(server).bind(kind).execute(&app.db).await.unwrap();
        for visibility in ["society", "closed"] {
            assert_eq!(multi_team_command(&app, &admin, Command::ServerConfigure { id: server, name: "Circle".into(), visibility: visibility.into() }).await.0, StatusCode::BAD_REQUEST);
        }
    }
    sqlx::query("UPDATE servers SET kind='custom' WHERE id=$1").bind(server).execute(&app.db).await.unwrap();
    set("invite").await;
    assert!(enters(player.id).await.is_ok(), "the old invitation counts again");
}

/// Leases the next host job and asks for its context, as the host agent does.
async fn society_lease(app: &App, token: &str, kind: &str) -> (Value, Value) {
    let (_, polled) = host_http(app, token, "/internal/v1/poll", json!({})).await;
    let job = polled["job"].clone();
    assert_eq!(job["kind"], kind, "{job}");
    let path = format!("/internal/v1/jobs/{}/context", id(&job, "id"));
    let (status, context) = host_http(app, token, &path, json!({"lease_token":job["lease_token"]})).await;
    assert_eq!(status, StatusCode::OK, "{context}");
    (job, context)
}
async fn society_ack(app: &App, token: &str, job: &Value, state: &str, result: Value) {
    let path = format!("/internal/v1/jobs/{}/ack", id(job, "id"));
    let (status, body) = host_http(app, token, &path, json!({"lease_token":job["lease_token"],"state":state,"result":result})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_start_the_host_refuses_gives_its_allowance_back(pool: PgPool) {
    let app = app(pool);
    let owner = account(&app, "Owner", false).await;
    sqlx::query("INSERT INTO hosting_allowances VALUES($1,2,1,4096,2000,32768,32768)").bind(owner.id).execute(&app.db).await.unwrap();
    let first = society_server(&app, &owner, "First").await;
    let second = society_server(&app, &owner, "Second").await;
    sqlx::query("UPDATE servers SET desired='stopped',observed='stopped'").execute(&app.db).await.unwrap();
    let token = host_token(&app).await;
    // Closed while the start still waits for the host.
    run(&app, &owner, Command::ServerStart { id: first }).await;
    run(&app, &owner, Command::ServerConfigure { id: first, name: "First".into(), visibility: "closed".into() }).await;
    let (job, context) = society_lease(&app, &token, "server.start").await;
    assert_eq!(context["effect"], "none", "{context}");
    society_ack(&app, &token, &job, "failed", json!({"effect":"none"})).await;
    let (status, body) = multi_team_command(&app, &owner, Command::ServerStart { id: second }).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let desired: String = sqlx::query_scalar("SELECT desired FROM servers WHERE id=$1").bind(first).fetch_one(&app.db).await.unwrap();
    assert_eq!(desired, "stopped");
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_report_from_before_a_guest_shut_down_declines_no_start(pool: PgPool) {
    let app = app(pool);
    let owner = account(&app, "Owner", false).await;
    sqlx::query("INSERT INTO hosting_allowances VALUES($1,1,1,4096,2000,16384,16384)").bind(owner.id).execute(&app.db).await.unwrap();
    let token = host_token(&app).await;
    let room = async |memory: i64| {
        let body = json!({"memory_mib":memory,"cpu_millis":memory,"storage_mib":0,"busy":false});
        assert_eq!(host_http(&app, &token, "/internal/v1/host-room", body).await.0, StatusCode::OK);
    };
    let created = run(&app, &owner, serde_json::from_value(json!({
        "type":"server_create","name":"New","software":"custom","version":"1.21.11","memory_mib":4096,
        "cpu_millis":2000,"storage_mib":16384,"visibility":"invite","community":null})).unwrap()).await;
    let server = id(&created, "server_id");
    let start = async || multi_team_command(&app, &owner, Command::ServerStart { id: server }).await;
    // The server's own guest runs while it is created, and takes the last room.
    let (job, _) = society_lease(&app, &token, "server.create").await;
    room(0).await;
    society_ack(&app, &token, &job, "succeeded", json!({"effect":"committed","observed":"stopped"})).await;
    let (status, body) = start().await;
    assert_eq!(status, StatusCode::OK, "after creating: {body}");
    sqlx::query("DELETE FROM jobs").execute(&app.db).await.unwrap();
    sqlx::query("UPDATE servers SET desired='stopped'").execute(&app.db).await.unwrap();
    // The same while its files are open.
    for open in [true, false] {
        run(&app, &owner, Command::ServerInspection { id: server, open }).await;
        let (job, _) = society_lease(&app, &token, "server.inspection").await;
        let session = &job["payload"]["inspection"];
        room(0).await;
        society_ack(&app, &token, &job, "succeeded", json!({"effect":"committed","inspection_id":session["id"],"open":open,"guest_ready":open,"game_stopped":true,"expires_unix":session["expires_unix"]})).await;
    }
    let (status, body) = start().await;
    assert_eq!(status, StatusCode::OK, "after closing files: {body}");
    sqlx::query("DELETE FROM jobs").execute(&app.db).await.unwrap();
    sqlx::query("UPDATE servers SET desired='stopped'").execute(&app.db).await.unwrap();
    // A newer report of a full host still declines at once.
    room(0).await;
    assert_eq!(start().await.1["error"]["code"], "host_full");
}

#[sqlx::test(migrations = "../../migrations")]
async fn society_commands_run_only_where_the_member_may(pool: PgPool) {
    let app = app(pool);
    let owner = account(&app, "Owner", false).await;
    let operator = account(&app, "Operator", true).await;
    society_link(&app, &owner, MEMBER).await;
    society_link(&app, &operator, GUEST).await;
    let own = society_server(&app, &owner, "Own").await;
    let shared = society_server(&app, &owner, "Shared").await;
    let (smp, _) = official(&app).await;
    sqlx::query("UPDATE servers SET visibility='society' WHERE id=$1").bind(shared).execute(&app.db).await.unwrap();
    sqlx::query("UPDATE servers SET desired='running',observed='running' WHERE id=$1").bind(smp).execute(&app.db).await.unwrap();
    let role = async |server: Uuid, role: &str| {
        sqlx::query("INSERT INTO server_members(server_id,account_id,role) VALUES($1,$2,$3) ON CONFLICT(server_id,account_id) DO UPDATE SET role=$3").bind(server).bind(operator.id).bind(role).execute(&app.db).await.unwrap();
    };
    let token = host_token(&app).await;
    let ask = async |who: &str, server: Uuid, line: &str| {
        let (_, body) = society(&app, "command", society_command(who, json!({"type":"console","server":server,"line":line}))).await;
        body
    };
    // Who may see a server, or administers lkjmc, may still not command it.
    role(own, "guest").await;
    for server in [own, shared, smp] {
        assert_eq!(ask(GUEST, server, "list").await["error"]["code"], "not_your_server");
    }
    assert_eq!(ask(MEMBER, smp, "list").await["error"]["code"], "not_your_server");
    for line in ["", " / ", "say a\nstop", "say \u{1b}[0m", &"a".repeat(1025)] {
        assert_eq!(ask(MEMBER, own, line).await["error"]["code"], "invalid_command", "{line:?}");
    }
    for line in ["stop", "/minecraft:stop now", "//stop", "execute as @a run stop", "Restart"] {
        assert_eq!(ask(MEMBER, own, line).await["error"]["code"], "use_stop", "{line:?}");
    }
    sqlx::query("UPDATE servers SET observed='stopped' WHERE id=$1").bind(own).execute(&app.db).await.unwrap();
    assert_eq!(ask(MEMBER, own, "list").await["error"]["code"], "server_not_running");
    sqlx::query("UPDATE servers SET observed='running' WHERE id=$1").bind(own).execute(&app.db).await.unwrap();
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM jobs").fetch_one(&app.db).await.unwrap(), 0);

    let finish = async || {
        sqlx::query("DELETE FROM jobs").execute(&app.db).await.unwrap();
        sqlx::query("UPDATE servers SET maintenance=false,maintenance_job_id=NULL").execute(&app.db).await.unwrap();
    };
    // Operators, also of the official world when they are listed there.
    role(own, "operator").await;
    role(smp, "operator").await;
    let view = society(&app, "view", json!({"discord_id":GUEST})).await.1;
    for server in view["servers"].as_array().unwrap() {
        assert_eq!(server["can_console"], server["id"] != json!(shared), "{server}");
    }
    for (who, server) in [(GUEST, own), (GUEST, smp), (MEMBER, own)] {
        let asked = ask(who, server, "/gamemode creative Steve").await;
        let (job, context) = society_lease(&app, &token, "server.console").await;
        assert!(context["rejected"].is_null(), "{context}");
        assert_eq!((&job["id"], &job["payload"]["line"]), (&asked["result"]["job_id"], &json!("gamemode creative Steve")));
        society_ack(&app, &token, &job, "succeeded", json!({"effect":"committed","output":{"lines":["Set Steve's game mode"],"truncated":false}})).await;
        let read = async |who: &str| society(&app, "job", json!({"discord_id":who,"id":job["id"]})).await;
        let (_, state) = read(who).await;
        assert_eq!((&state["kind"], &state["output"]), (&json!("server.console"), &json!({"lines":["Set Steve's game mode"],"truncated":false})), "{state}");
        // Not even the owner reads what somebody else asked.
        assert_eq!(read(if who == GUEST { MEMBER } else { GUEST }).await.0, StatusCode::NOT_FOUND);
        finish().await;
    }
    let audited: Vec<Value> = sqlx::query_scalar("SELECT detail FROM audit WHERE action='server.console'").fetch_all(&app.db).await.unwrap();
    assert_eq!(audited, vec![json!({"command":"gamemode creative Steve","by":"bot"}); 3]);

    // The bot can tell a delivery nobody can confirm from a success.
    ask(MEMBER, own, "list").await;
    let (job, context) = society_lease(&app, &token, "server.console").await;
    society_ack(&app, &token, &job, "delivery_unknown", json!({"effect":"uncertain","prepared_receipt":true,"job_id":job["id"],
        "command_sha256":lkjmc_core::auth::hash("list\n"),"authorized_at":context["job"]["host_authorized_at"],"prepared_lease_token":job["lease_token"]})).await;
    let (_, state) = society(&app, "job", json!({"discord_id":MEMBER,"id":job["id"]})).await;
    assert_eq!((&state["state"], &state["output"]), (&json!("delivery_unknown"), &Value::Null), "{state}");
    // After a first attempt the host only looks up what happened, also when the machine is down.
    ask(MEMBER, own, "list").await;
    assert_eq!(ask(MEMBER, own, "list").await["error"]["code"], "command_pending");
    let (_, first) = society_lease(&app, &token, "server.console").await;
    assert!(first["server"]["reconcile_only"].is_null(), "{first}");
    sqlx::query("UPDATE jobs SET lease_until=now()-interval '1 second' WHERE state='leased'").execute(&app.db).await.unwrap();
    let (job, again) = society_lease(&app, &token, "server.console").await;
    assert_eq!(again["server"]["reconcile_only"], true, "{again}");
    society_ack(&app, &token, &job, "delivery_unknown", json!({"effect":"uncertain","machine_stopped":true,"job_id":job["id"],
        "command_sha256":lkjmc_core::auth::hash("list\n"),"authorized_at":again["job"]["host_authorized_at"]})).await;
    // The website's console stays in lkjmc.
    let console = run(&app, &owner, Command::ServerConsole { id: own, line: "help".into() }).await;
    assert_eq!(society(&app, "job", json!({"discord_id":MEMBER,"id":console["job_id"]})).await.0, StatusCode::NOT_FOUND);
    finish().await;

    // The role was taken away before the host took the job.
    ask(GUEST, own, "list").await;
    role(own, "guest").await;
    let (_, context) = society_lease(&app, &token, "server.console").await;
    assert_eq!(context["effect"], "none", "{context}");
    assert!(!context["rejected"].is_null(), "{context}");
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_command_on_a_server_does_not_keep_players_out(pool: PgPool) {
    let app = app(pool);
    let owner = account(&app, "Owner", false).await;
    society_link(&app, &owner, MEMBER).await;
    let (host, proxy) = (host_token(&app).await, join_proxy(&app).await);
    for kind in ["official", "lobby"] {
        let server = join_server(&app, kind, "running").await;
        sqlx::query("UPDATE servers SET desired='running' WHERE id=$1").bind(server).execute(&app.db).await.unwrap();
        sqlx::query("INSERT INTO server_members(server_id,account_id,role) VALUES($1,$2,'operator')").bind(server).bind(owner.id).execute(&app.db).await.unwrap();
        let (status, asked) = society(&app, "command", society_command(MEMBER, json!({"type":"console","server":server,"line":"list"}))).await;
        assert_eq!(status, StatusCode::OK, "{asked}");
        let (job, _) = society_lease(&app, &host, "server.console").await;
        // The host is sending the line and reading the log. Somebody joins meanwhile.
        let player = join_connect(&app, &proxy, Uuid::new_v4(), "java").await;
        let route = json!({"account_id":player["account_id"],"session_id":player["session_id"],"server_id":server});
        let (status, body) = host_http(&app, &proxy, "/internal/v1/game/route", route.clone()).await;
        assert_eq!((status, &body["ready"]), (StatusCode::OK, &json!(true)), "{kind}: {body}");
        // A stop that is asked for meanwhile still closes the server, also after the command.
        if kind == "official" {
            run(&app, &owner, Command::ServerStop { id: server }).await;
            assert_eq!(host_http(&app, &proxy, "/internal/v1/game/route", route.clone()).await.0, StatusCode::SERVICE_UNAVAILABLE);
        }
        society_ack(&app, &host, &job, "succeeded", json!({"effect":"committed","output":null})).await;
        if kind == "official" {
            assert_eq!(host_http(&app, &proxy, "/internal/v1/game/route", route).await.0, StatusCode::SERVICE_UNAVAILABLE);
            society_lease(&app, &host, "server.stop").await;
        }
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn society_view_names_the_player_as_the_servers_do(pool: PgPool) {
    let app = app(pool);
    let owner = account(&app, "Owner", false).await;
    society_link(&app, &owner, MEMBER).await;
    let name = async || society(&app, "view", json!({"discord_id":MEMBER})).await.1["player"].clone();
    let plays = async |native: Uuid, issuer: &str, subject: String, name: &str| {
        sqlx::query("UPDATE profiles SET native_uuid=$2 WHERE account_id=$1").bind(owner.id).bind(native).execute(&app.db).await.unwrap();
        sqlx::query("INSERT INTO identities(issuer,subject,account_id,display_name) VALUES($1,$2,$3,$4)").bind(issuer).bind(subject).bind(owner.id).bind(name).execute(&app.db).await.unwrap();
    };
    sqlx::query("DELETE FROM identities WHERE account_id=$1").bind(owner.id).execute(&app.db).await.unwrap();
    assert_eq!(name().await, Value::Null);
    plays(Uuid::from_u128(2535412345678901), "bedrock", "2535412345678901".into(), "Long Bedrock Name").await;
    assert_eq!(name().await, ".Long_Bedrock_Na");
    // Linked with Java, they play as that.
    let java = Uuid::new_v4();
    plays(java, "java", java.to_string(), "Steve").await;
    assert_eq!(name().await, "Steve");
}

#[sqlx::test(migrations = "../../migrations")]
async fn society_expires_only_bot_command_records(pool: PgPool) {
    let app = app(pool);
    let member = account(&app, "Member", false).await;
    let own = society_server(&app, &member, "Own").await;
    society_link(&app, &member, MEMBER).await;
    for (line, days) in [("list", 179), ("time query daytime", 181)] {
        let cmd = society_command(MEMBER, json!({"type":"console","server":own,"line":line}));
        assert_eq!(society(&app, "command", cmd).await.0, StatusCode::OK);
        sqlx::query("UPDATE audit SET created_at=now()-make_interval(days=>$1) WHERE detail->>'command'=$2")
            .bind(days).bind(line).execute(&app.db).await.unwrap();
        sqlx::query("UPDATE jobs SET state='succeeded',created_at=now()-make_interval(days=>$1),updated_at=now()-interval '2 days',result='{\"output\":{}}' WHERE payload->>'line'=$2")
            .bind(days).bind(line).execute(&app.db).await.unwrap();
    }
    // The website shares the console action but has no bot marker.
    sqlx::query("INSERT INTO audit(service,action,resource,detail,created_at) VALUES('web','server.console','test','{\"command\":\"seed\"}',now()-interval '181 days')")
        .execute(&app.db).await.unwrap();
    sqlx::query("INSERT INTO jobs(id,worker,kind,payload,state,created_at) VALUES(gen_random_uuid(),'host','server.console','{\"line\":\"seed\"}','failed',now()-interval '181 days')")
        .execute(&app.db).await.unwrap();
    // An uncertain delivery is final. A leased command may still need its payload.
    sqlx::query("INSERT INTO jobs(id,worker,kind,payload,state,created_at) SELECT gen_random_uuid(),'host','server.console',jsonb_build_object('by','bot','line',s),s,now()-interval '181 days' FROM unnest(ARRAY['delivery_unknown','leased']) s")
        .execute(&app.db).await.unwrap();
    let maintenance = tokio::spawn(lkjmc_core::services::maintenance(app.clone()));
    // Expiry of the output proves the cleanup transaction committed.
    for _ in 0..100 {
        if !sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT FROM jobs WHERE result ? 'output')").fetch_one(&app.db).await.unwrap() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    maintenance.abort();
    let audit: Vec<String> = sqlx::query_scalar("SELECT detail->>'command' FROM audit WHERE action='server.console' ORDER BY 1")
        .fetch_all(&app.db).await.unwrap();
    let jobs: Vec<String> = sqlx::query_scalar("SELECT payload->>'line' FROM jobs WHERE kind='server.console' ORDER BY 1")
        .fetch_all(&app.db).await.unwrap();
    assert_eq!(audit, ["list", "seed"]);
    assert_eq!(jobs, ["leased", "list", "seed"]);
    assert!(!sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT FROM jobs WHERE result ? 'output')").fetch_one(&app.db).await.unwrap());
}
