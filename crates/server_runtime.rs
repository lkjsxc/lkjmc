//! Shared, immutable runtime contract used by Core and the host agent.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Snapshot only verified ingress grants and their restrictions, never an address allocation.
pub fn legacy_ingress_capabilities(capabilities: &Value) -> Value {
    let mut snapshot = json!({});
    for key in [
        "proxy_join",
        "vanilla_client",
        "bedrock",
        "requires_client_mods",
        "connection_mode",
    ] {
        if let Some(value) = capabilities.get(key) {
            snapshot[key] = value.clone();
        }
    }
    snapshot
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Runtime {
    pub software: String,
    /// Minecraft version, never a moving version selector.
    pub version: String,
    #[serde(default)]
    pub loader_version: Option<String>,
    pub java: u32,
    pub url: String,
    pub sha256: String,
    #[serde(default)]
    pub launch: Launch,
    #[serde(default)]
    pub memory_profile: MemoryProfile,
    #[serde(default)]
    pub startup: StartupClass,
    #[serde(default)]
    pub required_client_mods: bool,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub modpack: Option<Modpack>,
    /// Additional pinned runtime components, e.g. FabricProxy-Lite.
    #[serde(default)]
    pub components: Vec<Component>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Modpack {
    pub name: String,
    pub version: String,
    pub url: Option<String>,
}
impl Modpack {
    pub fn listing(&self) -> Value {
        json!({"name":self.name,"version":self.version,"link":self.url})
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Component {
    pub path: String,
    pub url: String,
    pub sha256: String,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Launch {
    #[default]
    Jar,
    Fabric,
    Argfile {
        path: String,
    },
}
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MemoryProfile {
    #[default]
    Standard,
    Large,
    Modpack,
}
impl MemoryProfile {
    pub fn memory_mib(self) -> u32 {
        match self {
            Self::Standard => 4096,
            Self::Large => 8192,
            Self::Modpack => 12288,
        }
    }
    pub fn cpu_millis(self) -> u32 {
        match self {
            Self::Standard => 2000,
            Self::Large => 4000,
            Self::Modpack => 6000,
        }
    }
    pub fn idle_seconds(self) -> u32 {
        if self == Self::Modpack { 1800 } else { 600 }
    }
}
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StartupClass {
    #[default]
    Standard,
    Modded,
}
impl StartupClass {
    pub fn timeout_seconds(self) -> u64 {
        match self {
            Self::Standard => 180,
            Self::Modded => 600,
        }
    }
}
#[derive(Debug, PartialEq, Eq)]
pub enum StartupState {
    Starting,
    Ready,
    Failed,
    TimedOut,
}
impl StartupClass {
    pub fn state(self, elapsed_seconds: u64, active: bool, ready: bool) -> StartupState {
        if !active {
            StartupState::Failed
        } else if ready {
            StartupState::Ready
        } else if elapsed_seconds >= self.timeout_seconds() {
            StartupState::TimedOut
        } else {
            StartupState::Starting
        }
    }
}

pub fn heap_mib(memory: u32) -> u32 {
    memory.saturating_sub(1024.max((memory * 15).div_ceil(100)))
}
fn token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
}
pub fn artifact(url: &str, hash: &str) -> Result<()> {
    let url = reqwest::Url::parse(url)?;
    ensure!(
        url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none(),
        "Artifacts require public HTTPS URLs"
    );
    ensure!(
        matches!(
            url.host_str(),
            Some(
                "fill-data.papermc.io"
                    | "api.purpurmc.org"
                    | "maven.fabricmc.net"
                    | "meta.fabricmc.net"
                    | "maven.minecraftforge.net"
                    | "maven.neoforged.net"
                    | "cdn.modrinth.com"
            )
        ),
        "Runtime artifacts must use official release sources"
    );
    ensure!(
        !url.path().to_ascii_lowercase().contains("latest")
            && !url.path().to_ascii_lowercase().contains("snapshot"),
        "Moving runtime artifacts are forbidden"
    );
    ensure!(
        hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) && hash != "0".repeat(64),
        "Artifact requires SHA256"
    );
    Ok(())
}
impl Runtime {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            token(&self.version) && self.loader_version.as_deref().is_none_or(token),
            "Invalid runtime version"
        );
        ensure!(
            [17, 21, 25].contains(&self.java),
            "Unsupported runtime Java major"
        );
        if self.version.starts_with("26.") {
            ensure!(self.java == 25, "Minecraft 26.x requires Java 25");
        }
        if self.version.starts_with("1.21") {
            ensure!(self.java == 21, "Minecraft 1.21 presets use Java 21");
        }
        artifact(&self.url, &self.sha256)?;
        let loader = self.loader_version.as_deref().unwrap_or("");
        let source = reqwest::Url::parse(&self.url)?;
        match self.software.as_str() {
            "paper" | "folia" => {
                ensure!(
                    source.host_str() == Some("fill-data.papermc.io")
                        && source.path().contains(&self.sha256)
                        && source.path().rsplit('/').next().is_some_and(|name| {
                            if loader.is_empty() {
                                name.starts_with(&format!("{}-{}-", self.software, self.version))
                                    && name.ends_with(".jar")
                            } else {
                                name == format!("{}-{}-{loader}.jar", self.software, self.version)
                            }
                        }),
                    "Paper-family artifact differs from the pinned build"
                )
            }
            "purpur" => ensure!(
                !loader.is_empty()
                    && self.url
                        == format!(
                            "https://api.purpurmc.org/v2/purpur/{}/{loader}/download",
                            self.version
                        ),
                "Purpur artifact differs from the pinned build"
            ),
            "fabric" => ensure!(
                source.host_str() == Some("maven.fabricmc.net")
                    && source.path().starts_with("/net/fabricmc/fabric-installer/")
                    && source.path().ends_with(".jar"),
                "Fabric requires a pinned official installer"
            ),
            "forge" => {
                ensure!(
                    self.java == 17 && self.version == "1.20.1",
                    "This Forge runtime supports Minecraft 1.20.1 on Java 17"
                );
                ensure!(
                    self.url
                        == format!(
                            "https://maven.minecraftforge.net/net/minecraftforge/forge/{}-{loader}/forge-{}-{loader}-installer.jar",
                            self.version, self.version
                        ),
                    "Forge installer differs from the pinned coordinate"
                );
            }
            "neoforge" => ensure!(
                self.url
                    == format!(
                        "https://maven.neoforged.net/releases/net/neoforged/neoforge/{loader}/neoforge-{loader}-installer.jar"
                    ),
                "NeoForge installer differs from the pinned coordinate"
            ),
            _ => {}
        }
        match self.software.as_str() {
            "paper" | "purpur" | "folia" => {
                ensure!(
                    self.launch == Launch::Jar && !self.required_client_mods,
                    "Paper-family runtimes use jar launch and vanilla clients"
                );
            }
            "fabric" => ensure!(
                !loader.is_empty() && self.launch == Launch::Fabric,
                "Fabric needs a pinned loader and Fabric launch"
            ),
            "forge" | "neoforge" => {
                let coordinate = if self.software == "forge" {
                    format!("net/minecraftforge/forge/{}-{loader}", self.version)
                } else {
                    format!("net/neoforged/neoforge/{loader}")
                };
                ensure!(
                    !loader.is_empty()
                        && self.launch
                            == Launch::Argfile {
                                path: format!("libraries/{coordinate}/unix_args.txt")
                            },
                    "Loader argfile must match the pinned coordinate"
                );
                ensure!(
                    self.required_client_mods && self.startup == StartupClass::Modded,
                    "Forge-family runtimes require client mods and a modded startup deadline"
                );
            }
            _ => anyhow::bail!("Unsupported runtime kind"),
        }
        ensure!(
            !self.required_client_mods || self.startup == StartupClass::Modded,
            "Client modpacks require a modded startup deadline"
        );
        ensure!(
            self.software != "forge" || self.memory_profile == MemoryProfile::Modpack,
            "Forge packs require the 12 GiB memory profile"
        );
        if self.software == "fabric" && !self.required_client_mods {
            ensure!(
                self.components
                    .iter()
                    .any(|c| c.path == "mods/FabricProxy-Lite.jar"),
                "Proxy Fabric requires a pinned FabricProxy-Lite component"
            );
        }
        let mut paths = std::collections::BTreeSet::new();
        for component in &self.components {
            ensure!(
                component.path.starts_with("mods/")
                    && component.path.ends_with(".jar")
                    && component.path.split('/').count() == 2
                    && token(component.path.trim_start_matches("mods/"))
                    && paths.insert(&component.path),
                "Invalid or duplicate runtime component path"
            );
            artifact(&component.url, &component.sha256)?;
        }
        ensure!(
            self.description.len() <= 2048 && self.category.len() <= 64,
            "Runtime metadata is too long"
        );
        if let Some(pack) = &self.modpack {
            ensure!(
                !pack.name.is_empty() && pack.name.len() <= 200 && token(&pack.version),
                "Modpack needs a name and exact version"
            );
            if let Some(url) = &pack.url {
                ensure!(
                    reqwest::Url::parse(url)?.scheme() == "https",
                    "Modpack reference requires HTTPS"
                );
            }
        }
        Ok(())
    }
    /// argv, never a shell command. All argument-file paths come from validation.
    pub fn command(&self, memory: u32) -> Result<Vec<String>> {
        self.validate()?;
        ensure!(
            memory >= self.memory_profile.memory_mib(),
            "Runtime memory profile is undersized"
        );
        let mut args = vec![
            format!("/opt/lkjmc/java/{}/bin/java", self.java),
            "-Duser.timezone=UTC".into(),
            "-Xms1024M".into(),
            format!("-Xmx{}M", heap_mib(memory)),
        ];
        match &self.launch {
            Launch::Jar => args.extend(["-jar".into(), "server.jar".into()]),
            Launch::Fabric => args.extend(["-jar".into(), "fabric-server-launch.jar".into()]),
            Launch::Argfile { path } => args.push(format!("@{path}")),
        }
        args.push("nogui".into());
        Ok(args)
    }
    pub fn reference(&self) -> String {
        format!(
            "{}:{}:{}",
            self.software,
            self.version,
            self.loader_version.as_deref().unwrap_or("")
        )
    }
    pub fn capabilities(&self) -> Value {
        let proxy = !self.required_client_mods;
        json!({"loader":self.software,"loader_version":self.loader_version,"min_version":self.version,
            "version_range":if self.required_client_mods {json!({"min":self.version,"max":self.version})} else {Value::Null},"vanilla_client":proxy,"requires_client_mods":self.required_client_mods,"modpack":self.modpack.as_ref().map(Modpack::listing),
            "description":self.description,"category":self.category,"direct_address":null,
            // Every proxied server is reached through the one shared proxy, whose pinned Geyser and
            // Via translate both Bedrock and other Java versions to this runtime's version.
            "proxy_join":proxy,"bedrock":proxy,"protocol_translation":proxy,"official_progression":false,"isolated_vm":true,
            "memory_profile":self.memory_profile,"default_idle_seconds":if self.required_client_mods {1800}else{self.memory_profile.idle_seconds()},"java":self.java,"startup_class":self.startup,"startup_timeout_seconds":self.startup.timeout_seconds()})
    }
}
pub fn validate_catalog(values: &[Runtime]) -> Result<()> {
    let mut keys = std::collections::BTreeSet::new();
    for value in values {
        value.validate()?;
        ensure!(
            keys.insert((&value.software, &value.version, &value.loader_version)),
            "Duplicated runtime descriptor"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn legacy_snapshot_preserves_grants_and_restrictions_without_allocations() {
        use super::*;
        assert_eq!(legacy_ingress_capabilities(&Value::Null), json!({}));
        for granted in [true, false] {
            let expected = json!({"proxy_join":granted,"vanilla_client":granted,"bedrock":granted,"requires_client_mods":true,"connection_mode":"direct"});
            let mut source = expected.clone();
            source["direct_address"] = json!("old.example:25565");
            source["official_progression"] = json!(true);
            assert_eq!(legacy_ingress_capabilities(&source), expected);
        }
    }

    use super::*;
    fn catalog() -> Vec<Runtime> {
        serde_json::from_str(include_str!("../ops/server-runtimes.lock.json")).unwrap()
    }
    #[test]
    fn pinned_inventory_and_commands() {
        let values = catalog();
        validate_catalog(&values).unwrap();
        for value in &values {
            let command = value.command(value.memory_profile.memory_mib()).unwrap();
            assert_eq!(
                command[0],
                format!("/opt/lkjmc/java/{}/bin/java", value.java)
            );
            assert_eq!(command.last().unwrap(), "nogui");
            match &value.launch {
                Launch::Jar => assert!(command.contains(&"server.jar".into())),
                Launch::Fabric => assert!(command.contains(&"fabric-server-launch.jar".into())),
                Launch::Argfile { path } => {
                    assert!(command.contains(&format!("@{path}")));
                    assert!(!command.contains(&"-jar".into()));
                }
            }
        }
        for (kind, mc, loader, java) in [
            ("paper", "1.21.4", "232", 21),
            ("paper", "1.21.8", "60", 21),
            ("paper", "1.21.11", "116", 21),
            ("paper", "1.21.11", "130", 21),
            ("paper", "1.21.11", "132", 21),
            ("paper", "26.2", "129", 25),
            ("purpur", "26.2", "2633", 25),
            ("purpur", "26.3", "2637", 25),
            ("folia", "1.21.8", "6", 21),
            ("folia", "1.21.11", "14", 21),
            ("fabric", "1.19.4", "0.19.3", 21),
            ("fabric", "26.1.2", "0.20.1", 25),
            ("forge", "1.20.1", "47.4.10", 17),
            ("neoforge", "1.21.1", "21.1.265", 21),
        ] {
            assert!(values.iter().any(|r| r.software == kind
                && r.version == mc
                && r.loader_version.as_deref() == Some(loader)
                && r.java == java));
        }
        assert_eq!(heap_mib(12288), 10444);
        assert_eq!(MemoryProfile::Modpack.idle_seconds(), 1800);
    }
    #[test]
    fn every_proxied_runtime_admits_bedrock_and_other_java_versions() {
        for runtime in catalog() {
            let capabilities = runtime.capabilities();
            assert_eq!(capabilities["proxy_join"], !runtime.required_client_mods);
            assert_eq!(
                capabilities["vanilla_client"],
                !runtime.required_client_mods
            );
            for key in ["bedrock", "protocol_translation"] {
                assert_eq!(
                    capabilities[key],
                    capabilities["proxy_join"],
                    "{}",
                    runtime.reference()
                );
            }
        }
    }
    #[test]
    fn modded_startup_waits_minutes_and_has_a_finite_deadline() {
        assert_eq!(
            StartupClass::Modded.state(300, true, false),
            StartupState::Starting
        );
        assert_eq!(
            StartupClass::Modded.state(599, true, false),
            StartupState::Starting
        );
        assert_eq!(
            StartupClass::Modded.state(600, true, false),
            StartupState::TimedOut
        );
        assert_eq!(
            StartupClass::Standard.state(180, true, false),
            StartupState::TimedOut
        );
        assert_eq!(
            StartupClass::Modded.state(300, true, true),
            StartupState::Ready
        );
        assert_eq!(
            StartupClass::Modded.state(10, false, false),
            StartupState::Failed
        );
    }
    #[test]
    fn reject_invalid_descriptors_and_moving_artifacts() {
        let mut value = catalog()
            .into_iter()
            .find(|r| r.software == "forge")
            .unwrap();
        assert!(value.command(4096).is_err());
        value.launch = Launch::Argfile {
            path: "../../evil".into(),
        };
        assert!(value.validate().is_err());
        for url in [
            "http://maven.fabricmc.net/x.jar",
            "https://maven.fabricmc.net/latest/server.jar",
            "https://maven.fabricmc.net/a-SNAPSHOT.jar",
            "https://user:pass@maven.fabricmc.net/a.jar",
            "https://example.com/a.jar",
        ] {
            assert!(artifact(url, &"a".repeat(64)).is_err());
        }
        let mut values = catalog();
        values.push(values[0].clone());
        assert!(validate_catalog(&values).is_err());
        let mut value = values[0].clone();
        value.java = 8;
        assert!(value.validate().is_err());
    }
}
