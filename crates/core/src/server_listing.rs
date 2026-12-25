//! Directory presentation of a server: what a player needs to know before joining.
//!
//! The values live in the server's `capabilities` object, which hosts and adapters already merge
//! into, so no migration is needed. Everything is sanitised here once, so the Web and the
//! Minecraft adapters can show it without re-validating player-facing text.
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;

/// SQL for a server row aliased `s`: true when it is an imported custom server that shares its
/// name with the official server. The official server took over the name of an older server that
/// was later imported as an ordinary tenant (lkjmcsmp, 2026-11-17); without this the two entries
/// read the same everywhere. Derived at read time, so stored names stay as the owner set them.
pub const SUPERSEDED_SQL: &str = "(s.kind='custom' AND s.import_job_id IS NOT NULL AND EXISTS(SELECT 1 FROM servers o WHERE o.kind='official' AND o.deleted_at IS NULL AND lower(btrim(o.name))=lower(btrim(s.name))))";

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionMode {
    Proxy,
    Direct,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Modpack {
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub link: Option<String>,
}

/// Public join contract, shared by every player-facing server view.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listing {
    pub description: Option<String>,
    pub category: String,
    pub min_version: Option<String>,
    pub loader: Option<String>,
    pub loader_version: Option<String>,
    pub modpack: Option<Modpack>,
    pub requires_client_mods: bool,
    pub vanilla_client: bool,
    pub direct_address: Option<String>,
    pub bedrock: bool,
    pub connection_mode: ConnectionMode,
    pub proxy_address: Option<String>,
}

/// Explicit direct mode always disables proxy routing, even with a stale proxy_join flag.
pub fn supports_proxy(capabilities: &Value) -> bool {
    capabilities["proxy_join"] == true
        && (capabilities["connection_mode"].is_null() || capabilities["connection_mode"] == "proxy")
}

pub fn supports_bedrock(server: &Value) -> bool {
    project(server)["bedrock"] == true
}

const CATEGORIES: [&str; 6] = [
    "survival",
    "creative",
    "minigames",
    "modded",
    "community",
    "other",
];
const LOADERS: [&str; 4] = ["neoforge", "forge", "fabric", "quilt"];

fn text(value: &Value, limit: usize) -> Option<String> {
    let cleaned: String = value
        .as_str()?
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(limit)
        .collect();
    (!cleaned.is_empty()).then_some(cleaned)
}

fn version(value: &Value) -> Option<String> {
    text(value, 32).filter(|v| {
        v.chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-+_".contains(c))
    })
}

/// `host` or `host:port`, no scheme, path or credentials.
pub fn valid_address(address: &str) -> bool {
    let (host, port) = match address.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (address, None),
    };
    let host_ok = !host.is_empty()
        && host.len() <= 253
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        });
    host_ok && port.is_none_or(|p| p.parse::<u16>().is_ok_and(|n| n > 0))
}

fn https_link(value: &Value) -> Option<String> {
    let link = text(value, 300)?;
    (link.starts_with("https://") && !link.contains(char::is_whitespace)).then_some(link)
}

/// The listing for one server row (as built by `player_views::servers`).
pub fn project(server: &Value) -> Value {
    let capabilities = &server["capabilities"];
    let software = server["software"]
        .as_str()
        .unwrap_or("")
        .to_ascii_lowercase();
    let loader = text(&capabilities["loader"], 16)
        .map(|l| l.to_ascii_lowercase())
        .or_else(|| {
            LOADERS
                .contains(&software.as_str())
                .then(|| software.clone())
        })
        .filter(|l| LOADERS.contains(&l.as_str()));
    // A loader implies a modded client unless the host says the mods are server-side only.
    let requires_client_mods = capabilities["requires_client_mods"]
        .as_bool()
        .unwrap_or(loader.is_some() && capabilities["vanilla_client"] != true);
    let modpack_name = text(&capabilities["modpack"]["name"], 64);
    let modpack_version = text(&capabilities["modpack"]["version"], 64);
    let modpack_link = https_link(&capabilities["modpack"]["link"]);
    let direct_address = text(&capabilities["direct_address"], 260).filter(|a| valid_address(a));
    let category = text(&capabilities["category"], 16)
        .map(|c| c.to_ascii_lowercase())
        .filter(|c| CATEGORIES.contains(&c.as_str()))
        .unwrap_or_else(|| {
            if requires_client_mods {
                "modded"
            } else if server["kind"] == "official" {
                // The official server has no owner to set a category, and it is the survival world.
                "survival"
            } else {
                "other"
            }
            .into()
        });
    serde_json::to_value(Listing {
        description: text(&capabilities["description"], 200),
        category,
        // A measured shared-proxy translator handles the client's protocol;
        // the proxy checks the actual path before connecting. Keep the native
        // minimum in metadata, but do not disable translated directory entries.
        min_version: if capabilities["protocol_translation"] == true
            && supports_proxy(capabilities)
            && !requires_client_mods
        {
            None
        } else {
            version(&capabilities["min_version"])
        },
        loader,
        loader_version: version(&capabilities["loader_version"]),
        modpack: if modpack_name.is_some() || modpack_version.is_some() || modpack_link.is_some() {
            Some(Modpack {
                name: modpack_name,
                version: modpack_version,
                link: modpack_link,
            })
        } else {
            None
        },
        requires_client_mods,
        vanilla_client: !requires_client_mods,
        direct_address,
        bedrock: capabilities["bedrock"] == true && !requires_client_mods,
        connection_mode: if supports_proxy(capabilities) {
            ConnectionMode::Proxy
        } else {
            ConnectionMode::Direct
        },
        proxy_address: text(&capabilities["proxy_address"], 260).filter(|a| valid_address(a)),
    })
    .expect("listing is serializable")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measured_translation_removes_only_the_proxy_native_minimum_gate() {
        let mut server = json!({"software":"fabric","capabilities":{"proxy_join":true,"vanilla_client":true,"min_version":"1.19.4","protocol_translation":true}});
        assert!(project(&server)["min_version"].is_null());
        for (key, value) in [
            ("proxy_join", false),
            ("requires_client_mods", true),
            ("protocol_translation", false),
        ] {
            let original = server["capabilities"][key].clone();
            server["capabilities"][key] = json!(value);
            assert_eq!(project(&server)["min_version"], "1.19.4");
            server["capabilities"][key] = original;
        }
    }

    #[test]
    fn shared_public_contract() {
        let cases: Value =
            serde_json::from_str(include_str!("../../../tests/contracts/server-listing.json"))
                .unwrap();
        for case in cases.as_array().unwrap() {
            let actual = project(&case["server"]);
            assert_eq!(actual, case["listing"], "{}", case["name"]);
            let typed: Listing = serde_json::from_value(actual.clone()).unwrap();
            assert_eq!(serde_json::to_value(typed).unwrap(), actual);
            assert_eq!(
                supports_proxy(&case["server"]["capabilities"]),
                actual["connection_mode"] == "proxy"
            );
            assert_eq!(supports_bedrock(&case["server"]), actual["bedrock"] == true);
        }
    }

    #[test]
    fn plain_paper_server_is_vanilla_and_uncategorised() {
        let listing = project(
            &json!({"software":"paper","version":"1.21.4","capabilities":{"proxy_join":true,"bedrock":true}}),
        );
        assert_eq!(listing["requires_client_mods"], false);
        assert_eq!(listing["vanilla_client"], true);
        assert_eq!(listing["category"], "other");
        assert_eq!(listing["bedrock"], true);
        assert!(listing["modpack"].is_null() && listing["direct_address"].is_null());
    }

    #[test]
    fn loader_servers_need_mods_and_never_offer_bedrock() {
        let listing = project(
            &json!({"software":"NeoForge","version":"1.21.1","capabilities":{
            "bedrock":true,"loader_version":"21.1.77","modpack":{"name":"  Sky Pack ","link":"https://example.com/pack"},"direct_address":"mods.example.com:25570",
            "min_version":"1.21.1","description":"Tech and magic"}}),
        );
        assert_eq!(listing["loader"], "neoforge");
        assert_eq!(listing["requires_client_mods"], true);
        assert_eq!(listing["vanilla_client"], false);
        assert_eq!(listing["category"], "modded");
        assert_eq!(listing["bedrock"], false);
        assert_eq!(listing["modpack"]["name"], "Sky Pack");
        assert_eq!(listing["direct_address"], "mods.example.com:25570");
        assert_eq!(listing["loader_version"], "21.1.77");
    }

    #[test]
    fn host_can_declare_server_side_only_mods() {
        let listing =
            project(&json!({"software":"fabric","capabilities":{"requires_client_mods":false}}));
        assert_eq!(listing["loader"], "fabric");
        assert_eq!(listing["vanilla_client"], true);
    }

    #[test]
    fn every_pinned_runtime_publishes_the_same_listing_contract() {
        let catalog: Vec<crate::server_runtime::Runtime> =
            serde_json::from_str(include_str!("../../../ops/server-runtimes.lock.json")).unwrap();
        for runtime in catalog {
            let actual = project(
                &json!({"software":runtime.software,"version":runtime.version,"capabilities":runtime.capabilities()}),
            );
            let _: Listing = serde_json::from_value(actual.clone()).unwrap();
            assert_eq!(actual["requires_client_mods"], runtime.required_client_mods);
            assert_eq!(actual["loader_version"], json!(runtime.loader_version));
            assert_eq!(
                actual["connection_mode"],
                if runtime.required_client_mods {
                    "direct"
                } else {
                    "proxy"
                }
            );
            // Behind the proxy, Bedrock and other Java versions are translated.
            let native = runtime.required_client_mods.then_some(&runtime.version);
            assert_eq!(actual["min_version"], json!(native));
            assert_eq!(actual["bedrock"], !runtime.required_client_mods);
        }
    }

    #[test]
    fn untrusted_values_are_dropped() {
        let listing = project(&json!({"software":"paper","capabilities":{
            "loader":"evil","modpack":{"link":"http://insecure.example"},"direct_address":"https://x/y",
            "category":"<b>","min_version":"1.21 <script>","description":"\u{7}  ","loader_version":"a b"}}));
        for key in [
            "loader",
            "modpack",
            "direct_address",
            "min_version",
            "description",
            "loader_version",
        ] {
            assert!(listing[key].is_null(), "{key}");
        }
        assert_eq!(listing["category"], "other");
        assert!(
            !valid_address("host:0")
                && !valid_address("a b")
                && !valid_address("-a.com")
                && valid_address("a.b-c.com:1")
        );
    }
}
