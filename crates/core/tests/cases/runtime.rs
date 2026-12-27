#[sqlx::test(migrations = "../../migrations")]
async fn console_unknown_delivery_is_terminal_verified_and_releases_server(pool: PgPool) {
    let app = app(pool);
    let owner = account(&app, "Console owner", false).await;
    let server = custom_server(&app, owner.id).await;
    let token = host_token(&app).await;
    let submitted = run(
        &app,
        &owner,
        Command::ServerConsole {
            id: server,
            line: "say once".into(),
        },
    )
    .await;
    let (_, response) = host_http(&app, &token, "/internal/v1/poll", json!({})).await;
    let job = &response["job"];
    assert_eq!(job["id"], submitted["job_id"]);
    let job_id = id(job, "id");
    let (_, context) = host_http(
        &app,
        &token,
        &format!("/internal/v1/jobs/{job_id}/context"),
        json!({"lease_token":job["lease_token"]}),
    )
    .await;
    assert!(context["job"]["host_authorized_at"].is_string());
    let route = format!("/internal/v1/jobs/{job_id}/ack");
    let receipt = json!({"effect":"uncertain","prepared_receipt":true,"job_id":job_id,
        "command_sha256":auth::hash("say once\n"),"authorized_at":context["job"]["host_authorized_at"],
        "prepared_lease_token":job["lease_token"]});
    let mut wrong = receipt.clone();
    wrong["command_sha256"] = json!(auth::hash("say twice\n"));
    assert_eq!(
        host_http(
            &app,
            &token,
            &route,
            json!({"lease_token":job["lease_token"],"state":"delivery_unknown","result":wrong})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    sqlx::query("UPDATE jobs SET lease_until=now()-interval '1 second' WHERE id=$1")
        .bind(job_id)
        .execute(&app.db)
        .await
        .unwrap();
    assert_eq!(
        host_http(
            &app,
            &token,
            &route,
            json!({"lease_token":job["lease_token"],"state":"leased"})
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    // Expiry ends renewal authority; the same-generation durable outcome can settle.
    assert_eq!(
        host_http(
            &app,
            &token,
            &route,
            json!({"lease_token":job["lease_token"],"state":"delivery_unknown","result":receipt})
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
            json!({"lease_token":job["lease_token"],"state":"delivery_unknown","result":receipt})
        )
        .await
        .0,
        StatusCode::OK
    );
    let row: (bool, Option<Uuid>) =
        sqlx::query_as("SELECT maintenance,maintenance_job_id FROM servers WHERE id=$1")
            .bind(server)
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(row, (false, None));
    let read = run(
        &app,
        &owner,
        Command::ServerLogs {
            id: server,
            date: None,
        },
    )
    .await;
    let (_, polled) = host_http(&app, &token, "/internal/v1/poll", json!({"lane":"read"})).await;
    assert_eq!(polled["job"]["id"], read["job_id"]);
    let newer = run(
        &app,
        &owner,
        Command::ServerConsole {
            id: server,
            line: "say deliberate new action".into(),
        },
    )
    .await;
    assert_ne!(newer["job_id"], submitted["job_id"]);
    let (_, polled) = host_http(&app, &token, "/internal/v1/poll", json!({})).await;
    assert_eq!(polled["job"]["id"], newer["job_id"]);
    let (_, details) = http(
        &app,
        &owner,
        "GET",
        &format!("/api/v1/jobs/{job_id}"),
        json!({}),
        false,
    )
    .await;
    assert_eq!(details["operation_status"]["terminal"], true);
    assert_eq!(details["operation_status"]["automatic_retry"], false);
    let (_, timeline) = http(&app, &owner, "GET", "/api/v1/timeline", json!({}), false).await;
    let item = timeline["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["job_id"] == json!(job_id))
        .unwrap();
    assert_eq!(item["operation_status"]["outcome"], "delivery_unknown");
}

#[sqlx::test(migrations = "../../migrations")]
async fn read_lane_is_bounded_independent_and_excludes_restore(pool: PgPool) {
    let app = app(pool);
    let owner = account(&app, "Read owner", false).await;
    let servers = [
        custom_server(&app, owner.id).await,
        custom_server(&app, owner.id).await,
        custom_server(&app, owner.id).await,
    ];
    let token = host_token(&app).await;
    let backup = run(&app, &owner, Command::ServerBackup { id: servers[0] }).await;
    let (_, response) = host_http(&app, &token, "/internal/v1/poll", json!({})).await;
    let backing = &response["job"];
    assert_eq!(backing["id"], backup["job_id"]);
    host_http(
        &app,
        &token,
        &format!(
            "/internal/v1/jobs/{}/context",
            backing["id"].as_str().unwrap()
        ),
        json!({"lease_token":backing["lease_token"]}),
    )
    .await;
    for server in servers {
        run(
            &app,
            &owner,
            Command::ServerLogs {
                id: server,
                date: None,
            },
        )
        .await;
    }
    let (_, one) = host_http(&app, &token, "/internal/v1/poll", json!({"lane":"read"})).await;
    assert_eq!(one["job"]["server_id"], json!(servers[0]));
    let (_, two) = host_http(&app, &token, "/internal/v1/poll", json!({"lane":"read"})).await;
    let (_, full) = host_http(&app, &token, "/internal/v1/poll", json!({"lane":"read"})).await;
    assert!(full["job"].is_null());
    let restore = Uuid::new_v4();
    sqlx::query("INSERT INTO jobs(id,actor,server_id,worker,kind,payload) VALUES($1,$2,$3,'host','server.restore','{}')")
        .bind(restore).bind(owner.id).bind(id(&two["job"], "server_id")).execute(&app.db).await.unwrap();
    let (_, blocked) = host_http(&app, &token, "/internal/v1/poll", json!({})).await;
    assert!(blocked["job"].is_null());
    let read = &two["job"];
    assert_eq!(host_http(&app, &token, &format!("/internal/v1/jobs/{}/ack", read["id"].as_str().unwrap()),
        json!({"lease_token":read["lease_token"],"state":"succeeded","result":{"lines":[],"date":null}})).await.0, StatusCode::OK);
    let (_, restoring) = host_http(&app, &token, "/internal/v1/poll", json!({})).await;
    assert_eq!(restoring["job"]["id"], json!(restore));
    let next = run(
        &app,
        &owner,
        Command::ServerLogs {
            id: id(read, "server_id"),
            date: Some("2026-10-04".into()),
        },
    )
    .await;
    let (_, next_read) = host_http(&app, &token, "/internal/v1/poll", json!({"lane":"read"})).await;
    assert_ne!(next_read["job"]["id"], next["job_id"]);
    assert_eq!(next_read["job"]["server_id"], json!(servers[2]));
}

#[sqlx::test(migrations = "../../migrations")]
async fn machine_observations_do_not_manufacture_game_readiness(pool: PgPool) {
    let app = app(pool);
    let owner = account(&app, "State owner", false).await;
    let server = custom_server(&app, owner.id).await;
    sqlx::query("UPDATE servers SET observed='stopped',players=3 WHERE id=$1")
        .bind(server)
        .execute(&app.db)
        .await
        .unwrap();
    let token = host_token(&app).await;
    assert_eq!(
        host_http(
            &app,
            &token,
            "/internal/v1/observations",
            json!({"server_id":server,"machine_observed":"running"})
        )
        .await
        .0,
        StatusCode::OK
    );
    let data: Value = sqlx::query_scalar("SELECT to_jsonb(s) FROM servers s WHERE id=$1")
        .bind(server)
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(data["observed"], "stopped");
    assert_eq!(data["players"], 3);
    let status = serde_json::to_value(lkjmc_core::server_tools::server_status(&data)).unwrap();
    assert_eq!(status["machine_state"], "running");
    assert_eq!(status["game_state"], "stopped");
    assert_eq!(status["joinable"], false);
    assert_eq!(status["actions"]["join"]["allowed"], true);
    assert_eq!(
        internal(
            &app,
            "official",
            Some(server),
            "/internal/v1/observations",
            json!({"server_id":server,"machine_observed":"running"})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn ended_console_uncertainty_does_not_block_later_server_changes(pool: PgPool) {
    let app = app(pool);
    let admin = account(&app, "Console administrator", true).await;
    let token = host_token(&app).await;
    let mut refused = Vec::new();
    for change in ["settings", "import", "delete"] {
        let server = custom_server(&app, admin.id).await;
        run(
            &app,
            &admin,
            Command::ServerConsole {
                id: server,
                line: "say once".into(),
            },
        )
        .await;
        let (_, leased) = host_http(&app, &token, "/internal/v1/poll", json!({})).await;
        let job = &leased["job"];
        assert_eq!(job["server_id"], json!(server));
        let job_id = id(job, "id");
        let (_, context) = host_http(
            &app,
            &token,
            &format!("/internal/v1/jobs/{job_id}/context"),
            json!({"lease_token":job["lease_token"]}),
        )
        .await;
        let receipt = json!({"effect":"uncertain","prepared_receipt":true,"job_id":job_id,
            "command_sha256":auth::hash("say once\n"),"authorized_at":context["job"]["host_authorized_at"],
            "prepared_lease_token":job["lease_token"]});
        let (status, body) = host_http(
            &app,
            &token,
            &format!("/internal/v1/jobs/{job_id}/ack"),
            json!({"lease_token":job["lease_token"],"state":"delivery_unknown","result":receipt}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let command = match change {
            "settings" => Command::ServerSettings {
                id: server,
                expected_revision: 0,
                settings: json!({"properties":{"difficulty":"hard"},"configs":{},"jvm_args":null}),
            },
            "import" => {
                sqlx::query("UPDATE servers SET desired='stopped',observed='stopped' WHERE id=$1")
                    .bind(server)
                    .execute(&app.db)
                    .await
                    .unwrap();
                Command::ServerImport {
                    id: server,
                    bundle: Uuid::new_v4(),
                    manifest_sha256: "a".repeat(64),
                    runtime_ref: "runtime:fixture".into(),
                }
            }
            _ => Command::ServerDelete {
                id: server,
                skip_backup: true,
            },
        };
        if let Err(error) = commands::execute(
            &app,
            &admin,
            Request {
                request_id: Uuid::new_v4(),
                command,
            },
        )
        .await
        {
            refused.push((change, error.status));
        }
        // Leave only the next console command for the following poll.
        sqlx::query("UPDATE jobs SET state='cancelled' WHERE state='queued'")
            .execute(&app.db)
            .await
            .unwrap();
    }
    assert!(refused.is_empty(), "{refused:?}");
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_backup_the_host_has_no_room_for_is_declined_before_it_is_queued(pool: PgPool) {
    let app = app(pool);
    let owner = account(&app, "Backup owner", false).await;
    let server = custom_server(&app, owner.id).await;
    let token = host_token(&app).await;
    let storage: i64 = sqlx::query_scalar("SELECT storage_mib::bigint FROM servers WHERE id=$1")
        .bind(server)
        .fetch_one(&app.db)
        .await
        .unwrap();
    let report = async |backup: Value| {
        let mut room = json!({"memory_mib":65536,"cpu_millis":8000,"storage_mib":65536,"busy":false});
        if !backup.is_null() {
            room["backup_mib"] = backup;
        }
        let (status, _) = host_http(&app, &token, "/internal/v1/host-room", room).await;
        assert_eq!(status, StatusCode::OK);
    };
    let send = async |command: Command| {
        let request = json!({"request_id":Uuid::new_v4(),"command":command});
        http(&app, &owner, "POST", "/api/v1/commands", request, true).await
    };
    let delete = |skip_backup| Command::ServerDelete { id: server, skip_backup };
    report(json!(storage - 1)).await;
    for command in [Command::ServerBackup { id: server }, delete(false)] {
        let (status, body) = send(command).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert!(
            body.to_string().contains("text.there_is_no_room_for_this_backup_now"),
            "{body}"
        );
    }
    let kept: (i64, i64, bool) = sqlx::query_as("SELECT (SELECT count(*) FROM backups),(SELECT count(*) FROM jobs),(SELECT maintenance OR delete_job_id IS NOT NULL FROM servers WHERE id=$1)")
        .bind(server).fetch_one(&app.db).await.unwrap();
    assert_eq!(kept, (0, 0, false));
    // Enough room, or an agent that does not say: the backup is queued.
    for room in [json!(storage), Value::Null] {
        report(room).await;
        let (status, body) = send(Command::ServerBackup { id: server }).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    sqlx::query("DELETE FROM jobs").execute(&app.db).await.unwrap();
    report(json!(0)).await;
    sqlx::query("UPDATE servers SET desired='running',observed='running' WHERE id=$1")
        .bind(server)
        .execute(&app.db)
        .await
        .unwrap();
    let (status, body) = send(delete(true)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // The host declined it before stopping anything.
    let (_, leased) = host_http(&app, &token, "/internal/v1/poll", json!({})).await;
    let job = &leased["job"];
    let (status, body) = host_http(&app, &token, &format!("/internal/v1/jobs/{}/ack", id(job, "id")), json!({"lease_token":job["lease_token"],"state":"failed","progress":{},"result":{"effect":"none"},"error":"x"})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let after: (String, bool) =
        sqlx::query_as("SELECT desired,delete_job_id IS NULL FROM servers WHERE id=$1")
            .bind(server)
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(after, ("running".into(), true));
}

#[sqlx::test(migrations = "../../migrations")]
async fn backup_whose_game_cannot_resume_is_ready_and_leaves_the_server_stopped(pool: PgPool) {
    let app = app(pool);
    let owner = account(&app, "Backup owner", false).await;
    let server = custom_server(&app, owner.id).await;
    let token = host_token(&app).await;
    run(&app, &owner, Command::ServerBackup { id: server }).await;
    let (_, leased) = host_http(&app, &token, "/internal/v1/poll", json!({})).await;
    let job = &leased["job"];
    let job_id = id(job, "id");
    host_http(
        &app,
        &token,
        &format!("/internal/v1/jobs/{job_id}/context"),
        json!({"lease_token":job["lease_token"]}),
    )
    .await;
    let result = json!({"effect":"committed","verified":true,"backup_id":job["payload"]["backup_id"],
        "server_id":server,"resume_rolled_back":true});
    let (status, body) = host_http(
        &app,
        &token,
        &format!("/internal/v1/jobs/{job_id}/ack"),
        json!({"lease_token":job["lease_token"],"state":"succeeded","result":result}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let row: (String, String, bool, bool, String) = sqlx::query_as("SELECT s.desired,s.observed,s.maintenance,s.error IS NOT NULL,b.state FROM servers s JOIN backups b ON b.server_id=s.id WHERE s.id=$1")
        .bind(server)
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(
        row,
        ("stopped".into(), "stopped".into(), false, true, "ready".into())
    );
}
