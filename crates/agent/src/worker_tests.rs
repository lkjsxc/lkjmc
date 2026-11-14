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
        let projection = json!({"servers":servers}).to_string();
        let observations = Arc::new(Mutex::new(Vec::new()));
        let received = observations.clone();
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
                let body = if observation {
                    received.lock().unwrap().push(
                        serde_json::from_slice(&request[header_end..header_end + length]).unwrap(),
                    );
                    "{}"
                } else {
                    assert!(request.starts_with(b"GET /internal/v1/projection "));
                    &projection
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
        let config: Config = serde_json::from_value(json!({
            "core_url":origin,"core_address":null,"credential_file":token,"state_dir":root.join("state"),
            "operations_lock":root.join("operations.lock"),"management_manifest":null,"incus":binary,
            "tenant_project":"fixture","tenant_profile":"fixture","tenant_network":"fixture","tenant_acl":"fixture",
            "tenant_gateway":"127.0.0.1","proxy_addresses":[],"monitor_addresses":[],"storage_pool":"fixture",
            "storage_pool_path":root,"image_fingerprint":"fixture","forwarding_secret_file":token,
            "addresses":["127.0.0.2","127.0.0.3"],"max_tenant_vms":2,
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
            _runtime: FixtureRuntime { root, core },
        }
    }

    fn calls(&self) -> String {
        std::fs::read_to_string(self.root.join("calls")).unwrap_or_default()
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
async fn interrupted_import_reconciles_running_vm_after_starting_observation() {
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
    assert_eq!(observed["observed"], "starting");
    fixture.server["observed"] = observed["observed"].clone();
    std::fs::remove_file(fixture.root.join("fail-poweroff")).unwrap();
    let result = fixture
        .worker
        .import_server(&job, &fixture.binding, &fixture.server)
        .await
        .unwrap();
    assert_eq!(result["verified"], true);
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
