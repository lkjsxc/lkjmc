async fn runtime_owner(app: &App) -> Actor {
    let owner=account(app,"Runtime owner",false).await;
    // The Paper cases all retain their start leases alongside an existing running server.
    sqlx::query("INSERT INTO trust_ranks(id,name,server_count,concurrent_servers,memory_mib,cpu_millis,storage_mib) VALUES(99,'Runtime test',20,20,131072,48000,1048576)").execute(&app.db).await.unwrap();
    sqlx::query("UPDATE accounts SET trust_rank=99 WHERE id=$1").bind(owner.id).execute(&app.db).await.unwrap();
    owner
}
fn runtime_catalog() -> Vec<lkjmc_core::server_runtime::Runtime> {
    serde_json::from_str(include_str!("../../../../ops/server-runtimes.lock.json")).unwrap()
}

async fn leased_runtime_job(app: &App, host: &str, job: Uuid, kind: &str) -> (Value, Value) {
    let (status, polled) = host_http(app, host, "/internal/v1/poll", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(polled["job"]["id"], json!(job));
    assert_eq!(polled["job"]["kind"], kind);
    let lease = &polled["job"]["lease_token"];
    let (status, context) =
        host_http(app, host, &format!("/internal/v1/jobs/{job}/context"), json!({"lease_token":lease})).await;
    assert_eq!(status, StatusCode::OK, "{context}");
    (lease.clone(), context["server"].clone())
}

#[sqlx::test(migrations = "../../migrations")]
async fn paper_versions_and_settings_survive_http_creation_and_first_start_dispatch(pool: PgPool) {
    let mut app = app(pool);
    Arc::make_mut(&mut app.config).development = false;
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ops/server-runtimes.lock.json");
    app.presets = Arc::new(lkjmc_core::presets::load(Some(&path)).unwrap());
    let owner = runtime_owner(&app).await;
    let neighbor = account(&app, "Other tenant", false).await;
    let (smp, _) = official(&app).await;
    let existing = [smp, custom_server(&app, owner.id).await, custom_server(&app, neighbor.id).await];
    let snapshot = || {
        sqlx::query_scalar::<_, Value>(
            "SELECT jsonb_build_object(
            'servers', (SELECT jsonb_agg(s ORDER BY id) FROM servers s WHERE id=ANY($1)),
            'worlds', (SELECT jsonb_agg(w ORDER BY id) FROM worlds w))",
        )
        .bind(&existing[..])
        .fetch_one(&app.db)
    };
    let before = snapshot().await.unwrap();

    let (status, catalog) = http(&app, &owner, "GET", "/api/v1/server-presets", json!({}), false).await;
    assert_eq!(status, StatusCode::OK);
    let create = |row: &Value| {
        json!({
            "request_id": Uuid::new_v4(),
            "command": {
                "type": "server_create", "name": format!("Paper {}", row["version"].as_str().unwrap()),
                "software": row["software"], "version": row["version"], "loader_version": row["loader_version"],
                "memory_mib": row["memory_mib"], "cpu_millis": row["cpu_millis"],
                "storage_mib": catalog["minimum_storage_mib"], "visibility": "private", "community": null
            }
        })
    };
    let preset = |reference: &str| {
        catalog["presets"].as_array().unwrap().iter().find(|row| row["runtime_ref"] == reference).unwrap()
    };
    for (key, value) in [
        ("loader_version", None),              // Omitted and null are both ambiguous.
        ("loader_version", Some(Value::Null)),
        ("loader_version", Some(json!("129"))), // A build of 26.2.
        ("software", Some(json!("folia"))),     // Same Minecraft version, different builds.
        ("version", Some(json!("1.20.1"))),     // Only Forge in this catalogue.
    ] {
        let mut request = create(preset("paper:1.21.11:130"));
        if let Some(value) = value {
            request["command"][key] = value;
        } else {
            request["command"].as_object_mut().unwrap().remove(key);
        }
        let (status, body) = http(&app, &owner, "POST", "/api/v1/commands", request, true).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["error"]["code"], "invalid_request");
    }
    let counts: (i64, i64) =
        sqlx::query_as("SELECT (SELECT count(*) FROM servers), (SELECT count(*) FROM jobs)")
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(counts, (existing.len() as i64, 0));

    // Dispatch and replay must use the stored selection even after a catalogue change.
    let mut restarted = app.clone();
    restarted.presets = Arc::default();
    let host = host_token(&app).await;
    let mut created = Vec::new();
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("../../../../tests/fixtures/paper_starts.json")).unwrap();
    for case in &cases {
        let reference = case["runtime_ref"].as_str().unwrap();
        let row = preset(reference);
        let expected = app.presets.iter().find(|p| p.reference() == reference).unwrap();
        let mut request = create(row);
        if case["settings_revision"] == 1 {
            request["command"]["settings"] = case["settings"].clone();
            request["command"]["settings"].as_object_mut().unwrap().remove("jvm_args");
        }
        let (status, body) = http(&app, &owner, "POST", "/api/v1/commands", request.clone(), true).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["request_id"], request["request_id"]);
        assert_eq!(body["result"]["state"], "queued");
        let server = id(&body["result"], "server_id");
        let job = id(&body["result"], "job_id");
        assert!(!existing.contains(&server));
        created.push((server, case));
        assert_eq!(http(&restarted, &owner, "POST", "/api/v1/commands", request, true).await, (status, body));

        let (lease, target) = leased_runtime_job(&restarted, &host, job, "server.create").await;
        assert_eq!(target["id"], json!(server));
        assert_eq!(target["owner"], json!(owner.id));
        assert_eq!(target["software"], row["software"]);
        assert_eq!(target["version"], row["version"]);
        assert_eq!(target["runtime"], json!(expected));
        assert_eq!(target["settings"], case["settings"]);
        assert_eq!(target["settings_revision"], case["settings_revision"]);
        assert_eq!(target["settings_applied_revision"], 0);
        assert_eq!(target["capabilities"]["proxy_join"], false);
        let (status, _) = host_http(
            &restarted,
            &host,
            &format!("/internal/v1/jobs/{job}/ack"),
            json!({
                "lease_token":lease, "state":"succeeded",
                "result":{"effect":"committed","observed":"stopped","capabilities":expected.capabilities()}
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    // Check all after the last create so it cannot replace an earlier selection.
    let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs").fetch_one(&app.db).await.unwrap();
    assert_eq!(jobs, cases.len() as i64);
    for (server, case) in created {
        let reference = case["runtime_ref"].as_str().unwrap();
        let row = preset(reference);
        let path = format!("/api/v1/servers/{server}?section=manage-overview");
        let (status, view) = http(&restarted, &owner, "GET", &path, json!({}), false).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(view["server"]["runtime_ref"], reference);
        assert_eq!(view["server"]["version"], row["version"]);
        assert_eq!(view["server"]["listing"]["loader_version"], row["loader_version"]);
        assert_eq!(
            http(&restarted, &neighbor, "GET", &path, json!({}), false).await.0,
            StatusCode::FORBIDDEN
        );

        // Stop at the first start lease. The agent test consumes the same cases.
        let request = json!({"request_id":Uuid::new_v4(),"command":{"type":"server_start","id":server}});
        let (status, body) = http(&restarted, &owner, "POST", "/api/v1/commands", request, true).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let job = id(&body["result"], "job_id");
        let (_, target) = leased_runtime_job(&restarted, &host, job, "server.start").await;
        assert_eq!(target["id"], json!(server));
        let expected = app.presets.iter().find(|p| p.reference() == reference).unwrap();
        assert_eq!(target["runtime"], json!(expected));
        assert_eq!(target["settings"], case["settings"]);
        assert_eq!(target["settings_revision"], case["settings_revision"]);
        assert_eq!(target["settings_applied_revision"], 0);
    }
    assert_eq!(snapshot().await.unwrap(), before);
}

#[sqlx::test(migrations = "../../migrations")]
async fn runtime_creation_freezes_exact_build_and_rejects_ambiguous_or_small_packs(pool: PgPool) {
    let mut app=app(pool);app.presets=Arc::new(runtime_catalog());
    let owner=runtime_owner(&app).await;
    let request=|kind:&str,version:&str,loader:Option<&str>,memory:i32| serde_json::from_value::<Command>(json!({"type":"server_create","name":"Runtime world","software":kind,"version":version,"loader_version":loader,"memory_mib":memory,"cpu_millis":6000,"storage_mib":16384,"visibility":"public","community":null})).unwrap();
    for command in [request("paper","1.21.11",None,4096),request("forge","1.20.1",Some("47.4.10"),4096)] {
        assert!(commands::execute(&app,&owner,Request{request_id:Uuid::new_v4(),command}).await.is_err());
    }
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM servers").fetch_one(&app.db).await.unwrap(),0);
    let made=run(&app,&owner,request("paper","1.21.11",Some("116"),4096)).await;
    let server=id(&made,"server_id");
    let descriptor:Value=sqlx::query_scalar("SELECT runtime FROM servers WHERE id=$1").bind(server).fetch_one(&app.db).await.unwrap();
    assert_eq!(descriptor["loader_version"],"116");
    assert_eq!(descriptor["java"],21);
    let (_,view)=http(&app,&owner,"GET","/api/v1/play",json!({}),false).await;
    assert!(!view.to_string().contains("fill-data.papermc.io"));
    let forge=run(&app,&owner,request("forge","1.20.1",Some("47.4.10"),12288)).await;
    let idle:i32=sqlx::query_scalar("SELECT idle_seconds FROM servers WHERE id=$1").bind(id(&forge,"server_id")).fetch_one(&app.db).await.unwrap();
    assert_eq!(idle,1800);
    let (status,catalog)=http(&app,&owner,"GET","/api/v1/server-presets",json!({}),false).await;
    assert_eq!(status,StatusCode::OK);
    assert!(catalog["presets"].as_array().unwrap().iter().any(|p|p["runtime_ref"]=="paper:1.21.11:116"));
    assert!(!catalog.to_string().contains("installer.jar"));
    for preset in catalog["presets"].as_array().unwrap() {
        assert_eq!(preset["capabilities"]["bedrock"], preset["capabilities"]["proxy_join"]);
        assert_eq!(preset["listing"]["bedrock"], preset["capabilities"]["proxy_join"]);
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn direct_ingress_scopes_credentials_deduplicates_wakes_and_reports_startup_failure(pool: PgPool) {
    let app=app(pool);let owner=runtime_owner(&app).await;
    let server=custom_server(&app,owner.id).await;
    let runtime=runtime_catalog().into_iter().find(|r|r.software=="forge").unwrap();
    sqlx::query("UPDATE servers SET software='forge',version='1.20.1',runtime=$2,capabilities=$3,desired='stopped',observed='stopped',memory_mib=12288,cpu_millis=6000 WHERE id=$1")
        .bind(server).bind(serde_json::to_value(&runtime).unwrap()).bind(runtime.capabilities()).execute(&app.db).await.unwrap();
    let token=auth::random_token();
    sqlx::query("INSERT INTO service_credentials(id,name,token_hash,role,server_id) VALUES($1,'direct-test',$2,'direct',$3)").bind(Uuid::new_v4()).bind(auth::hash(&token)).bind(server).execute(&app.db).await.unwrap();
    let path=format!("/internal/v1/direct/{server}");
    let status=json!({"public_address":"pack.example:25593","wake":false});
    let login=json!({"public_address":"pack.example:25593","wake":true});
    let (code,view)=host_http(&app,&token,&path,status.clone()).await;
    assert_eq!(code,StatusCode::OK,"{view}");assert_eq!(view["state"],"sleeping");
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM jobs").fetch_one(&app.db).await.unwrap(),0);
    let (a,b)=tokio::join!(host_http(&app,&token,&path,login.clone()),host_http(&app,&token,&path,login.clone()));
    assert_eq!(a.0,StatusCode::OK,"{}",a.1);assert_eq!(b.0,StatusCode::OK,"{}",b.1);
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM jobs WHERE kind='server.start'").fetch_one(&app.db).await.unwrap(),1);
    sqlx::query("UPDATE jobs SET state='leased',lease_until=now()+interval '90 seconds',created_at=now()-interval '5 minutes' WHERE server_id=$1").bind(server).execute(&app.db).await.unwrap();
    sqlx::query("UPDATE servers SET maintenance=true,observed='starting' WHERE id=$1").bind(server).execute(&app.db).await.unwrap();
    let (_,view)=host_http(&app,&token,&path,status.clone()).await;
    assert_eq!(view["state"],"starting");assert_eq!(view["ready"],false);assert_eq!(view["startup_timeout_seconds"],600);
    sqlx::query("UPDATE jobs SET state='succeeded' WHERE server_id=$1").bind(server).execute(&app.db).await.unwrap();
    sqlx::query("UPDATE servers SET maintenance=false,observed='running',address='10.203.62.100:25565',last_observed_at=now() WHERE id=$1").bind(server).execute(&app.db).await.unwrap();
    let (_,view)=host_http(&app,&token,&path,status.clone()).await;
    assert_eq!(view["ready"],true);assert_eq!(view["backend"],"10.203.62.100:25565");
    sqlx::query("UPDATE servers SET observed='stopped',desired='stopped',error='{}' WHERE id=$1").bind(server).execute(&app.db).await.unwrap();
    let (_,view)=host_http(&app,&token,&path,login.clone()).await;
    assert_eq!(view["state"],"error");assert!(view["backend"].is_null());
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM jobs").fetch_one(&app.db).await.unwrap(),1);
    sqlx::query("UPDATE servers SET visibility='private',error=NULL WHERE id=$1").bind(server).execute(&app.db).await.unwrap();
    let (_,view)=host_http(&app,&token,&path,login).await;assert_eq!(view["state"],"unavailable");
    assert_eq!(host_http(&app,&token,&format!("/internal/v1/direct/{}",Uuid::new_v4()),status).await.0,StatusCode::FORBIDDEN);
    assert_eq!(host_http(&app,&token,"/internal/v1/observations",json!({"server_id":server,"observed":"running"})).await.0,StatusCode::FORBIDDEN);
}

#[sqlx::test(migrations = "../../migrations")]
async fn runtime_start_rollback_is_terminal_and_clears_capacity_reservation(pool: PgPool) {
    let app=app(pool);let owner=runtime_owner(&app).await;
    let server=custom_server(&app,owner.id).await;
    sqlx::query("UPDATE servers SET desired='stopped',observed='stopped' WHERE id=$1").bind(server).execute(&app.db).await.unwrap();
    let submitted=run(&app,&owner,Command::ServerStart{id:server}).await;
    let token=host_token(&app).await;
    let (_,polled)=host_http(&app,&token,"/internal/v1/poll",json!({})).await;
    let job=&polled["job"];assert_eq!(job["id"],submitted["job_id"]);
    let (code,_)=host_http(&app,&token,&format!("/internal/v1/jobs/{}/context",id(job,"id")),json!({"lease_token":job["lease_token"]})).await;
    assert_eq!(code,StatusCode::OK);
    let (code,result)=host_http(&app,&token,&format!("/internal/v1/jobs/{}/ack",id(job,"id")),json!({"lease_token":job["lease_token"],"state":"failed","result":{"effect":"rolled_back","observed":"stopped"}})).await;
    assert_eq!(code,StatusCode::OK,"{result}");
    let state:Value=sqlx::query_scalar("SELECT jsonb_build_object('desired',desired,'observed',observed,'maintenance',maintenance,'error',error) FROM servers WHERE id=$1").bind(server).fetch_one(&app.db).await.unwrap();
    assert_eq!(state["desired"],"stopped");assert_eq!(state["observed"],"stopped");assert_eq!(state["maintenance"],false);assert!(state["error"].is_string());
    run(&app,&owner,Command::ServerStart{id:server}).await;
}

#[sqlx::test(migrations = "../../migrations")]
async fn waiting_create_reason_reaches_hosting_overview_only(pool: PgPool) {
    let app = app(pool);
    let owner = runtime_owner(&app).await;
    let request = serde_json::from_value::<Command>(json!({
        "type":"server_create","name":"Waiting world","software":"custom","version":"1.21.11",
        "memory_mib":4096,"cpu_millis":2000,"storage_mib":16384,"visibility":"public","community":null
    })).unwrap();
    let made = run(&app,&owner,request).await;
    let server = id(&made,"server_id");
    let token = host_token(&app).await;
    let (_,polled) = host_http(&app,&token,"/internal/v1/poll",json!({})).await;
    let job = &polled["job"];
    assert_eq!(job["id"], made["job_id"]);
    let reason = json!({"id":"hosting.wait.create.pool_reserve","params":{}});
    let (code,result) = host_http(&app,&token,&format!("/internal/v1/jobs/{}/ack",id(job,"id")),json!({
        "lease_token":job["lease_token"],"state":"waiting","progress":{"message":reason.to_string()},"result":{}
    })).await;
    assert_eq!(code,StatusCode::OK,"{result}");
    let (code,hosting) = http(&app,&owner,"GET",&format!("/api/v1/servers/{server}?section=manage-overview"),json!({}),false).await;
    assert_eq!(code,StatusCode::OK);
    let operation = &hosting["server"]["active_operation"];
    assert_eq!(operation["state"],"waiting");
    assert_eq!(operation["progress"]["message"],reason);
    assert!(operation["created_at"].is_string());
    let visitor = account(&app,"Public visitor",false).await;
    let (code,public) = http(&app,&visitor,"GET",&format!("/api/v1/servers/{server}?section=overview"),json!({}),false).await;
    assert_eq!(code,StatusCode::OK);
    assert!(public["server"]["active_operation"]["progress"]["message"].is_null());
}

#[sqlx::test(migrations = "../../migrations")]
async fn imports_bind_exact_runtime_and_publish_resumable_byte_progress(pool: PgPool) {
    let app = app(pool);
    let admin = account(&app, "Import administrator", true).await;
    let owner = runtime_owner(&app).await;
    let server = custom_server(&app, owner.id).await;
    let runtime = runtime_catalog().into_iter().find(|r|r.software == "paper" && r.loader_version.as_deref() == Some("116")).unwrap();
    sqlx::query("UPDATE servers SET runtime=$2,capabilities=$3,software=$4,version=$5,desired='stopped',observed='stopped',last_observed_at=now() WHERE id=$1")
        .bind(server).bind(json!(runtime)).bind(runtime.capabilities()).bind(&runtime.software).bind(&runtime.version).execute(&app.db).await.unwrap();
    let command = |reference:String| Command::ServerImport {id:server,bundle:Uuid::new_v4(),manifest_sha256:"a".repeat(64),runtime_ref:reference};
    assert!(commands::execute(&app,&admin,Request{request_id:Uuid::new_v4(),command:command("paper:1.21.11:130".into())}).await.is_err());
    assert!(commands::execute(&app,&owner,Request{request_id:Uuid::new_v4(),command:command(runtime.reference())}).await.is_err());
    let submitted = run(&app,&admin,command(runtime.reference())).await;
    let token = host_token(&app).await;
    let (_,polled) = host_http(&app,&token,"/internal/v1/poll",json!({})).await;
    let job = &polled["job"];
    assert_eq!(job["id"], submitted["job_id"]);
    let path = format!("/internal/v1/jobs/{}/ack", id(job,"id"));
    let progress = json!({"phase":"receiving","bytes_done":8589934592_u64,"bytes_total":59055800320_u64,"percent":14});
    for progress in [progress.clone(),json!({})] {
        let (status,body) = host_http(&app,&token,&path,json!({"lease_token":job["lease_token"],"state":"leased","progress":progress,"result":{}})).await;
        assert_eq!(status,StatusCode::OK,"{body}");
    }
    let (_,view) = http(&app,&owner,"GET",&format!("/api/v1/servers/{server}?section=manage-overview"),json!({}),false).await;
    assert_eq!(view["server"]["runtime_ref"],runtime.reference());
    assert_eq!(view["server"]["active_operation"]["progress"],progress);
    assert_eq!(view["server"]["listing"]["loader_version"],"116");
    let (_,report) = http(&app,&owner,"GET",&format!("/api/v1/servers/{server}/import-report"),json!({}),false).await;
    assert_eq!(report["runtime_ref"],runtime.reference());
    assert_eq!(report["job_id"],submitted["job_id"]);
}

#[sqlx::test(migrations = "../../migrations")]
async fn whitelisted_direct_import_preserves_native_gate_without_widening_visibility(pool: PgPool) {
    let app = app(pool);
    let admin = account(&app,"Native whitelist import",true).await;
    let runtime = runtime_catalog().into_iter().find(|r|r.software == "forge").unwrap();
    let host = host_token(&app).await;
    for visibility in ["public","private"] {
        let server = custom_server(&app,admin.id).await;
        sqlx::query("UPDATE servers SET runtime=$2,capabilities=$3,software='forge',version='1.20.1',desired='stopped',observed='stopped',visibility=$4 WHERE id=$1")
            .bind(server).bind(json!(runtime)).bind(runtime.capabilities()).bind(visibility).execute(&app.db).await.unwrap();
        let queued = run(&app,&admin,Command::ServerImport{id:server,bundle:Uuid::new_v4(),manifest_sha256:"a".repeat(64),runtime_ref:runtime.reference()}).await;
        let (_,leased) = host_http(&app,&host,"/internal/v1/poll",json!({})).await;
        let job=&leased["job"];
        assert_eq!(job["id"],queued["job_id"]);
        let result=json!({"effect":"committed","verified":true,"game_stopped":true,"observed":"stopped","manifest_sha256":"a".repeat(64),"runtime_ref":runtime.reference(),"file_count":1,"bytes":100,"worlds":[{"path":"world/level.dat","data_version":3465,"sha256":"b".repeat(64)}],"properties":{"white-list":"true"},"overrides":[],"settings":{"properties":{"white-list":"true"},"configs":{},"jvm_args":["-Xms256M","-Xmx512M"]},"identities":[]});
        let (status,body)=host_http(&app,&host,&format!("/internal/v1/jobs/{}/ack",id(job,"id")),json!({"lease_token":job["lease_token"],"state":"succeeded","result":result})).await;
        assert_eq!(status,StatusCode::OK,"{body}");
        let stored:String=sqlx::query_scalar("SELECT visibility FROM servers WHERE id=$1").bind(server).fetch_one(&app.db).await.unwrap();
        assert_eq!(stored,visibility);
        let token=auth::random_token();
        sqlx::query("INSERT INTO service_credentials(id,name,token_hash,role,server_id) VALUES($1,$2,$3,'direct',$4)").bind(Uuid::new_v4()).bind(format!("direct-{visibility}")).bind(auth::hash(&token)).bind(server).execute(&app.db).await.unwrap();
        let (_,route)=host_http(&app,&token,&format!("/internal/v1/direct/{server}"),json!({"public_address":format!("{visibility}.example.test:25592"),"wake":false})).await;
        assert_eq!(route["state"],if visibility=="public" {"sleeping"} else {"unavailable"});
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn runtime_metadata_publishes_exact_pack_version_in_the_common_listing(pool: PgPool) {
    let app=app(pool);
    let owner=account(&app,"Pack owner",false).await;
    let server=custom_server(&app,owner.id).await;
    run(&app,&owner,Command::ServerRuntimeMetadata{id:server,description:"Machines and gardens".into(),category:"modded".into(),modpack:Some(lkjmc_core::server_runtime::Modpack{name:"Community Create".into(),version:"6.0.10".into(),url:Some("https://example.test/pack".into())}),idle_seconds:1800}).await;
    let (_,view)=http(&app,&owner,"GET",&format!("/api/v1/servers/{server}"),json!({}),false).await;
    assert_eq!(view["server"]["listing"]["modpack"],json!({"name":"Community Create","version":"6.0.10","link":"https://example.test/pack"}));
    assert_eq!(view["server"]["listing"]["category"],"modded");
    let idle:i32=sqlx::query_scalar("SELECT idle_seconds FROM servers WHERE id=$1").bind(server).fetch_one(&app.db).await.unwrap();
    assert_eq!(idle,1800);
}

#[sqlx::test(migrations = "../../migrations")]
async fn committed_deletion_releases_direct_endpoint_and_rejects_old_credential(pool: PgPool) {
    let app = app(pool);
    let owner = runtime_owner(&app).await;
    let runtime = runtime_catalog().into_iter().find(|r| r.software == "forge").unwrap();
    let mut servers = Vec::new();
    for name in ["old-direct", "replacement-direct"] {
        let server = custom_server(&app, owner.id).await;
        sqlx::query("UPDATE servers SET runtime=$2,capabilities=$3,observed='stopped',desired='stopped' WHERE id=$1")
            .bind(server).bind(json!(runtime)).bind(runtime.capabilities()).execute(&app.db).await.unwrap();
        let token = auth::random_token();
        sqlx::query("INSERT INTO service_credentials(id,name,token_hash,role,server_id) VALUES($1,$2,$3,'direct',$4)")
            .bind(Uuid::new_v4()).bind(name).bind(auth::hash(&token)).bind(server).execute(&app.db).await.unwrap();
        servers.push((server, token));
    }
    let (old, old_token) = &servers[0];
    let (replacement, replacement_token) = &servers[1];
    let registration = json!({"public_address":"reusable.example:25593","wake":false});
    let old_path = format!("/internal/v1/direct/{old}");
    assert_eq!(host_http(&app, old_token, &old_path, registration.clone()).await.0, StatusCode::OK);
    let queued = run(&app, &owner, Command::ServerDelete {id:*old,skip_backup:true}).await;
    let reserved: Value = sqlx::query_scalar("SELECT capabilities FROM servers WHERE id=$1")
        .bind(old).fetch_one(&app.db).await.unwrap();
    assert_eq!(reserved["direct_address"], registration["public_address"]);
    let host = host_token(&app).await;
    let (_, leased) = host_http(&app, &host, "/internal/v1/poll", json!({})).await;
    let job = &leased["job"];
    assert_eq!(job["id"], queued["job_id"]);
    let (code, body) = host_http(&app, &host, &format!("/internal/v1/jobs/{}/ack",id(job,"id")),
        json!({"lease_token":job["lease_token"],"state":"succeeded","result":{"effect":"committed","server_id":old,"deleted":true,"observed":"stopped"}})).await;
    assert_eq!(code, StatusCode::OK, "{body}");
    let capabilities: Value = sqlx::query_scalar("SELECT capabilities FROM servers WHERE id=$1")
        .bind(old).fetch_one(&app.db).await.unwrap();
    assert!(capabilities.get("direct_address").is_none());
    // The retained credential cannot reacquire either the old endpoint or a new one.
    for wake in [false, true] {
        let (code, body) = host_http(&app, old_token, &old_path,
            json!({"public_address":"reusable.example:25593","wake":wake})).await;
        assert_eq!(code, StatusCode::FORBIDDEN, "{body}");
    }
    assert_eq!(host_http(&app, old_token, &old_path,
        json!({"public_address":"another.example:25593","wake":false})).await.0, StatusCode::FORBIDDEN);
    let (code, body) = host_http(&app, replacement_token, &format!("/internal/v1/direct/{replacement}"), registration).await;
    assert_eq!(code, StatusCode::OK, "{body}");
}
