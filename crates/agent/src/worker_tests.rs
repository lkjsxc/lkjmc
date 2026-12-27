//! Control-flow regressions use only a local HTTP projection and a fake Incus
//! executable. No daemon, guest service, or Minecraft process is contacted.
use super::*;
use sha2::{Digest, Sha256};
use std::{os::unix::fs::PermissionsExt, path::PathBuf};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct Fixture {
    root: PathBuf,
    worker: Worker,
    binding: Binding,
    server: Value,
    observations: Arc<Mutex<Vec<Value>>>,
    progress: Arc<Mutex<Vec<Value>>>,
    projection: Arc<Mutex<Value>>,
    _runtime: FixtureRuntime,
}
struct FixtureRuntime {
    root: PathBuf,
    core: tokio::task::JoinHandle<()>,
}
impl Drop for FixtureRuntime {
    fn drop(&mut self) {
        self.core.abort();
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}
impl Fixture {
    async fn new() -> Self {
        // CI may mount the temporary directory noexec.
        let root = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join(format!("lkjmc-import-regression-{}", Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let id = Uuid::new_v4();
        let server = json!({"id":id,"kind":"custom","desired":"stopped","observed":"stopped",
            "memory_mib":128,"cpu_millis":1000,"storage_mib":1024,"inspection":null});
        let mut servers = vec![server.clone()];
        // More unadmitted requests than the two available host VM slots.
        servers.extend((0..20).map(|_| {
            let mut queued = server.clone();
            queued["id"] = json!(Uuid::new_v4());
            queued
        }));
        let projection = Arc::new(Mutex::new(json!({"servers":servers})));
        let served = projection.clone();
        let observations = Arc::new(Mutex::new(Vec::new()));
        let received = observations.clone();
        let progress = Arc::new(Mutex::new(Vec::new()));
        let reported = progress.clone();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}/", listener.local_addr().unwrap());
        let core = tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                let header_end = loop {
                    let mut chunk = [0; 4096];
                    let n = stream.read(&mut chunk).await.unwrap();
                    assert!(n > 0);
                    request.extend_from_slice(&chunk[..n]);
                    if let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                        break end + 4;
                    }
                };
                let headers = String::from_utf8_lossy(&request[..header_end]);
                let observation = headers.starts_with("POST /internal/v1/observations ");
                let length = headers
                    .lines()
                    .find_map(|line| {
                        let (key, value) = line.split_once(':')?;
                        key.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                while request.len() < header_end + length {
                    let mut chunk = [0; 4096];
                    let n = stream.read(&mut chunk).await.unwrap();
                    assert!(n > 0);
                    request.extend_from_slice(&chunk[..n]);
                }
                let body = if request.starts_with(b"POST /internal/v1/jobs/") {
                    let value: Value =
                        serde_json::from_slice(&request[header_end..header_end + length]).unwrap();
                    reported.lock().unwrap().push(value["progress"].clone());
                    "{\"state\":\"leased\"}".to_owned()
                } else if observation {
                    received.lock().unwrap().push(
                        serde_json::from_slice(&request[header_end..header_end + length]).unwrap(),
                    );
                    "{}".to_owned()
                } else {
                    assert!(request.starts_with(b"GET /internal/v1/projection "));
                    served.lock().unwrap().to_string()
                };
                stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
            }
        });
        let token = root.join("credential");
        std::fs::write(&token, "fixture-token-with-at-least-thirty-two-characters").unwrap();
        let binary = root.join("incus-fixture");
        std::fs::write(
            &binary,
            include_str!("../../../tests/fixtures/import_incus.py"),
        )
        .unwrap();
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::write(
            root.join("guest-source.py"),
            include_bytes!("../../../ops/guest/guest.py"),
        )
        .unwrap();
        std::fs::write(
            root.join("managed-paths.json"),
            include_bytes!("../../../ops/guest/managed-paths.json"),
        )
        .unwrap();
        let config: Config = serde_json::from_value(json!({
            "core_url":origin,"core_address":null,"credential_file":token,"state_dir":root.join("state"),
            "import_dir":root,"operations_lock":root.join("operations.lock"),"management_manifest":null,"incus":binary,
            "tenant_project":"fixture","tenant_profile":"fixture","tenant_network":"fixture","tenant_acl":"fixture",
            "tenant_gateway":"127.0.0.1","proxy_addresses":[],"monitor_addresses":[],"storage_pool":"fixture",
            "storage_pool_path":root,"image_fingerprint":"fixture","forwarding_secret_file":token,
            "addresses":["127.0.0.2","127.0.0.3"],
            "max_tenant_memory_mib":256,"max_tenant_cpu":2,"max_tenant_storage_mib":2048,
            "host_memory_reserve_mib":0,"pool_free_reserve_mib":0,"max_archive_mib":1024,"presets":[],
            "trusted_servers":{},"development":true
        })).unwrap();
        let worker = Worker::new(config).unwrap();
        let binding = Binding {
            server_id: id,
            project: "fixture".into(),
            instance: "fixture".into(),
            address: "127.0.0.2".parse().unwrap(),
            custom: true,
        };
        worker.store.write("bindings", id, &binding).unwrap();
        let instance = json!({"name":"fixture","status":"Stopped","type":"virtual-machine",
            "expanded_config":{"user.lkjmc.server-id":id,"user.lkjmc.scope":"rebuild",
                "user.lkjmc.inspection-helper":crate::inspection::helper_version(),
                "limits.memory":"128MiB","limits.cpu":"1"},
            "expanded_devices":{"root":{"type":"disk","path":"/","pool":"fixture","size":"1024MiB"},
                "eth0":{"type":"nic","network":"fixture","ipv4.address":"127.0.0.2",
                    "security.mac_filtering":"true","security.ipv4_filtering":"true",
                    "security.ipv6_filtering":"true","security.port_isolation":"true"}}});
        std::fs::write(root.join("instance.json"), instance.to_string()).unwrap();
        let hashes = json!({
            "guest.py":hex::encode(Sha256::digest(include_bytes!("../../../ops/guest/guest.py"))),
            "managed-paths.json":hex::encode(Sha256::digest(include_bytes!("../../../ops/guest/managed-paths.json")))
        });
        std::fs::write(root.join("hashes.json"), hashes.to_string()).unwrap();
        Self {
            root: root.clone(),
            worker,
            binding,
            server,
            observations,
            progress,
            projection,
            _runtime: FixtureRuntime { root, core },
        }
    }

    fn calls(&self) -> String {
        std::fs::read_to_string(self.root.join("calls")).unwrap_or_default()
    }

    fn cache_server_jar(&self, bytes: &[u8]) -> Uuid {
        let artifact =
            Uuid::from_u128(self.binding.server_id.as_u128() ^ 0x314d35e211064a349f28104baeee0101);
        let downloads = self.worker.store.root.join("downloads");
        std::fs::write(downloads.join(artifact.to_string()), bytes).unwrap();
        artifact
    }

    fn snapshot(&self, phase: Option<&str>) -> (Value, Value, Uuid) {
        let import = Uuid::new_v4();
        let control = self.root.join("snapshot-control");
        let receipt = control.join("imports").join(import.to_string());
        std::fs::create_dir_all(&receipt).unwrap();
        std::fs::write(
            control.join("import-block.json"),
            json!({"job_id":import}).to_string(),
        )
        .unwrap();
        if let Some(phase) = phase {
            std::fs::write(
                receipt.join("receipt.json"),
                json!({"phase":phase}).to_string(),
            )
            .unwrap();
        }
        let backup = Uuid::new_v4();
        let bytes = b"fixture archive";
        std::fs::write(
            self.worker.store.backups.join(format!("{backup}.tar.gz")),
            bytes,
        )
        .unwrap();
        let source = Uuid::new_v4();
        std::fs::write(self.root.join("deleted"), b"").unwrap();
        (
            json!({"id":Uuid::new_v4(),"payload":{"backup_id":backup,"source_server_id":source}}),
            json!({"manifest":{"server_id":source,"sha256":hex::encode(Sha256::digest(bytes))}}),
            import,
        )
    }

    fn import(&mut self) -> Value {
        let id = Uuid::new_v4();
        let bundle = Uuid::new_v4();
        let path = self
            .worker
            .store
            .root
            .join("imports")
            .join(bundle.to_string());
        std::fs::create_dir_all(path.join("chunks")).unwrap();
        for directory in [path.parent().unwrap(), path.as_path(), &path.join("chunks")] {
            std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let manifest = path.join("manifest.json");
        let body = br#"{"bytes":0,"files":[{"path":"empty","chunks":[]}]}"#;
        std::fs::write(&manifest, body).unwrap();
        std::fs::set_permissions(&manifest, std::fs::Permissions::from_mode(0o600)).unwrap();
        self.server["import_state"] = json!("pending");
        self.server["import_job_id"] = json!(id);
        self.server["import_runtime_ref"] = json!("runtime:fixture");
        self.server["maintenance"] = json!(true);
        self.server["maintenance_job_id"] = json!(id);
        json!({"id":id,"payload":{"bundle":bundle,"manifest_sha256":hex::encode(Sha256::digest(body)),"runtime_ref":"runtime:fixture"}})
    }
}

#[tokio::test]
async fn paper_versions_and_settings_reach_the_guest_before_first_start() {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/paper_starts.json")).unwrap();
    for case in cases {
        let reference = case["runtime_ref"].as_str().unwrap();
        let mut fixture = Fixture::new().await;
        let mut catalog: Vec<crate::config::Preset> =
            serde_json::from_str(include_str!("../../../ops/server-runtimes.lock.json")).unwrap();
        let preset = catalog
            .iter_mut()
            .find(|p| p.reference() == reference)
            .unwrap();
        // Supply different local bytes for each pinned jar. No upstream fetch or JVM.
        let bytes = reference.as_bytes();
        let digest = hex::encode(Sha256::digest(bytes));
        preset.url = preset.url.replace(&preset.sha256, &digest);
        preset.sha256 = digest;
        preset.validate().unwrap();
        fixture.server["software"] = json!(preset.software);
        fixture.server["version"] = json!(preset.version);
        fixture.server["runtime"] = json!(preset);
        fixture.server["settings_revision"] = case["settings_revision"].clone();
        fixture.server["settings"] = case["settings"].clone();
        fixture.server["settings_applied_revision"] = json!(0);
        let java = preset.java;
        fixture.worker.config.presets = catalog;
        // Keep the development VM small enough for CI.
        fixture.server["memory_mib"] = json!(512);
        fixture.worker.config.max_tenant_memory_mib = 512;
        fixture.cache_server_jar(bytes);

        let mut different = fixture.server.clone();
        different["runtime"]["sha256"] = json!("f".repeat(64));
        assert!(fixture.worker.preset(&different).is_none());
        fixture.worker.create(&fixture.server).await.unwrap();
        let read = |path: &str| -> Value {
            serde_json::from_slice(&std::fs::read(fixture.root.join(path)).unwrap()).unwrap()
        };
        assert_eq!(
            read("etc/runtime-files.json")["runtime"],
            fixture.server["runtime"]
        );
        assert_eq!(
            std::fs::read(fixture.root.join("server/server.jar")).unwrap(),
            bytes
        );
        let argv = read("launch.json");
        assert_eq!(argv[0], format!("/opt/lkjmc/java/{java}/bin/java"));
        assert!(argv.as_array().unwrap().ends_with(&[
            json!("-jar"),
            json!("server.jar"),
            json!("nogui")
        ]));

        let properties = fixture.root.join("server/server.properties");
        let bootstrap = std::fs::read_to_string(&properties).unwrap();
        assert!(!bootstrap.contains("level-seed="));
        assert!(!fixture.calls().contains("\"settings_apply\""));
        fixture.server["desired"] = json!("running");
        let error = fixture
            .worker
            .start(&fixture.binding, &fixture.server)
            .await
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("fixture reached Minecraft start"),
            "{error:#}"
        );
        let calls = fixture.calls();
        let start = calls
            .find("\"/usr/local/lib/lkjmc/guest.py\", \"start\"")
            .unwrap();
        let prepared = std::fs::read_to_string(&properties).unwrap();
        let marker = "control/settings-applied.json";
        if case["settings_revision"] == 1 {
            assert!(calls.find("\"settings_apply\"").unwrap() < start);
            assert_eq!(read(marker)["revision"], 1);
            for (key, value) in case["settings"]["properties"].as_object().unwrap() {
                let expected = format!("{key}={}", value.as_str().unwrap());
                assert!(prepared.lines().any(|line| line == expected), "{expected}");
            }
            for managed in [
                "online-mode=false",
                "server-port=25565",
                "enable-rcon=false",
            ] {
                assert!(prepared.lines().any(|line| line == managed), "{managed}");
            }
        } else {
            assert!(!calls.contains("\"settings_apply\""));
            assert!(!fixture.root.join(marker).exists());
            assert_eq!(prepared, bootstrap);
        }
        assert_eq!(
            read("etc/server.json")["runtime"],
            fixture.server["runtime"]
        );
    }
}

#[tokio::test]
async fn paper_132_keeps_the_legacy_null_loader_distinct_for_saved_servers() {
    let mut fixture = Fixture::new().await;
    let explicit = serde_json::from_str::<Vec<crate::config::Preset>>(include_str!(
        "../../../ops/server-runtimes.lock.json"
    ))
    .unwrap()
    .into_iter()
    .find(|p| p.reference() == "paper:1.21.11:132")
    .unwrap();
    let mut legacy = explicit.clone();
    legacy.loader_version = None;
    fixture.worker.config.presets = vec![legacy.clone(), explicit.clone()];

    let mut server = json!({"software":"paper","version":"1.21.11"});
    assert_eq!(fixture.worker.preset(&server), Some(&legacy));
    server["runtime"] = Value::Null;
    assert_eq!(fixture.worker.preset(&server), Some(&legacy));
    server["runtime"] = json!(legacy);
    assert_eq!(fixture.worker.preset(&server), Some(&legacy));
    server["runtime"]
        .as_object_mut()
        .unwrap()
        .remove("loader_version");
    assert!(fixture.worker.preset(&server).is_none());
    server["runtime"] = json!(explicit);
    assert_eq!(fixture.worker.preset(&server), Some(&explicit));
    fixture.worker.config.presets.pop();
    assert!(fixture.worker.preset(&server).is_none());
}

#[tokio::test]
async fn legacy_create_replays_bootstrap_and_install_contract_and_publishes_ingress() {
    let mut fixture = Fixture::new().await;
    let mut preset: crate::config::Preset = serde_json::from_str::<Vec<crate::config::Preset>>(
        include_str!("../../../ops/server-runtimes.lock.json"),
    )
    .unwrap()
    .into_iter()
    .find(|r| r.software == "paper" && r.version == "26.2")
    .unwrap();
    let bytes = b"fixture pinned legacy jar";
    preset.sha256 = hex::encode(Sha256::digest(bytes));
    fixture.server["software"] = json!(preset.software);
    fixture.server["version"] = json!(preset.version);
    fixture.server["runtime"] = Value::Null;
    fixture.server["capabilities"] = json!({});
    let mut config = fixture.worker.config.clone();
    config.presets = vec![preset.clone()];
    drop(fixture.worker);
    fixture.worker = Worker::new(config).unwrap();
    let artifact = fixture.cache_server_jar(bytes);
    for _ in 0..2 {
        let binding = fixture.worker.create(&fixture.server).await.unwrap();
        let bootstrap: Value = serde_json::from_slice(
            &std::fs::read(fixture.root.join("bootstrap-request.json")).unwrap(),
        )
        .unwrap();
        assert!(bootstrap["runtime"].is_null());
        assert_eq!(bootstrap["java"], preset.java);
        let install: Value = serde_json::from_slice(
            &std::fs::read(fixture.root.join("install-request.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            install,
            json!({"job_id":artifact,"artifact_id":artifact,"sha256":preset.sha256,"kind":"jar","path":"server.jar","storage_mib":1024})
        );
        let result = Worker::create_result(
            &binding,
            &fixture.server,
            fixture.worker.preset(&fixture.server),
        );
        assert_eq!(result["capabilities"]["proxy_join"], true);
        assert_eq!(result["capabilities"]["vanilla_client"], true);
        assert_eq!(result["capabilities"]["bedrock"], true);
        assert_eq!(result["observed"], "stopped");
        fixture.server["capabilities"] = result["capabilities"].clone();
        for state in ["running", "stopped"] {
            let update = Worker::status_result(&binding, state, &fixture.server);
            for (key, value) in update["capabilities"].as_object().unwrap() {
                fixture.server["capabilities"][key] = value.clone();
            }
            assert_eq!(fixture.server["capabilities"]["proxy_join"], true);
            assert_eq!(fixture.server["capabilities"]["vanilla_client"], true);
            assert_eq!(fixture.server["capabilities"]["bedrock"], true);
        }
    }
    let calls = fixture.calls();
    assert!(!calls.contains("\"runtime_build\""));
    assert!(!calls.contains("\"runtime_component\""));
    assert_eq!(calls.matches("\"install\"").count(), 2);
    // Other loaders never had a legacy jar/forwarding provisioning contract.
    let fabric = serde_json::from_str::<Vec<crate::config::Preset>>(include_str!(
        "../../../ops/server-runtimes.lock.json"
    ))
    .unwrap()
    .into_iter()
    .find(|r| r.software == "fabric")
    .unwrap();
    fixture.server["software"] = json!(fabric.software);
    fixture.server["version"] = json!(fabric.version);
    fixture.worker.config.presets.push(fabric.clone());
    assert!(fixture.worker.preset(&fixture.server).is_none());
    fixture.server["runtime"] = json!(fabric);
    assert!(fixture.worker.preset(&fixture.server).is_some());
}

#[tokio::test]
async fn excess_create_queue_allows_admission_and_existing_guests_to_boot() {
    let fixture = Fixture::new().await;
    fixture
        .worker
        .ensure_guest(&fixture.binding, &fixture.server)
        .await
        .unwrap();
    let projection = fixture
        .worker
        .client
        .request("/internal/v1/projection", None)
        .await
        .unwrap();
    let mut next = projection["servers"][1].clone();
    fixture.worker.capacity(&next, true).await.unwrap();
    let mut binding = fixture.binding.clone();
    binding.server_id = uid(&next, "id").unwrap();
    fixture
        .worker
        .store
        .write("bindings", binding.server_id, &binding)
        .unwrap();
    // The newly admitted create consumes the last slot before a VM exists.
    next["id"] = json!(Uuid::new_v4());
    assert!(fixture.worker.capacity(&next, true).await.is_err());
    fixture
        .worker
        .ensure_guest(&fixture.binding, &fixture.server)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_lock_released_in_a_moment_counts_as_free() {
    let fixture = Fixture::new().await;
    let path = fixture.worker.config.operations_lock.clone();
    std::fs::write(&path, "").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    let release_later = |lock: std::fs::File| {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(20));
            drop(lock);
        })
    };
    let take = || crate::management::operations_lock(&path, false);
    let releasing = release_later(take().unwrap());
    let lock = take().unwrap();
    releasing.join().unwrap();
    assert!(crate::management::operations_held(&path).unwrap());
    assert!(take().is_err());
    let releasing = release_later(lock);
    assert!(!crate::management::operations_held(&path).unwrap());
    releasing.join().unwrap();
}

#[tokio::test]
async fn reported_room_is_what_a_create_would_still_get() {
    let fixture = Fixture::new().await;
    let config = &fixture.worker.config;
    std::fs::write(&config.operations_lock, "").unwrap();
    std::fs::set_permissions(
        &config.operations_lock,
        std::fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    let (memory, cpu) = (config.max_tenant_memory_mib, config.max_tenant_cpu);
    let before = fixture.worker.room().await.unwrap();
    assert!(before["memory_mib"].as_u64().unwrap() <= memory);
    assert!(before["cpu_millis"].as_u64().unwrap() <= cpu * 1000);
    assert_eq!(before["busy"], false);
    // Our own operation is not somebody else's maintenance.
    let own = fixture.worker.lock().unwrap();
    assert_eq!(fixture.worker.room().await.unwrap()["busy"], false);
    drop(own);
    let other = crate::management::operations_lock(&config.operations_lock, false).unwrap();
    assert!(fixture.worker.lock().is_err());
    assert_eq!(fixture.worker.room().await.unwrap()["busy"], true);
    drop(other);
    assert_eq!(fixture.worker.room().await.unwrap()["busy"], false);
    // An admitted create takes its room before its VM exists, and the last address ends it.
    fixture.projection.lock().unwrap()["servers"][1]["desired"] = json!("running");
    let projection = fixture.projection.lock().unwrap().clone();
    let next = &projection["servers"][1];
    let mut binding = fixture.binding.clone();
    binding.server_id = uid(next, "id").unwrap();
    binding.address = fixture.worker.config.addresses[1];
    let store = &fixture.worker.store;
    store
        .write("bindings", binding.server_id, &binding)
        .unwrap();
    store
        .write("bindings", fixture.binding.server_id, &fixture.binding)
        .unwrap();
    let after = fixture.worker.room().await.unwrap();
    assert_eq!(after["storage_mib"], 0, "{before} {after}");
    assert!(after["memory_mib"].as_u64() < before["memory_mib"].as_u64());
}

#[tokio::test]
async fn interrupted_import_reconciles_running_vm_after_inactive_game_observation() {
    let mut fixture = Fixture::new().await;
    let job = fixture.import();
    std::fs::write(fixture.root.join("fail-poweroff"), "").unwrap();
    assert!(
        fixture
            .worker
            .import_server(&job, &fixture.binding, &fixture.server)
            .await
            .is_err()
    );
    assert!(fixture.calls().contains("\"import_finish\""));
    // Recreate the agent with the same persisted state after process/lease loss.
    let config = fixture.worker.config.clone();
    drop(fixture.worker);
    fixture.worker = Worker::new(config).unwrap();
    fixture.worker.observe().await.unwrap();
    let observed = fixture.observations.lock().unwrap().last().unwrap().clone();
    assert_eq!(observed["machine_observed"], "running");
    // Runtime observation reports an inactive game as unknown outside inspection.
    // Import retries must still reconcile this running VM using the stopped service.
    assert_eq!(observed["observed"], "unknown");
    fixture.server["observed"] = observed["observed"].clone();
    std::fs::remove_file(fixture.root.join("fail-poweroff")).unwrap();
    let result = fixture
        .worker
        .import_server(&job, &fixture.binding, &fixture.server)
        .await
        .unwrap();
    assert_eq!(result["verified"], true);
    let progress = fixture.progress.lock().unwrap();
    assert_eq!(progress.first().unwrap()["phase"], "receiving");
    assert_eq!(progress.last().unwrap()["phase"], "committing");
    assert_eq!(progress.last().unwrap()["bytes_done"], result["bytes"]);
    drop(progress);
    let instance: Value =
        serde_json::from_slice(&std::fs::read(fixture.root.join("instance.json")).unwrap())
            .unwrap();
    assert_eq!(instance["status"], "Stopped");
    let calls = fixture.calls();
    assert_eq!(calls.matches("\"import_finish\"").count(), 2);
    assert!(!calls.contains("\"/usr/local/lib/lkjmc/guest.py\", \"start\""));
}

#[tokio::test]
async fn import_requires_matching_barrier_and_stopped_service_before_transfer() {
    let mut fixture = Fixture::new().await;
    let job = fixture.import();
    for (key, value) in [
        ("desired", json!("running")),
        ("maintenance", json!(false)),
        ("import_job_id", json!(Uuid::new_v4())),
        ("maintenance_job_id", json!(Uuid::new_v4())),
        ("import_state", json!("verified")),
        ("import_runtime_ref", json!("changed")),
        ("inspection", json!({"id":Uuid::new_v4()})),
    ] {
        let mut server = fixture.server.clone();
        server[key] = value;
        assert!(
            fixture
                .worker
                .import_server(&job, &fixture.binding, &server)
                .await
                .is_err()
        );
        assert!(fixture.calls().is_empty());
    }
    // Even if stop reports success, verify the service before pushing a manifest.
    std::fs::write(fixture.root.join("game-active"), "").unwrap();
    assert!(
        fixture
            .worker
            .import_server(&job, &fixture.binding, &fixture.server)
            .await
            .is_err()
    );
    assert!(!fixture.calls().contains("\"push\""));
}

#[tokio::test]
async fn verified_import_upgrades_restored_or_previous_release_helper_before_release() {
    let mut fixture = Fixture::new().await;
    fixture.server["import_state"] = json!("verified");
    fixture.server["import_job_id"] = json!(Uuid::new_v4());
    std::fs::write(fixture.root.join("stale-helper"), "").unwrap();
    // The fake refuses all guarded calls until the real upgrade path supplies
    // current helper/policy bytes, then stops at the Minecraft start boundary.
    let error = fixture
        .worker
        .start(&fixture.binding, &fixture.server)
        .await
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("fixture reached Minecraft start"),
        "{error:#}"
    );
    let calls = fixture.calls();
    let upgrade = calls.find("\"python3\", \"-c\"").unwrap();
    let release = calls.find("\"import_release\"").unwrap();
    assert!(upgrade < release);
    assert_eq!(calls.matches("\"python3\", \"-c\"").count(), 1);
    assert!(!fixture.root.join("stale-helper").exists());
}

#[tokio::test]
async fn restoring_an_older_verified_import_reconciles_its_barrier_before_explicit_start() {
    let mut fixture = Fixture::new().await;
    let (job, backup, old_import) = fixture.snapshot(Some("verified"));
    fixture.server["import_state"] = json!("verified");
    fixture.server["import_job_id"] = json!(Uuid::new_v4());
    assert_ne!(fixture.server["import_job_id"], json!(old_import));
    let current = fixture
        .root
        .join("control/imports")
        .join(fixture.server["import_job_id"].as_str().unwrap());
    std::fs::create_dir_all(&current).unwrap();
    std::fs::write(
        current.join("receipt.json"),
        json!({"phase":"verified"}).to_string(),
    )
    .unwrap();
    std::fs::write(
        fixture.root.join("control/import-block.json"),
        json!({"job_id":fixture.server["import_job_id"]}).to_string(),
    )
    .unwrap();
    std::fs::write(fixture.root.join("snapshot-stale-helper"), "").unwrap();
    // Restore replay must reconcile the barrier even after it has been released
    // once. The snapshot itself always retains the old verified import barrier.
    for _ in 0..2 {
        let result = fixture
            .worker
            .restore(&job, &fixture.binding, &fixture.server, &backup)
            .await
            .unwrap();
        assert_eq!(result["observed"], "stopped");
        assert!(!fixture.root.join("control/import-block.json").exists());
        let instance: Value =
            serde_json::from_slice(&std::fs::read(fixture.root.join("instance.json")).unwrap())
                .unwrap();
        assert_eq!(instance["status"], "Stopped");
    }
    let calls = fixture.calls();
    assert!(!calls.contains("\"import_release\""));
    assert!(!calls.contains("\"/usr/local/lib/lkjmc/guest.py\", \"start\""));
    assert!(calls.find("\"import\"").unwrap() < calls.find("\"python3\", \"-c\"").unwrap());
    assert!(
        calls.find("\"python3\", \"-c\"").unwrap()
            < calls.find("\"import_restore_release\"").unwrap()
    );
    let error = fixture
        .worker
        .start(&fixture.binding, &fixture.server)
        .await
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("fixture reached Minecraft start"),
        "{error:#}"
    );
}

#[tokio::test]
async fn restore_preserves_unverified_barriers_and_powers_off_on_reconciliation_failure() {
    for phase in [Some("receiving"), Some("committing"), None] {
        let mut fixture = Fixture::new().await;
        let (job, backup, old_import) = fixture.snapshot(phase);
        fixture.server["import_state"] = json!("verified");
        fixture.server["import_job_id"] = json!(Uuid::new_v4());
        assert!(
            fixture
                .worker
                .restore(&job, &fixture.binding, &fixture.server, &backup)
                .await
                .is_err()
        );
        let marker: Value = serde_json::from_slice(
            &std::fs::read(fixture.root.join("control/import-block.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(marker["job_id"], json!(old_import));
        let instance: Value =
            serde_json::from_slice(&std::fs::read(fixture.root.join("instance.json")).unwrap())
                .unwrap();
        assert_eq!(instance["status"], "Stopped");
    }
}

#[tokio::test]
async fn restore_without_an_import_barrier_succeeds_but_pending_core_imports_are_rejected() {
    let mut fixture = Fixture::new().await;
    let (job, backup, _) = fixture.snapshot(Some("verified"));
    fixture.server["import_state"] = json!("pending");
    assert!(
        fixture
            .worker
            .restore(&job, &fixture.binding, &fixture.server, &backup)
            .await
            .is_err()
    );
    assert!(fixture.calls().is_empty());
    fixture.server["import_state"] = Value::Null;
    std::fs::remove_file(fixture.root.join("snapshot-control/import-block.json")).unwrap();
    fixture
        .worker
        .restore(&job, &fixture.binding, &fixture.server, &backup)
        .await
        .unwrap();
}

#[tokio::test]
async fn restore_never_boots_a_snapshot_without_the_disabled_autostart_marker() {
    let fixture = Fixture::new().await;
    let (job, backup, _) = fixture.snapshot(Some("verified"));
    std::fs::write(fixture.root.join("snapshot-no-helper"), "").unwrap();
    let error = fixture
        .worker
        .restore(&job, &fixture.binding, &fixture.server, &backup)
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains("disabled-autostart"),
        "{error:#}"
    );
    assert!(!fixture.calls().contains("\"start\""));
    assert!(fixture.root.join("control/import-block.json").exists());
}

#[tokio::test]
async fn restore_barrier_release_requires_the_reviewed_helper_and_policy() {
    let fixture = Fixture::new().await;
    fixture
        .worker
        .ensure_guest(&fixture.binding, &fixture.server)
        .await
        .unwrap();
    std::fs::write(fixture.root.join("stale-helper"), "").unwrap();
    assert!(
        fixture
            .worker
            .incus
            .helper(&fixture.binding, "import_restore_release", json!({}))
            .await
            .is_err()
    );
    let calls = fixture.calls();
    assert!(calls.contains("\"/usr/bin/sha256sum\""));
    assert!(!calls.contains("\"import_restore_release\""));
}

#[tokio::test]
async fn deletion_takes_final_backup_and_recovers_lost_delete_reply_without_a_guest() {
    for skip in [false, true] {
        let mut f = Fixture::new().await;
        let job_id = Uuid::new_v4();
        let backup = Uuid::new_v4();
        f.server["delete_job_id"] = json!(job_id);
        f.server["backup_limit_mib"] = json!(1024);
        f.server["capabilities"] = json!({"proxy_join":true,"vanilla_client":true,"bedrock":false,"direct_address":"old.example:25565"});
        let job = json!({"id":job_id,"payload":{"skip_backup":skip,"backup_id":if skip {Value::Null} else {json!(backup)}}});
        std::fs::write(
            f.worker.store.backups.join(format!("{backup}.tar.gz")),
            b"final backup bytes",
        )
        .unwrap();
        std::fs::write(f.root.join("fail-after-delete"), b"").unwrap();
        assert!(
            f.worker
                .delete_server(&job, &f.server, json!({}))
                .await
                .is_err()
        );
        let intent = f
            .worker
            .store
            .read::<Value>("deletions", f.binding.server_id)
            .unwrap()
            .unwrap();
        assert_eq!(intent["backup"].is_null(), skip);
        if !skip {
            assert_eq!(
                intent["backup"]["configuration"]["capabilities"],
                json!({"proxy_join":true,"vanilla_client":true,"bedrock":false})
            );
        }
        assert!(f.root.join("deleted").exists());
        let result = f
            .worker
            .delete_server(&job, &f.server, json!({}))
            .await
            .unwrap();
        assert_eq!(result["deleted"], true);
        assert!(
            f.worker
                .store
                .read::<Binding>("bindings", f.binding.server_id)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            f.worker
                .delete_server(&job, &f.server, json!({}))
                .await
                .unwrap(),
            result
        );
        assert_eq!(f.calls().matches("[\"delete\"").count(), 1);
    }
}

#[tokio::test]
async fn backup_finishes_and_stops_the_vm_when_the_game_cannot_start_again() {
    let mut f = Fixture::new().await;
    f.server["desired"] = json!("running");
    f.server["backup_limit_mib"] = json!(1024);
    f.projection.lock().unwrap()["servers"][0]["desired"] = json!("running");
    std::fs::write(f.root.join("exits-after-start"), b"").unwrap();
    let backup = Uuid::new_v4();
    let archives = &f.worker.store.backups;
    std::fs::write(archives.join(format!("{backup}.tar.gz")), b"backup bytes").unwrap();
    let job = json!({"id":Uuid::new_v4(),"payload":{"backup_id":backup}});
    let result = f
        .worker
        .backup(&job, &f.binding, &f.server)
        .await
        .expect("a verified backup must not wait for a game that cannot start");
    assert_eq!(result["effect"], "committed");
    assert_eq!(result["verified"], true);
    assert_eq!(result["resume_rolled_back"], true);
    assert!(result["resumed_settings_revision"].is_null());
    let instance: Value =
        serde_json::from_slice(&std::fs::read(f.root.join("instance.json")).unwrap()).unwrap();
    assert_eq!(instance["status"], "Stopped");
}

#[tokio::test]
async fn a_backup_without_room_fails_before_the_server_is_touched() {
    let mut f = Fixture::new().await;
    f.server["desired"] = json!("running");
    f.server["backup_limit_mib"] = json!(1024);
    f.projection.lock().unwrap()["servers"][0]["desired"] = json!("running");
    let backup = Uuid::new_v4();
    let job = json!({"id":Uuid::new_v4(),"payload":{"backup_id":backup}});
    // Each limit alone leaves too little for the 1024 MiB disk and its margin.
    for (archives, reserve) in [(2048, 0), (4096, u64::MAX / MIB)] {
        f.worker.config.max_archive_mib = archives;
        f.worker.config.pool_free_reserve_mib = reserve;
        let error = f
            .worker
            .backup(&job, &f.binding, &f.server)
            .await
            .unwrap_err();
        let failure = error.downcast_ref::<crate::incus::GuestFailure>().unwrap();
        assert!(failure.no_effect && failure.message.contains(NO_BACKUP_ROOM));
        assert!(
            !f.worker
                .store
                .backups
                .join(format!("{backup}.json"))
                .exists()
        );
        for effect in ["[\"stop\"", "\"create\"", "[\"export\"", "[\"start\""] {
            assert!(!f.calls().contains(effect), "{effect}: {}", f.calls());
        }
    }
    // An earlier attempt had stopped the server and made the snapshot: both are undone.
    // Starting it again needs the pool reserve, so only the archives are short here.
    f.worker.config.max_archive_mib = 2048;
    f.worker.config.pool_free_reserve_mib = 0;
    let checkpoint = f.worker.store.backup_receipt(backup);
    std::fs::write(&checkpoint, r#"{"resume":true}"#).unwrap();
    let snapshots = f.root.join("snapshots.json");
    std::fs::write(
        &snapshots,
        json!(["b-other", format!("b-{backup}")]).to_string(),
    )
    .unwrap();
    std::fs::write(f.root.join("exits-after-start"), b"").unwrap();
    let error = f
        .worker
        .backup(&job, &f.binding, &f.server)
        .await
        .unwrap_err();
    assert!(error.is::<crate::incus::GuestFailure>(), "{error:#}");
    assert_eq!(
        std::fs::read_to_string(&snapshots).unwrap(),
        r#"["b-other"]"#
    );
    assert!(f.calls().contains("[\"start\""));
    assert!(!checkpoint.exists());
}

#[tokio::test]
async fn backups_go_to_their_own_directory_only_while_it_is_there() {
    let mut f = Fixture::new().await;
    f.server["backup_limit_mib"] = json!(1024);
    f.worker.config.max_archive_mib = 4096;
    let backups = f.root.join("other-disk");
    f.worker.config.backup_dir = Some(backups.clone());
    f.worker.store.backups = backups.clone();
    std::fs::write(&f.worker.config.operations_lock, "").unwrap();
    assert_eq!(f.worker.room().await.unwrap()["backup_mib"], 0);
    let backup = Uuid::new_v4();
    let job = json!({"id":Uuid::new_v4(),"payload":{"backup_id":backup}});
    assert!(f.worker.backup(&job, &f.binding, &f.server).await.is_err());
    assert!(!backups.exists());
    std::fs::create_dir(&backups).unwrap();
    std::fs::set_permissions(&backups, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(f.worker.backup_room().unwrap(), 0);
    std::fs::set_permissions(&backups, std::fs::Permissions::from_mode(0o700)).unwrap();
    // Files beside the state no longer count against the archives.
    let large = f.worker.store.root.join("downloads/large");
    std::fs::File::create(&large)
        .unwrap()
        .set_len(4096 * MIB)
        .unwrap();
    let room = f.worker.room().await.unwrap()["backup_mib"]
        .as_u64()
        .unwrap();
    assert!((1024..=3072).contains(&room), "{room}");
    let result = f.worker.backup(&job, &f.binding, &f.server).await.unwrap();
    assert_eq!(result["verified"], true);
    let archive = backups.join(format!("{backup}.tar.gz"));
    assert_eq!(std::fs::read(archive).unwrap(), b"exported archive");
    let beside = std::fs::read_dir(f.worker.store.root.join("backups")).unwrap();
    assert_eq!(beside.count(), 1, "only the receipt");
    // They do count when a server starts.
    std::fs::remove_file(large).unwrap();
    // The disk goes away after a later backup has stopped the server: it is started again.
    let later = Uuid::new_v4();
    let receipt = f.worker.store.backup_receipt(later);
    std::fs::write(&receipt, r#"{"resume":true}"#).unwrap();
    std::fs::remove_dir_all(&backups).unwrap();
    f.projection.lock().unwrap()["servers"][0]["desired"] = json!("running");
    std::fs::write(f.root.join("exits-after-start"), b"").unwrap();
    let job = json!({"id":Uuid::new_v4(),"payload":{"backup_id":later}});
    assert!(f.worker.backup(&job, &f.binding, &f.server).await.is_err());
    assert!(f.calls().contains("[\"start\""));
    assert!(!receipt.exists());
}

#[tokio::test]
async fn a_deletion_whose_backup_has_no_room_leaves_the_server_running() {
    let mut f = Fixture::new().await;
    let job_id = Uuid::new_v4();
    f.server["delete_job_id"] = json!(job_id);
    f.server["backup_limit_mib"] = json!(1024);
    f.worker.incus.power(&f.binding, true).await.unwrap();
    let job = json!({"id":job_id,"payload":{"skip_backup":false,"backup_id":Uuid::new_v4()}});
    let error = f
        .worker
        .delete_server(&job, &f.server, json!({}))
        .await
        .unwrap_err();
    assert!(error.is::<crate::incus::GuestFailure>(), "{error:#}");
    assert!(!f.calls().contains("[\"stop\""));
    assert!(!f.root.join("deleted").exists());
}

#[tokio::test]
async fn absent_guest_without_deletion_intent_is_never_assumed_deleted() {
    let mut f = Fixture::new().await;
    let job_id = Uuid::new_v4();
    f.server["delete_job_id"] = json!(job_id);
    std::fs::write(f.root.join("deleted"), b"").unwrap();
    let job = json!({"id":job_id,"payload":{"skip_backup":true}});
    assert!(
        f.worker
            .delete_server(&job, &f.server, json!({}))
            .await
            .is_err()
    );
    assert!(!f.calls().contains("[\"delete\""));
}

#[tokio::test]
async fn restore_imports_once_recovers_lost_reply_and_refuses_original_or_unowned_guest() {
    let f = Fixture::new().await;
    let (job, backup, _) = f.snapshot(Some("verified"));
    std::fs::write(f.root.join("fail-after-import"), b"").unwrap();
    assert!(
        f.worker
            .restore(&job, &f.binding, &f.server, &backup)
            .await
            .is_err()
    );
    let result = f
        .worker
        .restore(&job, &f.binding, &f.server, &backup)
        .await
        .unwrap();
    assert_eq!(result["restored_new"], true);
    assert_eq!(f.calls().matches("[\"import\"").count(), 1);
    assert!(!f.calls().contains("\"snapshot\", \"restore\""));
    let mut wrong = job.clone();
    wrong["payload"]["source_server_id"] = json!(f.binding.server_id);
    assert!(
        f.worker
            .restore(&wrong, &f.binding, &f.server, &backup)
            .await
            .is_err()
    );
    let mut instance: Value =
        serde_json::from_slice(&std::fs::read(f.root.join("instance.json")).unwrap()).unwrap();
    instance["expanded_config"]["user.lkjmc.restore-job"] = json!(Uuid::new_v4());
    std::fs::write(f.root.join("instance.json"), instance.to_string()).unwrap();
    assert!(
        f.worker
            .restore(&job, &f.binding, &f.server, &backup)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_restore_that_does_not_fit_is_declined_before_anything_is_written() {
    let mut f = Fixture::new().await;
    std::fs::write(&f.worker.config.operations_lock, "").unwrap();
    let backup = Uuid::new_v4();
    let archive = f.worker.store.backups.join(format!("{backup}.tar.gz"));
    let free = capacity::free_bytes(&f.root).unwrap() as u64;
    let length = |bytes: u64| {
        std::fs::File::create(&archive)
            .unwrap()
            .set_len(bytes)
            .unwrap()
    };
    let job = json!({"id":Uuid::new_v4(),"kind":"server.restore","payload":{"backup_id":backup}});
    let new = json!({"id":Uuid::new_v4(),"kind":"custom","desired":"stopped",
        "memory_mib":128,"cpu_millis":1000,"storage_mib":1024});
    length(MIB);
    f.worker.decline_restore(&job, &new).unwrap();
    let room = f.worker.room().await.unwrap()["restore_mib"]
        .as_u64()
        .unwrap();
    assert!(room > 0 && room < free / MIB, "{room}");
    // The archive would fit, but not beside what the system disk must keep free.
    // Then the archive fits, but the guest pool would go below its reserve.
    for (bytes, reserve) in [(free - 1024 * MIB, 0), (MIB, free / MIB)] {
        length(bytes);
        f.worker.config.pool_free_reserve_mib = reserve;
        let error = f.worker.decline_restore(&job, &new).unwrap_err();
        let failure = error.downcast_ref::<crate::incus::GuestFailure>().unwrap();
        assert!(failure.no_effect && failure.message.contains(NO_RESTORE_ROOM));
    }
    assert!(!f.calls().contains("[\"import\""));
    // After an earlier attempt nothing proves that there was no effect: the job goes on.
    f.worker.decline_restore(&job, &f.server).unwrap();
    // An unknown directory is never taken for room.
    f.worker.config.pool_free_reserve_mib = 0;
    f.worker.config.import_dir = f.root.join("missing");
    assert!(f.worker.decline_restore(&job, &new).is_err());
    assert!(f.worker.room().await.unwrap()["restore_mib"].is_null());
}

#[tokio::test]
async fn a_disk_that_filled_up_since_the_check_stops_the_import() {
    let mut f = Fixture::new().await;
    let (job, backup, _) = f.snapshot(Some("verified"));
    f.worker.config.import_dir = f.root.join("missing");
    assert!(
        f.worker
            .restore(&job, &f.binding, &f.server, &backup)
            .await
            .is_err()
    );
    assert!(!f.calls().contains("[\"import\""));
}

#[test]
fn ignored_properties_become_game_rules_from_1_21_9() {
    let properties = json!({"pvp":"false","spawn-monsters":"true","allow-nether":"false",
        "difficulty":"hard","hardcore":"maybe"});
    // Before 1.21.9 the server properties still work; unknown versions send nothing.
    for version in [
        "1.21.8",
        "1.20.1",
        "1.19.4",
        "",
        "1.21.11-rc1",
        "26",
        "1.2.3.4",
    ] {
        assert!(
            game_rule_lines(version, &properties).is_empty(),
            "{version}"
        );
    }
    let camel = game_rule_lines("1.21.9", &properties);
    assert_eq!(camel.len(), 9);
    assert_eq!(camel[0], "gamerule pvp false");
    assert_eq!(
        camel[1],
        "execute in minecraft:the_nether run gamerule pvp false"
    );
    assert_eq!(camel[3], "gamerule spawnMonsters true");
    assert_eq!(
        camel[8],
        "execute in minecraft:the_end run gamerule allowEnteringNetherUsingPortals false"
    );
    for version in ["1.21.11", "26.1.2", "26.2", "26.3"] {
        let lines = game_rule_lines(version, &properties);
        assert_eq!(lines[0], "gamerule pvp false", "{version}");
        assert_eq!(lines[3], "gamerule spawn_monsters true", "{version}");
        assert_eq!(
            lines[6], "gamerule allow_entering_nether_using_portals false",
            "{version}"
        );
    }
    // Only saved boolean values are asserted; a rule left unsaved keeps the world's value.
    assert_eq!(
        game_rule_lines("1.21.11", &json!({"pvp":"true"})),
        [
            "gamerule pvp true",
            "execute in minecraft:the_nether run gamerule pvp true",
            "execute in minecraft:the_end run gamerule pvp true"
        ]
    );
    assert!(game_rule_lines("1.21.11", &json!({"pvp":"maybe"})).is_empty());
    assert!(game_rule_lines("1.21.11", &Value::Null).is_empty());
    // Every line stays a single console line within the guest's limit.
    assert!(camel.iter().all(|l| l.len() < 4096 && !l.contains('\n')));
}
