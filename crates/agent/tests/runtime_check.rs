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
        self.run(agent().arg("check-runtimes"))
    }

    fn check_paper(&self) -> Output {
        self.run(
            Command::new("python3")
                .arg(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../scripts/check_paper_runtimes.py"
                ))
                .args(["--agent", env!("CARGO_BIN_EXE_lkjmc-agent")])
                .env("TOKIO_WORKER_THREADS", "1"),
        )
    }

    fn run(&self, command: &mut Command) -> Output {
        command
            .current_dir(&self.0)
            .args([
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
        assert_rejected(self.check(), reason);
    }
}

fn assert_rejected(output: Output, reason: &str) {
    assert!(!output.status.success(), "{output:?}");
    let message = String::from_utf8(output.stderr).unwrap();
    assert!(message.contains(reason), "{message}");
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

#[test]
fn staged_paper_check_requires_each_reviewed_build_and_checks_other_offers() {
    let fixture = Fixture::new();
    let mut rows: Vec<_> = catalog()
        .into_iter()
        .filter(|r| r["software"] == "paper" || r["software"] == "forge")
        .collect();
    // The legacy offer shares 132's JAR, but cannot satisfy an explicit build request.
    let mut legacy = rows
        .iter()
        .find(|r| r["version"] == "1.21.11" && r["loader_version"] == "132")
        .unwrap()
        .clone();
    legacy.as_object_mut().unwrap().remove("loader_version");
    rows.insert(0, legacy);
    // The two renderers can agree on metadata different from the public lock.
    let paper = rows.iter_mut().find(|r| r["version"] == "26.2").unwrap();
    paper.as_object_mut().unwrap().remove("category");
    fixture.write("core.json", &rows);
    rows.reverse();
    fixture.write("host.json", &rows);
    fixture.java(21);
    fixture.java(25);
    assert_rejected(fixture.check_paper(), "/java/17/bin/java");
    fixture.java(17);
    let result = fixture.check_paper();
    assert!(result.status.success(), "{result:?}");

    let agree_but_reject = |changed: &[Value], reason: &str| {
        fixture.write("core.json", changed);
        fixture.write("host.json", changed);
        assert!(fixture.check().status.success());
        assert_rejected(fixture.check_paper(), reason);
    };
    for (version, build) in [
        ("1.21.4", "232"),
        ("1.21.11", "130"),
        ("1.21.11", "132"),
        ("26.2", "129"),
    ] {
        let mut changed = rows.clone();
        let i = changed
            .iter()
            .position(|r| {
                r["software"] == "paper" && r["version"] == version && r["loader_version"] == build
            })
            .unwrap();
        let mut paper = changed.remove(i);
        let key = format!("paper:{version}:{build}");
        assert!(String::from_utf8_lossy(&result.stdout).contains(&key));
        fixture.write("core.json", &rows);
        fixture.write("host.json", &changed);
        assert_rejected(fixture.check_paper(), &format!("Host is missing {key}"));
        agree_but_reject(&changed, &format!("Missing Core offer {key}"));

        let hash = "a".repeat(64);
        let url = paper["url"].as_str().unwrap();
        paper["url"] = json!(url.replace(paper["sha256"].as_str().unwrap(), &hash));
        paper["sha256"] = json!(hash);
        changed.push(paper);
        agree_but_reject(&changed, &format!("pin differs for {key}"));
    }
    fs::remove_file(fixture.0.join("host.json")).unwrap();
    fs::hard_link(fixture.0.join("core.json"), fixture.0.join("host.json")).unwrap();
    assert_rejected(fixture.check_paper(), "independent Core and host exports");
}

#[test]
fn guest_java_links_resolve_inside_the_guest_root() {
    let fixture = Fixture::new();
    let rows = catalog();
    fixture.write("core.json", &rows);
    fixture.write("host.json", &rows);
    fixture.java(17);
    fixture.java(21);
    let problem = "Guest requires executable /opt/lkjmc/java/25/bin/java";
    // The real image links each Java major to an absolute distribution path.
    let jdk = fixture.0.join("guest/usr/lib/jvm/jdk-25/bin/java");
    fs::create_dir_all(jdk.parent().unwrap()).unwrap();
    fs::write(&jdk, "fixture, never executed").unwrap();
    fs::set_permissions(&jdk, fs::Permissions::from_mode(0o755)).unwrap();
    let link = fixture.0.join("guest/opt/lkjmc/java/25");
    symlink("/usr/lib/jvm/jdk-25", &link).unwrap();
    let output = fixture.check();
    assert!(output.status.success(), "{output:?}");
    // `..` stops at the guest root instead of reaching the build host.
    fs::remove_file(&link).unwrap();
    symlink("../../../../../../../../usr/lib/jvm/jdk-25", &link).unwrap();
    let output = fixture.check();
    assert!(output.status.success(), "{output:?}");
    // The same absolute target missing from the image is rejected even if the host has it.
    fs::remove_dir_all(fixture.0.join("guest/usr")).unwrap();
    fixture.rejects(problem);
    // A link loop is rejected, not followed forever.
    fs::remove_file(&link).unwrap();
    symlink("/opt/lkjmc/java/25", &link).unwrap();
    fixture.rejects(problem);
}
