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
    sqlx::query("UPDATE servers SET desired='stopped',observed='stopped',settings_revision=7,settings_applied_revision=7 WHERE id=$1")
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
        "overrides":[],"properties":{},"settings":{"properties":{"custom-key":"kept"},"configs":{},"jvm_args":["-Xms1G","-Xmx2G"]},"identities":entries});
    let route = format!("/internal/v1/jobs/{}/ack", id(job, "id"));
    let mut incomplete = result.clone();
    incomplete.as_object_mut().unwrap().remove("settings");
    assert_ne!(
        host_http(
            &app,
            &token,
            &route,
            json!({"lease_token":job["lease_token"],"state":"succeeded","result":incomplete})
        )
        .await
        .0,
        StatusCode::OK
    );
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
    assert_eq!(stored["settings"]["properties"]["custom-key"], "kept");
    assert_eq!(stored["settings_revision"], 8);
    assert_eq!(stored["settings_applied_revision"], 8);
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
        .bind(server)
        .execute(&app.db)
        .await
        .unwrap();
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
    let result = json!({"effect":"committed","verified":true,"game_stopped":true,"observed":"stopped","manifest_sha256":"a".repeat(64),"runtime_ref":"runtime:original","file_count":10,"bytes":100,"worlds":[{"path":"world/level.dat","data_version":4189,"sha256":"b".repeat(64)}],"properties":{"white-list":"true"},"overrides":[],"settings":{"properties":{"white-list":"true"},"configs":{},"jvm_args":["-Xms256M","-Xmx512M"]},"identities":[{"source":"ops.json","uuid":native,"name":"Known"},{"source":"whitelist.json","uuid":floodgate,"name":".Bedrock"},{"source":"whitelist.json","uuid":unknown,"name":"Unknown"}]});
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
        community: None, settings: None,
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

#[sqlx::test(migrations = "../../migrations")]
async fn settings_are_authorized_versioned_audited_and_pending_until_start(pool: PgPool) {
    let app = app(pool);
    let owner = account(&app, "Owner", false).await;
    let outsider = account(&app, "Other", false).await;
    sqlx::query("INSERT INTO hosting_allowances VALUES($1,4,4,8192,8000,81920,81920)")
        .bind(owner.id)
        .execute(&app.db)
        .await
        .unwrap();
    let server = custom_server(&app, owner.id).await;
    let settings = json!({"properties":{"difficulty":"hard","custom":"kept"},"configs":{},"jvm_args":["-Xms256M","-Xmx512M"]});
    let edit = Command::ServerSettings {
        id: server,
        expected_revision: 0,
        settings: settings.clone(),
    };
    assert!(
        commands::execute(
            &app,
            &outsider,
            Request {
                request_id: Uuid::new_v4(),
                command: edit.clone()
            }
        )
        .await
        .is_err()
    );
    let result = run(&app, &owner, edit.clone()).await;
    assert_eq!(result["restart_needed"], true);
    assert!(
        commands::execute(
            &app,
            &owner,
            Request {
                request_id: Uuid::new_v4(),
                command: edit
            }
        )
        .await
        .is_err()
    );
    let (status, view) = http(
        &app,
        &owner,
        "GET",
        &format!("/api/v1/servers/{server}/settings"),
        json!({}),
        false,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(view["settings"], settings);
    assert_eq!(view["restart_needed"], true);
    assert_eq!(view["applied_revision"], 0);
    let audit: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit WHERE action='server.settings' AND resource=$1",
    )
    .bind(server.to_string())
    .fetch_one(&app.db)
    .await
    .unwrap();
    assert_eq!(audit, 1);
    // Ordinary stop acknowledgements never claim the pending settings were started.
    run(&app, &owner, Command::ServerStop { id: server }).await;
    let token = host_token(&app).await;
    let (_, leased) = host_http(&app, &token, "/internal/v1/poll", json!({})).await;
    let job = &leased["job"];
    let (status, body) = host_http(
        &app,
        &token,
        &format!("/internal/v1/jobs/{}/context", id(job, "id")),
        json!({"lease_token":job["lease_token"]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let ack = json!({"lease_token":job["lease_token"],"state":"succeeded","result":{"effect":"committed","observed":"stopped"}});
    assert_eq!(
        host_http(
            &app,
            &token,
            &format!("/internal/v1/jobs/{}/ack", id(job, "id")),
            ack
        )
        .await
        .0,
        StatusCode::OK
    );
    let pending: bool = sqlx::query_scalar(
        "SELECT settings_revision<>settings_applied_revision FROM servers WHERE id=$1",
    )
    .bind(server)
    .fetch_one(&app.db)
    .await
    .unwrap();
    assert!(pending);
    run(&app, &owner, Command::ServerStart { id: server }).await;
    let (_, leased) = host_http(&app, &token, "/internal/v1/poll", json!({})).await;
    let job = &leased["job"];
    host_http(
        &app,
        &token,
        &format!("/internal/v1/jobs/{}/context", id(job, "id")),
        json!({"lease_token":job["lease_token"]}),
    )
    .await;
    let ack = json!({"lease_token":job["lease_token"],"state":"succeeded","result":{"effect":"committed","observed":"running","settings_revision":1}});
    assert_eq!(
        host_http(
            &app,
            &token,
            &format!("/internal/v1/jobs/{}/ack", id(job, "id")),
            ack
        )
        .await
        .0,
        StatusCode::OK
    );
    let pending: bool = sqlx::query_scalar(
        "SELECT settings_revision<>settings_applied_revision FROM servers WHERE id=$1",
    )
    .bind(server)
    .fetch_one(&app.db)
    .await
    .unwrap();
    assert!(!pending);
    run(
        &app,
        &owner,
        Command::ServerSettings {
            id: server,
            expected_revision: 1,
            settings: json!({"properties":{"difficulty":"easy"},"configs":{},"jvm_args":null}),
        },
    )
    .await;
    run(&app, &owner, Command::ServerBackup { id: server }).await;
    let (_, leased) = host_http(&app, &token, "/internal/v1/poll", json!({})).await;
    let job = &leased["job"];
    host_http(
        &app,
        &token,
        &format!("/internal/v1/jobs/{}/context", id(job, "id")),
        json!({"lease_token":job["lease_token"]}),
    )
    .await;
    let ack = json!({"lease_token":job["lease_token"],"state":"succeeded","result":{"effect":"committed","verified":true,"resumed_settings_revision":2}});
    assert_eq!(
        host_http(
            &app,
            &token,
            &format!("/internal/v1/jobs/{}/ack", id(job, "id")),
            ack
        )
        .await
        .0,
        StatusCode::OK
    );
    let applied: i64 =
        sqlx::query_scalar("SELECT settings_applied_revision FROM servers WHERE id=$1")
            .bind(server)
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(applied, 2);
}

#[sqlx::test(migrations = "../../migrations")]
async fn deletion_is_fenced_idempotent_retains_backup_and_releases_quota(pool: PgPool) {
    let app = app(pool);
    let owner = account(&app, "Owner", false).await;
    let other = account(&app, "Other", false).await;
    let server = custom_server(&app, owner.id).await;
    let command = Command::ServerDelete {
        id: server,
        skip_backup: false,
    };
    assert!(
        commands::execute(
            &app,
            &other,
            Request {
                request_id: Uuid::new_v4(),
                command: command.clone()
            }
        )
        .await
        .is_err()
    );
    let queued = run(&app, &owner, command.clone()).await;
    assert_eq!(
        run(&app, &owner, command.clone()).await["job_id"],
        queued["job_id"]
    );
    // The inventory keeps the fenced server visible with the job that is deleting it.
    let deleting = lkjmc_core::player_views::servers(&app, &owner, true)
        .await
        .unwrap();
    assert_eq!(deleting[0]["delete_job_id"], queued["job_id"]);
    assert_eq!(
        lkjmc_core::server_lifecycle::retained(&app.db, owner.id)
            .await
            .unwrap(),
        json!([])
    );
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
    let token = host_token(&app).await;
    let (_, leased) = host_http(&app, &token, "/internal/v1/poll", json!({})).await;
    let job = &leased["job"];
    let (_, context) = host_http(
        &app,
        &token,
        &format!("/internal/v1/jobs/{}/context", id(job, "id")),
        json!({"lease_token":job["lease_token"]}),
    )
    .await;
    assert!(context["rejected"].is_null(), "{context}");
    let backup = context["backup"]["id"].clone();
    assert!(backup.is_string());
    let result = json!({"effect":"committed","server_id":server,"deleted":true,"observed":"stopped","backup":{"effect":"committed","verified":true,"backup_id":backup,"server_id":server,"sha256":"b".repeat(64)}});
    for _ in 0..2 {
        let (status, body) = host_http(
            &app,
            &token,
            &format!("/internal/v1/jobs/{}/ack", id(job, "id")),
            json!({"lease_token":job["lease_token"],"state":"succeeded","result":result}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    assert_eq!(run(&app, &owner, command).await["deleted"], true);
    let view = lkjmc_core::hosting_projection::for_account(&app, owner.id)
        .await
        .unwrap();
    assert_eq!(view["owned"]["server_count"], 0);
    let list = lkjmc_core::player_views::servers(&app, &owner, true)
        .await
        .unwrap();
    assert!(list.is_empty());
    // Only the owner (or a platform administrator) sees the tombstone's retained backup.
    let retained = lkjmc_core::server_lifecycle::retained(&app.db, owner.id)
        .await
        .unwrap();
    assert_eq!(retained[0]["id"], json!(server));
    assert_eq!(retained[0]["backups"], 1);
    assert_eq!(
        lkjmc_core::server_lifecycle::retained(&app.db, other.id)
            .await
            .unwrap(),
        json!([])
    );
    assert!(
        lkjmc_core::hosting::wake(&mut app.db.acquire().await.unwrap(), owner.id, server)
            .await
            .is_err()
    );
    let state: String = sqlx::query_scalar("SELECT state FROM backups WHERE id=$1")
        .bind(id(&json!({"id":backup}), "id"))
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(state, "ready");
}

#[sqlx::test(migrations = "../../migrations")]
async fn restore_creates_private_new_server_from_snapshot_metadata_even_after_source_deletion(
    pool: PgPool,
) {
    let app = app(pool);
    let owner = account(&app, "Owner", false).await;
    let other = account(&app, "Other", false).await;
    sqlx::query("INSERT INTO hosting_allowances VALUES($1,4,4,16384,8000,81920,81920)")
        .bind(owner.id)
        .execute(&app.db)
        .await
        .unwrap();
    let source = custom_server(&app, owner.id).await;
    sqlx::query("UPDATE servers SET capabilities=$2 WHERE id=$1")
        .bind(source)
        .bind(json!({"proxy_join":true,"vanilla_client":true,"bedrock":true,"direct_address":"legacy.example:25565"}))
        .execute(&app.db).await.unwrap();
    let backup = Uuid::new_v4();
    let config: Value = sqlx::query_scalar("SELECT to_jsonb(s) FROM servers s WHERE id=$1")
        .bind(source)
        .fetch_one(&app.db)
        .await
        .unwrap();
    let manifest = json!({"effect":"committed","verified":true,"server_id":source,"backup_id":backup,"sha256":"a".repeat(64),"bytes":3*1048576+1,"configuration":config});
    sqlx::query(
        "INSERT INTO backups(id,server_id,kind,state,manifest) VALUES($1,$2,'server','ready',$3)",
    )
    .bind(backup)
    .bind(source)
    .bind(&manifest)
    .execute(&app.db)
    .await
    .unwrap();
    let host = host_token(&app).await;
    let disk = manifest["configuration"]["storage_mib"].as_i64().unwrap();
    // One MiB short on the system disk, then one MiB short in the guest pool.
    for (restore, storage) in [(3, disk), (4, disk - 1)] {
        let room = json!({"memory_mib":65536,"cpu_millis":8000,"storage_mib":storage,"restore_mib":restore,"busy":false});
        let (status, _) = host_http(&app, &host, "/internal/v1/host-room", room).await;
        assert_eq!(status, StatusCode::OK);
        let request = json!({"request_id":Uuid::new_v4(),"command":Command::ServerRestore { id: source, backup }});
        let (status, body) = http(&app, &owner, "POST", "/api/v1/commands", request, true).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert!(
            body.to_string()
                .contains("text.there_is_no_room_to_restore_this_backup_now"),
            "{body}"
        );
    }
    let made: (i64, i64) =
        sqlx::query_as("SELECT (SELECT count(*) FROM servers WHERE restored_from_backup IS NOT NULL),(SELECT count(*) FROM jobs)")
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(made, (0, 0));
    // Exactly enough room: the restores below are queued.
    let room = json!({"memory_mib":65536,"cpu_millis":8000,"storage_mib":disk,"restore_mib":4,"busy":false});
    host_http(&app, &host, "/internal/v1/host-room", room).await;
    assert!(
        commands::execute(
            &app,
            &other,
            Request {
                request_id: Uuid::new_v4(),
                command: Command::ServerRestore { id: source, backup }
            }
        )
        .await
        .is_err()
    );
    // The source can change after the snapshot; restore must use snapshot evidence.
    sqlx::query("UPDATE servers SET capabilities='{}' WHERE id=$1")
        .bind(source).execute(&app.db).await.unwrap();
    let token = host_token(&app).await;
    for deleted in [false, true] {
        if deleted {
            sqlx::query("UPDATE servers SET deleted_at=now(),name='deleted-source',desired='stopped',observed='stopped' WHERE id=$1").bind(source).execute(&app.db).await.unwrap();
        }
        let before: Value = sqlx::query_scalar("SELECT to_jsonb(s) FROM servers s WHERE id=$1")
            .bind(source)
            .fetch_one(&app.db)
            .await
            .unwrap();
        let request = Request {
            request_id: Uuid::new_v4(),
            command: Command::ServerRestore { id: source, backup },
        };
        let response = commands::execute(&app, &owner, request.clone())
            .await
            .unwrap();
        assert_eq!(
            commands::execute(&app, &owner, request).await.unwrap(),
            response
        );
        let target = id(&response["result"], "server_id");
        assert_ne!(target, source);
        let target_row: Value = sqlx::query_scalar("SELECT to_jsonb(s) FROM servers s WHERE id=$1")
            .bind(target)
            .fetch_one(&app.db)
            .await
            .unwrap();
        assert_eq!(target_row["visibility"], "private");
        assert_eq!(target_row["capabilities"], json!({"proxy_join":true,"vanilla_client":true,"bedrock":true}));
        assert!(target_row["address"].is_null());
        assert_eq!(target_row["desired"], "stopped");
        assert_eq!(target_row["restored_from_backup"], json!(backup));
        let (_, leased) = host_http(&app, &token, "/internal/v1/poll", json!({})).await;
        let job = &leased["job"];
        assert_eq!(job["server_id"], json!(target));
        let (status, context) = host_http(
            &app,
            &token,
            &format!("/internal/v1/jobs/{}/context", id(job, "id")),
            json!({"lease_token":job["lease_token"]}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{context}");
        assert!(context["rejected"].is_null(), "{context}");
        assert_eq!(context["backup"]["server_id"], json!(source));
        let result = json!({"effect":"committed","observed":"stopped","server_id":target,"source_server_id":source,"backup_id":backup,"restored_new":true});
        let (status, body) = host_http(
            &app,
            &token,
            &format!("/internal/v1/jobs/{}/ack", id(job, "id")),
            json!({"lease_token":job["lease_token"],"state":"succeeded","result":result}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let capabilities: Value = sqlx::query_scalar("SELECT capabilities FROM servers WHERE id=$1")
            .bind(target).fetch_one(&app.db).await.unwrap();
        assert!(lkjmc_core::server_listing::supports_proxy(&capabilities));
        assert!(lkjmc_core::server_listing::supports_bedrock(&json!({"software":"paper","capabilities":capabilities})));
        assert!(capabilities["direct_address"].is_null());
        let after: Value = sqlx::query_scalar("SELECT to_jsonb(s) FROM servers s WHERE id=$1")
            .bind(source)
            .fetch_one(&app.db)
            .await
            .unwrap();
        assert_eq!(before, after);
        let (status, list) = http(
            &app,
            &owner,
            "GET",
            &format!("/api/v1/servers/{source}/backups"),
            json!({}),
            false,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(list["backups"][0]["id"], json!(backup));
    }
}

#[sqlx::test(migrations = false)]
async fn import_lifecycle_migrations_preserve_populated_server_rows_and_references(pool: PgPool) {
    let migrations = sqlx::migrate!("../../migrations");
    let original = sqlx::migrate::Migrator {
        migrations: std::borrow::Cow::Owned(
            migrations
                .iter()
                .filter(|m| m.version <= 23)
                .cloned()
                .collect(),
        ),
        ..sqlx::migrate::Migrator::DEFAULT
    };
    original.run(&pool).await.unwrap();
    let app = app(pool);
    let owner = account(&app, "Existing owner", false).await;
    let member = account(&app, "Existing operator", false).await;
    let server = custom_server(&app, owner.id).await;
    let backup = Uuid::new_v4();
    sqlx::query("INSERT INTO server_members(server_id,account_id,role) VALUES($1,$2,'operator')")
        .bind(server)
        .bind(member.id)
        .execute(&app.db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO backups(id,server_id,kind,state,manifest) VALUES($1,$2,'server','ready','{}')",
    )
    .bind(backup)
    .bind(server)
    .execute(&app.db)
    .await
    .unwrap();
    let before: Value = sqlx::query_scalar("SELECT to_jsonb(s) FROM servers s WHERE id=$1")
        .bind(server)
        .fetch_one(&app.db)
        .await
        .unwrap();
    migrations.run(&app.db).await.unwrap();
    let after: Value = sqlx::query_scalar("SELECT to_jsonb(s) FROM servers s WHERE id=$1")
        .bind(server)
        .fetch_one(&app.db)
        .await
        .unwrap();
    for (key, value) in before.as_object().unwrap() {
        assert_eq!(&after[key], value, "preserve {key}");
    }
    assert_eq!(after["settings"], json!({"properties":{},"configs":{},"jvm_args":null}));
    assert_eq!(after["settings_revision"], 0);
    assert_eq!(after["settings_applied_revision"], 0);
    assert!(after["deleted_at"].is_null());
    let linked: Uuid = sqlx::query_scalar("SELECT server_id FROM backups WHERE id=$1")
        .bind(backup)
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(linked, server);
    let role: String =
        sqlx::query_scalar("SELECT role FROM server_members WHERE server_id=$1 AND account_id=$2")
            .bind(server)
            .bind(member.id)
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(role, "operator");
}
