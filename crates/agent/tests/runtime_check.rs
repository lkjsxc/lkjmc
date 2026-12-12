//! Exercise the agent shipped in the release, with only rendered arrays and an image tree.
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::PathBuf,
    process::{Command, Output},
};
use uuid::Uuid;

fn agent() -> Command {
    let mut process = Command::new(env!("CARGO_BIN_EXE_lkjmc-agent"));
    process.env("TOKIO_WORKER_THREADS", "1");
    process
}

fn catalog() -> Vec<Value> {
    serde_json::from_str(include_str!("../../../ops/server-runtimes.lock.json")).unwrap()
}

struct Fixture(PathBuf);

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("lkjmc-runtimes-{}", Uuid::new_v4()));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("guest")).unwrap();
        Self(root)
    }

    fn java(&self, major: u32) -> PathBuf {
        let file = self
            .0
            .join(format!("guest/opt/lkjmc/java/{major}/bin/java"));
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "fixture, never executed").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        file
    }

    fn write(&self, name: &str, rows: &[Value]) {
        fs::write(self.0.join(name), serde_json::to_vec(rows).unwrap()).unwrap();
    }

    fn check(&self) -> Output {
        agent()
            .current_dir(&self.0)
            .args([
                "check-runtimes",
                "--core-presets",
                "core.json",
                "--host-presets",
                "host.json",
                "--guest-root",
                "guest",
            ])
            .output()
            .unwrap()
    }

    fn rejects(&self, reason: &str) {
        let output = self.check();
        assert!(!output.status.success());
        let message = String::from_utf8(output.stderr).unwrap();
        assert!(message.contains(reason), "{message}");
    }
}

#[test]
fn all_offers_match_independent_of_order_and_optional_defaults() {
    let fixture = Fixture::new();
    let mut rows = catalog();
    fixture.write("host.json", &rows);
    rows.reverse();
    fixture.write("core.json", &rows);
    for major in [17, 21, 25] {
        fixture.java(major);
    }
    let result = fixture.check();
    assert!(result.status.success(), "{result:?}");
    assert!(
        String::from_utf8(result.stdout)
            .unwrap()
            .contains(&format!("Verified {} Core offers", rows.len()))
    );

    // A host may retain additional builds. Only offered runtimes need Java here.
    let mut paper = rows
        .into_iter()
        .find(|r| r["software"] == "paper" && r["java"] == 21)
        .unwrap();
    paper.as_object_mut().unwrap().remove("memory_profile");
    fixture.write("core.json", &[paper]);
    fs::remove_file(fixture.java(25)).unwrap();
    assert!(fixture.check().status.success());
}

#[test]
fn explicit_check_rejects_missing_empty_or_invalid_inputs() {
    let fixture = Fixture::new();
    let rows = catalog();
    fixture.rejects("Invalid Core presets");
    fixture.write("core.json", &[]);
    fixture.rejects("Empty runtime catalogue");
    fixture.write("core.json", &rows);
    fixture.rejects("Invalid host presets");
    fixture.write("host.json", &[]);
    fixture.rejects("Empty runtime catalogue");
    fixture.write("host.json", &[rows[0].clone(), rows[0].clone()]);
    fixture.rejects("Duplicated runtime descriptor");
    let mut invalid = rows.clone();
    invalid[0]["sha256"] = json!("invalid");
    fixture.write("host.json", &invalid);
    fixture.write("core.json", &invalid);
    fixture.rejects("Artifact requires SHA256");
    fixture.write("core.json", &rows);
    fixture.write("host.json", &rows);
    fs::remove_dir(fixture.0.join("guest")).unwrap();
    fixture.rejects("Missing guest root");
}

#[test]
fn same_version_does_not_cover_another_build_or_descriptor() {
    let fixture = Fixture::new();
    let mut rows = catalog();
    let index = rows
        .iter()
        .position(|r| {
            r["software"] == "paper" && r["version"] == "1.21.11" && r["loader_version"] == "130"
        })
        .unwrap();
    let mut selected = rows.remove(index);
    fixture.write("core.json", std::slice::from_ref(&selected));
    fixture.write("host.json", &rows);
    fixture.java(21);
    fixture.rejects("Host is missing paper:1.21.11:130");
    selected["memory_profile"] = json!("large");
    rows.push(selected);
    fixture.write("host.json", &rows);
    fixture.rejects("Host descriptor differs for paper:1.21.11:130");
}

#[test]
fn guest_java_must_be_executable_inside_the_image() {
    let fixture = Fixture::new();
    let rows = catalog();
    fixture.write("core.json", &rows);
    fixture.write("host.json", &rows);
    fixture.java(17);
    fixture.java(21);
    let problem = "Guest requires executable /opt/lkjmc/java/25/bin/java";
    fixture.rejects(problem);
    let file = fixture.java(25);
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    fixture.rejects(problem);
    fs::remove_file(&file).unwrap();
    symlink(std::env::current_exe().unwrap(), &file).unwrap();
    fixture.rejects(problem);
}
