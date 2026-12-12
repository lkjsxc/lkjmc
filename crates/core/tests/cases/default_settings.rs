#[sqlx::test(migrations = "../../migrations")]
async fn newly_created_server_has_an_editable_default_document(pool: PgPool) {
    let app = app(pool);
    let owner = account(&app, "Native owner", false).await;
    let outsider = account(&app, "Other owner", false).await;
    sqlx::query("INSERT INTO hosting_allowances VALUES($1,4,4,8192,8000,81920,81920)")
        .bind(owner.id).execute(&app.db).await.unwrap();
    let created = run(&app, &owner, Command::ServerCreate {
        name: "Native server".into(), software: "custom".into(), version: "local".into(),
        loader_version: None, memory_mib: 4096, cpu_millis: 2000, storage_mib: 16384,
        visibility: "private".into(), community: None, settings: None,
    }).await;
    let server = id(&created, "server_id");
    let route = format!("/api/v1/servers/{server}/settings");
    let (status, body) = http(&app, &owner, "GET", &route, json!({}), false).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["settings"], json!({"properties":{},"configs":{},"jvm_args":null}));
    assert_eq!(body["revision"], 0);
    assert_eq!(body["applied_revision"], 0);
    assert_eq!(body["restart_needed"], false);
    lkjmc_core::server_settings::validate(&body["settings"], 4096).unwrap();
    assert_ne!(http(&app, &outsider, "GET", &route, json!({}), false).await.0, StatusCode::OK);
    let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs WHERE server_id=$1")
        .bind(server).fetch_one(&app.db).await.unwrap();
    assert_eq!(jobs, 1, "reading defaults must not enqueue a settings operation");
}

#[sqlx::test(migrations = false)]
async fn default_settings_migration_preserves_existing_documents_and_runtime_state(pool: PgPool) {
    let migrations = sqlx::migrate!("../../migrations");
    let previous = sqlx::migrate::Migrator {
        migrations: std::borrow::Cow::Owned(migrations.iter().filter(|m| m.version <= 27).cloned().collect()),
        ..sqlx::migrate::Migrator::DEFAULT
    };
    previous.run(&pool).await.unwrap();
    let app = app(pool);
    let owner = account(&app, "Existing native owner", false).await;
    let native = custom_server(&app, owner.id).await;
    let mut preserved = Vec::new();
    for state in ["edited", "verified", "pending", "deleted"] {
        let server = custom_server(&app, owner.id).await;
        match state {
            "edited" => { sqlx::query("UPDATE servers SET settings=$2,settings_revision=3,settings_applied_revision=2 WHERE id=$1")
                .bind(server).bind(json!({"properties":{"difficulty":"hard","custom":"keep"},"configs":{"spigot.yml":{"custom":true}},"jvm_args":["-Xmx512M"]}))
                .execute(&app.db).await.unwrap(); }
            "verified" | "pending" => { sqlx::query("UPDATE servers SET import_state=$2,desired='stopped' WHERE id=$1")
                .bind(server).bind(state).execute(&app.db).await.unwrap(); }
            "deleted" => { sqlx::query("UPDATE servers SET deleted_at=now(),desired='stopped' WHERE id=$1")
                .bind(server).execute(&app.db).await.unwrap(); }
            _ => unreachable!(),
        }
        let row: Value = sqlx::query_scalar("SELECT to_jsonb(s) FROM servers s WHERE id=$1")
            .bind(server).fetch_one(&app.db).await.unwrap();
        preserved.push((server, row));
    }
    let before: Value = sqlx::query_scalar("SELECT to_jsonb(s) FROM servers s WHERE id=$1")
        .bind(native).fetch_one(&app.db).await.unwrap();
    migrations.run(&app.db).await.unwrap();
    migrations.run(&app.db).await.unwrap();
    let after: Value = sqlx::query_scalar("SELECT to_jsonb(s) FROM servers s WHERE id=$1")
        .bind(native).fetch_one(&app.db).await.unwrap();
    assert_eq!(after["settings"], json!({"properties":{},"configs":{},"jvm_args":null}));
    for (key, value) in before.as_object().unwrap() {
        if key != "settings" { assert_eq!(&after[key], value, "preserve {key}"); }
    }
    for (server, original) in preserved {
        let current: Value = sqlx::query_scalar("SELECT to_jsonb(s) FROM servers s WHERE id=$1")
            .bind(server).fetch_one(&app.db).await.unwrap();
        assert_eq!(current, original);
    }
    let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs").fetch_one(&app.db).await.unwrap();
    assert_eq!(jobs, 0, "backfill must not enqueue host operations");
    let mut edited = after["settings"].clone();
    edited["properties"]["difficulty"] = json!("hard");
    let result = run(&app, &owner, Command::ServerSettings { id: native, expected_revision: 0, settings: edited }).await;
    assert_eq!(result["revision"], 1);
    assert_eq!(result["restart_needed"], true);
}

#[sqlx::test(migrations = "../../migrations")]
async fn starting_settings_reach_the_first_start_before_world_generation(pool: PgPool) {
    let app = app(pool);
    let owner = account(&app, "Starting owner", false).await;
    sqlx::query("INSERT INTO hosting_allowances VALUES($1,4,4,8192,8000,81920,81920)")
        .bind(owner.id).execute(&app.db).await.unwrap();
    let create = |settings: Value| serde_json::from_value::<Command>(json!({
        "type":"server_create","name":"Seeded","software":"custom","version":"1.21.11",
        "memory_mib":4096,"cpu_millis":2000,"storage_mib":16384,"visibility":"private",
        "community":null,"settings":settings})).unwrap();
    // Invalid starting settings create nothing: managed keys, bad values, extra keys.
    for bad in [
        json!({"properties":{"online-mode":"false"},"configs":{}}),
        json!({"properties":{"difficulty":"impossible"},"configs":{}}),
        json!({"properties":{},"configs":{},"world":"x"}),
        json!({"properties":{}}),
        json!("difficulty=hard"),
    ] {
        assert!(commands::execute(&app, &owner, Request { request_id: Uuid::new_v4(), command: create(bad) }).await.is_err());
    }
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM servers").fetch_one(&app.db).await.unwrap(), 0);
    let starting = json!({"properties":{"level-seed":"lkjmc","difficulty":"hard","gamemode":"creative","max-players":"12"},"configs":{}});
    let created = run(&app, &owner, create(starting.clone())).await;
    let server = id(&created, "server_id");
    let mut stored = starting.clone();
    stored["jvm_args"] = Value::Null;
    let (status, body) = http(&app, &owner, "GET", &format!("/api/v1/servers/{server}/settings"), json!({}), false).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["settings"], stored);
    assert_eq!(body["revision"], 1);
    assert_eq!(body["applied_revision"], 0);
    assert_eq!(body["restart_needed"], true);
    // Creation enqueues only provisioning; the settings ride along to the host.
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM jobs WHERE server_id=$1").bind(server).fetch_one(&app.db).await.unwrap(), 1);
    let token = host_token(&app).await;
    let (_, leased) = host_http(&app, &token, "/internal/v1/poll", json!({})).await;
    let job = &leased["job"];
    assert_eq!(job["kind"], "server.create");
    let (status, context) = host_http(&app, &token, &format!("/internal/v1/jobs/{}/context", id(job, "id")), json!({"lease_token":job["lease_token"]})).await;
    assert_eq!(status, StatusCode::OK, "{context}");
    assert_eq!(context["server"]["settings"], stored);
    // The agent runs settings_apply whenever settings_revision > 0 at start.
    assert_eq!(context["server"]["settings_revision"], 1);
    assert_eq!(context["server"]["settings_applied_revision"], 0);
    // Omitting starting settings keeps the untouched default document.
    let plain = run(&app, &owner, Command::ServerCreate {
        name: "Plain".into(), software: "custom".into(), version: "local".into(),
        loader_version: None, memory_mib: 4096, cpu_millis: 2000, storage_mib: 16384,
        visibility: "private".into(), community: None, settings: None,
    }).await;
    let (_, body) = http(&app, &owner, "GET", &format!("/api/v1/servers/{}/settings", id(&plain, "server_id")), json!({}), false).await;
    assert_eq!(body["revision"], 0);
    assert_eq!(body["settings"], json!({"properties":{},"configs":{},"jvm_args":null}));
}
