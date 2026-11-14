#[sqlx::test(migrations = "../../migrations")]
async fn duplicate_import_identities_settle_once_per_source_and_normalized_uuid(pool: PgPool) {
    let app = app(pool);
    let admin = account(&app, "Importer", true).await;
    let known = account(&app, "Known", false).await;
    let native = Uuid::new_v4();
    let unknown = Uuid::new_v4();
    sqlx::query("UPDATE profiles SET native_uuid=$2 WHERE account_id=$1")
        .bind(known.id)
        .bind(native)
        .execute(&app.db)
        .await
        .unwrap();
    let server = custom_server(&app, admin.id).await;
    sqlx::query("UPDATE servers SET desired='stopped',observed='stopped' WHERE id=$1")
        .bind(server)
        .execute(&app.db)
        .await
        .unwrap();
    let queued = run(
        &app,
        &admin,
        Command::ServerImport {
            id: server,
            bundle: Uuid::new_v4(),
            manifest_sha256: "a".repeat(64),
            runtime_ref: "runtime:fixture".into(),
        },
    )
    .await;
    let token = host_token(&app).await;
    let (_, leased) = host_http(&app, &token, "/internal/v1/poll", json!({})).await;
    let job = &leased["job"];
    assert_eq!(job["id"], queued["job_id"]);
    let mut entries = Vec::new();
    // Same UUID in different sources is a separate reservation; alternate UUID
    // spellings and different display names within one source are duplicates.
    for source in ["whitelist.json", "ops.json", "banned-players.json"] {
        for uuid in [native, unknown] {
            entries.push(json!({"source":source,"uuid":uuid,"name":"First"}));
            entries.push(json!({"source":source,"uuid":uuid.simple().to_string().to_uppercase(),"name":"Duplicate"}));
        }
    }
    let result = json!({"effect":"committed","verified":true,"game_stopped":true,"observed":"stopped",
        "manifest_sha256":"a".repeat(64),"runtime_ref":"runtime:fixture","file_count":4,"bytes":100,
        "worlds":[{"path":"world/level.dat","data_version":4189,"sha256":"b".repeat(64)}],
        "properties":{},"identities":entries});
    let route = format!("/internal/v1/jobs/{}/ack", id(job, "id"));
    let ack = json!({"lease_token":job["lease_token"],"state":"succeeded","result":result});
    for _ in 0..2 {
        let (status, body) = host_http(&app, &token, &route, ack.clone()).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let stored: Value = sqlx::query_scalar("SELECT to_jsonb(s) FROM servers s WHERE id=$1")
        .bind(server)
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(stored["import_state"], "verified");
    assert_eq!(stored["maintenance"], false);
    let rows = sqlx::query(
        "SELECT native_uuid,status,display_name FROM server_import_identities WHERE server_id=$1",
    )
    .bind(server)
    .fetch_all(&app.db)
    .await
    .unwrap();
    assert_eq!(rows.len(), 6);
    for row in rows {
        assert_eq!(row.get::<String, _>("display_name"), "First");
        assert_eq!(
            row.get::<String, _>("status"),
            if row.get::<Uuid, _>("native_uuid") == native {
                "mapped"
            } else {
                "pending"
            }
        );
    }
    let role: String =
        sqlx::query_scalar("SELECT role FROM server_members WHERE server_id=$1 AND account_id=$2")
            .bind(server)
            .bind(known.id)
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(role, "operator");
    // First login resolves every source reservation once, with no PK conflict.
    let (status, connected) = internal(&app,"proxy",None,"/internal/v1/game/connect",
        json!({"issuer":"java","subject":unknown,"native_uuid":unknown,"session_id":Uuid::new_v4(),"display_name":"Later"})).await;
    assert_eq!(status, StatusCode::OK);
    let role: String =
        sqlx::query_scalar("SELECT role FROM server_members WHERE server_id=$1 AND account_id=$2")
            .bind(server)
            .bind(id(&connected, "account_id"))
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(role, "operator");
}

#[sqlx::test(migrations = "../../migrations")]
async fn effect_free_import_failure_releases_only_its_pending_barrier(pool: PgPool) {
    let app = app(pool);
    let owner = account(&app, "Owner", false).await;
    let replacement = account(&app, "Replacement admin", true).await;
    let token = host_token(&app).await;
    for banned in [false, true] {
        let admin = account(&app, "Importer", true).await;
        let server = custom_server(&app, owner.id).await;
        sqlx::query("UPDATE servers SET desired='stopped',observed='stopped' WHERE id=$1")
            .bind(server)
            .execute(&app.db)
            .await
            .unwrap();
        let command = Command::ServerImport {
            id: server,
            bundle: Uuid::new_v4(),
            manifest_sha256: "a".repeat(64),
            runtime_ref: "runtime:original".into(),
        };
        let queued = run(&app, &admin, command.clone()).await;
        sqlx::query("UPDATE accounts SET administrator=$2,banned_until=CASE WHEN $3 THEN now()+interval '1 day' END WHERE id=$1")
            .bind(admin.id).bind(banned).bind(banned).execute(&app.db).await.unwrap();
        let (_, leased) = host_http(&app, &token, "/internal/v1/poll", json!({})).await;
        let job = &leased["job"];
        assert_eq!(job["id"], queued["job_id"]);
        let (_, context) = host_http(
            &app,
            &token,
            &format!("/internal/v1/jobs/{}/context", id(job, "id")),
            json!({"lease_token":job["lease_token"]}),
        )
        .await;
        assert!(!context["rejected"].is_null());
        assert_eq!(context["effect"], "none");
        let route = format!("/internal/v1/jobs/{}/ack", id(job, "id"));
        // An uncertain failure cannot release either the DB or maintenance barrier.
        for result in [json!({}), json!({"effect":"uncertain"})] {
            assert_ne!(
                host_http(
                    &app,
                    &token,
                    &route,
                    json!({"lease_token":job["lease_token"],"state":"failed","result":result})
                )
                .await
                .0,
                StatusCode::OK
            );
        }
        let pending: Value = sqlx::query_scalar("SELECT to_jsonb(s) FROM servers s WHERE id=$1")
            .bind(server)
            .fetch_one(&app.db)
            .await
            .unwrap();
        assert_eq!(pending["import_state"], "pending");
        assert_eq!(pending["maintenance"], true);
        assert_eq!(pending["maintenance_job_id"], job["id"]);
        let ack =
            json!({"lease_token":job["lease_token"],"state":"failed","result":{"effect":"none"}});
        assert_eq!(
            host_http(&app, &token, &route, ack.clone()).await.0,
            StatusCode::OK
        );
        let cleared: Value = sqlx::query_scalar("SELECT to_jsonb(s) FROM servers s WHERE id=$1")
            .bind(server)
            .fetch_one(&app.db)
            .await
            .unwrap();
        for field in [
            "import_state",
            "import_job_id",
            "import_runtime_ref",
            "maintenance_job_id",
        ] {
            assert!(cleared[field].is_null(), "{field}");
        }
        assert_eq!(cleared["maintenance"], false);
        assert_eq!(cleared["observed"], "stopped");
        // A replacement import is accepted, and a late duplicate failure cannot clear it.
        let next = run(&app, &replacement, command).await;
        assert_eq!(host_http(&app, &token, &route, ack).await.0, StatusCode::OK);
        let pending: Value = sqlx::query_scalar("SELECT to_jsonb(s) FROM servers s WHERE id=$1")
            .bind(server)
            .fetch_one(&app.db)
            .await
            .unwrap();
        assert_eq!(pending["import_state"], "pending");
        assert_eq!(pending["import_job_id"], next["job_id"]);
        assert_eq!(pending["maintenance"], true);
        // Finish this effect-free fixture job so the next loop polls its own import.
        let (_, leased) = host_http(&app, &token, "/internal/v1/poll", json!({})).await;
        let next_job = &leased["job"];
        assert_eq!(next_job["id"], next["job_id"]);
        assert_eq!(host_http(&app, &token,
            &format!("/internal/v1/jobs/{}/ack", id(next_job, "id")),
            json!({"lease_token":next_job["lease_token"],"state":"failed","result":{"effect":"none"}})).await.0,
            StatusCode::OK);
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn authorized_import_keeps_its_barrier_and_can_recover_after_admin_revocation(pool: PgPool) {
    let app = app(pool);
    let admin = account(&app, "Importer", true).await;
    let server = custom_server(&app, admin.id).await;
    sqlx::query("UPDATE servers SET desired='stopped',observed='stopped' WHERE id=$1")
        .bind(server)
        .execute(&app.db)
        .await
        .unwrap();
    let queued = run(
        &app,
        &admin,
        Command::ServerImport {
            id: server,
            bundle: Uuid::new_v4(),
            manifest_sha256: "a".repeat(64),
            runtime_ref: "runtime:original".into(),
        },
    )
    .await;
    let token = host_token(&app).await;
    let (_, leased) = host_http(&app, &token, "/internal/v1/poll", json!({})).await;
    let job = &leased["job"];
    assert_eq!(job["id"], queued["job_id"]);
    let route = format!("/internal/v1/jobs/{}/context", id(job, "id"));
    let lease = json!({"lease_token":job["lease_token"]});
    let (status, context) = host_http(&app, &token, &route, lease.clone()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(context["rejected"].is_null());
    // The observer sees a booted import VM as starting after an interruption.
    // Durable authorization must still return the matching pending import.
    sqlx::query("UPDATE servers SET observed='starting' WHERE id=$1")
        .bind(server).execute(&app.db).await.unwrap();
    sqlx::query(
        "UPDATE accounts SET administrator=false,banned_until=now()+interval '1 day' WHERE id=$1",
    )
    .bind(admin.id)
    .execute(&app.db)
    .await
    .unwrap();
    let (status, context) = host_http(&app, &token, &route, lease).await;
    assert_eq!(status, StatusCode::OK);
    assert!(context["rejected"].is_null());
    assert_eq!(context["server"]["import_state"], "pending");
    assert_eq!(context["server"]["maintenance"], true);
    assert_eq!(host_http(&app, &token,
        &format!("/internal/v1/jobs/{}/ack", id(job, "id")),
        json!({"lease_token":job["lease_token"],"state":"waiting","result":{"effect":"uncertain"}})).await.0,
        StatusCode::OK);
    let pending: Value = sqlx::query_scalar("SELECT to_jsonb(s) FROM servers s WHERE id=$1")
        .bind(server)
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(pending["import_state"], "pending");
    assert_eq!(pending["maintenance_job_id"], job["id"]);
    assert_eq!(pending["maintenance"], true);
}

#[sqlx::test(migrations = "../../migrations")]
async fn import_is_admin_only_stays_stopped_and_reports_known_pending_and_floodgate(pool: PgPool) {
    let app = app(pool);
    let admin = account(&app, "Importer", true).await;
    let owner = account(&app, "Owner", false).await;
    let known = account(&app, "Known operator", false).await;
    let bedrock = account(&app, "Bedrock", false).await;
    let native = Uuid::new_v4();
    let floodgate = Uuid::from_u128(2533274790395901);
    let unknown = Uuid::new_v4();
    for (account, native) in [(known.id, native), (bedrock.id, floodgate)] {
        sqlx::query("UPDATE profiles SET native_uuid=$2 WHERE account_id=$1")
            .bind(account)
            .bind(native)
            .execute(&app.db)
            .await
            .unwrap();
    }
    let server = custom_server(&app, owner.id).await;
    sqlx::query("UPDATE servers SET desired='stopped',observed='stopped' WHERE id=$1")
        .bind(server)
        .execute(&app.db)
        .await
        .unwrap();
    let command = Command::ServerImport {
        id: server,
        bundle: Uuid::new_v4(),
        manifest_sha256: "a".repeat(64),
        runtime_ref: "runtime:original".into(),
    };
    assert!(
        commands::execute(
            &app,
            &owner,
            Request {
                request_id: Uuid::new_v4(),
                command: command.clone()
            }
        )
        .await
        .is_err()
    );
    let queued = run(&app, &admin, command).await;
    assert!(
        commands::execute(
            &app,
            &owner,
            Request {
                request_id: Uuid::new_v4(),
                command: Command::ServerStart { id: server }
            }
        )
        .await
        .is_err()
    );
    assert!(
        sqlx::query("UPDATE servers SET desired='running' WHERE id=$1")
            .bind(server)
            .execute(&app.db)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("UPDATE servers SET storage_mib=storage_mib+1024 WHERE id=$1")
            .bind(server)
            .execute(&app.db)
            .await
            .is_err()
    );
    let token = host_token(&app).await;
    let (_, leased) = host_http(&app, &token, "/internal/v1/poll", json!({})).await;
    let job = &leased["job"];
    assert_eq!(job["id"], queued["job_id"]);
    let context = format!("/internal/v1/jobs/{}/context", id(job, "id"));
    let (_, context) = host_http(
        &app,
        &token,
        &context,
        json!({"lease_token":job["lease_token"]}),
    )
    .await;
    assert!(context["rejected"].is_null());
    let route = format!("/internal/v1/jobs/{}/ack", id(job, "id"));
    let result = json!({"effect":"committed","verified":true,"game_stopped":true,"observed":"stopped","manifest_sha256":"a".repeat(64),"runtime_ref":"runtime:original","file_count":10,"bytes":100,"worlds":[{"path":"world/level.dat","data_version":4189,"sha256":"b".repeat(64)}],"properties":{"white-list":"true"},"identities":[{"source":"ops.json","uuid":native,"name":"Known"},{"source":"whitelist.json","uuid":floodgate,"name":".Bedrock"},{"source":"whitelist.json","uuid":unknown,"name":"Unknown"}]});
    let mut corrupt = result.clone();
    corrupt["manifest_sha256"] = json!("c".repeat(64));
    assert_ne!(
        host_http(
            &app,
            &token,
            &route,
            json!({"lease_token":job["lease_token"],"state":"succeeded","result":corrupt})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        host_http(
            &app,
            &token,
            &route,
            json!({"lease_token":job["lease_token"],"state":"succeeded","result":result})
        )
        .await
        .0,
        StatusCode::OK
    );
    // Same acknowledgement is idempotent; no duplicate grants or reservations.
    assert_eq!(
        host_http(
            &app,
            &token,
            &route,
            json!({"lease_token":job["lease_token"],"state":"succeeded","result":result})
        )
        .await
        .0,
        StatusCode::OK
    );
    let stored: Value = sqlx::query_scalar("SELECT to_jsonb(s) FROM servers s WHERE id=$1")
        .bind(server)
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(stored["import_state"], "verified");
    assert_eq!(stored["desired"], "stopped");
    assert_eq!(stored["visibility"], "invite");
    assert_eq!(stored["maintenance"], false);
    let (_, report) = http(
        &app,
        &admin,
        "GET",
        &format!("/api/v1/servers/{server}/import-report"),
        json!({}),
        false,
    )
    .await;
    let rows = report["identities"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert!(
        rows.iter()
            .any(|r| r["native_uuid"] == json!(unknown) && r["status"] == "pending")
    );
    assert!(rows.iter().any(|r| r["native_uuid"] == json!(floodgate)
        && r["account_id"] == json!(bedrock.id)
        && r["issuer"] == "bedrock"
        && r["subject"] == "2533274790395901"));
    let role: String =
        sqlx::query_scalar("SELECT role FROM server_members WHERE server_id=$1 AND account_id=$2")
            .bind(server)
            .bind(known.id)
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(role, "operator");
    let (status,connected)=internal(&app,"proxy",None,"/internal/v1/game/connect",json!({"issuer":"java","subject":unknown,"native_uuid":unknown,"session_id":Uuid::new_v4(),"display_name":"Later"})).await;
    assert_eq!(status, StatusCode::OK);
    let later = id(&connected, "account_id");
    let role: String =
        sqlx::query_scalar("SELECT role FROM server_members WHERE server_id=$1 AND account_id=$2")
            .bind(server)
            .bind(later)
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(role, "guest");
}

#[sqlx::test(migrations = "../../migrations")]
async fn owner_allowances_are_independent_enforce_storage_vm_and_backup_budgets(pool: PgPool) {
    let app = app(pool);
    let admin = account(&app, "Admin", true).await;
    let owner = account(&app, "SMP", false).await;
    let other = account(&app, "Other owner", false).await;
    let grant = |target, count, storage, backup| Command::HostingAllowance {
        target,
        server_count: count,
        concurrent_servers: 1,
        memory_mib: 8192,
        cpu_millis: 4000,
        storage_mib: storage,
        backup_mib: backup,
    };
    assert!(
        commands::execute(
            &app,
            &owner,
            Request {
                request_id: Uuid::new_v4(),
                command: grant(owner.id, 1, 81920, 131072)
            }
        )
        .await
        .is_err()
    );
    run(&app, &admin, grant(owner.id, 1, 81920, 131072)).await;
    run(&app, &admin, grant(other.id, 2, 98304, 196608)).await;
    let create = |size| Command::ServerCreate {
        name: "Imported SMP".into(),
        software: "custom".into(),
        version: "old".into(),
        loader_version: None,
        memory_mib: 4096,
        cpu_millis: 2000,
        storage_mib: size,
        visibility: "private".into(),
        community: None,
    };
    assert!(
        commands::execute(
            &app,
            &owner,
            Request {
                request_id: Uuid::new_v4(),
                command: create(81921)
            }
        )
        .await
        .is_err()
    );
    let created = run(&app, &owner, create(81920)).await;
    assert!(
        commands::execute(
            &app,
            &owner,
            Request {
                request_id: Uuid::new_v4(),
                command: create(16384)
            }
        )
        .await
        .is_err()
    );
    // Separate owner can still allocate their own disk and VM allowance.
    run(&app, &other, create(81920)).await;
    let quota = lkjmc_core::hosting_projection::for_account(&app, owner.id)
        .await
        .unwrap();
    assert_eq!(quota["limits"]["backup_mib"], 131072);
    assert_eq!(quota["remaining"]["server_count"], 0);
    let other_quota = lkjmc_core::hosting_projection::for_account(&app, other.id)
        .await
        .unwrap();
    assert_eq!(other_quota["limits"]["backup_mib"], 196608);
    assert_eq!(other_quota["remaining"]["server_count"], 1);
    assert!(
        commands::execute(
            &app,
            &admin,
            Request {
                request_id: Uuid::new_v4(),
                command: grant(owner.id, 1, 32768, 131072)
            }
        )
        .await
        .is_err()
    );
    let token = host_token(&app).await;
    let (_, leased) = host_http(&app, &token, "/internal/v1/poll", json!({})).await;
    let job = &leased["job"];
    assert_eq!(job["id"], created["job_id"]);
    let (_, context) = host_http(
        &app,
        &token,
        &format!("/internal/v1/jobs/{}/context", id(job, "id")),
        json!({"lease_token":job["lease_token"]}),
    )
    .await;
    assert_eq!(context["server"]["backup_limit_mib"], 131072);
}

#[sqlx::test(migrations = "../../migrations")]
async fn imported_linked_identities_remain_reported_without_unusable_native_op_grants(
    pool: PgPool,
) {
    let app = app(pool);
    let admin = account(&app, "Admin", true).await;
    let owner = account(&app, "Owner", false).await;
    let linked = account(&app, "Linked", false).await;
    let original = Uuid::new_v4();
    let current = Uuid::new_v4();
    sqlx::query("UPDATE profiles SET native_uuid=$2 WHERE account_id=$1")
        .bind(linked.id)
        .bind(current)
        .execute(&app.db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO identities(issuer,subject,account_id,display_name) VALUES('java',$1,$2,'old Java name')").bind(original.to_string()).bind(linked.id).execute(&app.db).await.unwrap();
    let server = custom_server(&app, owner.id).await;
    sqlx::query("UPDATE servers SET desired='stopped',observed='stopped' WHERE id=$1")
        .bind(server)
        .execute(&app.db)
        .await
        .unwrap();
    let queued = run(
        &app,
        &admin,
        Command::ServerImport {
            id: server,
            bundle: Uuid::new_v4(),
            manifest_sha256: "a".repeat(64),
            runtime_ref: "original".into(),
        },
    )
    .await;
    sqlx::query("INSERT INTO server_import_identities(job_id,server_id,source,native_uuid,display_name,issuer,subject,status) VALUES($1,$2,'ops.json',$3,'old Java name','java',$4,'pending')").bind(id(&queued,"job_id")).bind(server).bind(original).bind(original.to_string()).execute(&app.db).await.unwrap();
    let mut tx = app.db.begin().await.unwrap();
    lkjmc_core::imports::resolve(&mut tx, original)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let row: Value =
        sqlx::query_scalar("SELECT to_jsonb(i) FROM server_import_identities i WHERE server_id=$1")
            .bind(server)
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(row["status"], "pending");
    assert_eq!(row["account_id"], json!(linked.id));
    assert_eq!(row["reason"], "native_uuid_mismatch");
    let members: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM server_members WHERE server_id=$1 AND account_id=$2",
    )
    .bind(server)
    .bind(linked.id)
    .fetch_one(&app.db)
    .await
    .unwrap();
    assert_eq!(members, 0);
}
