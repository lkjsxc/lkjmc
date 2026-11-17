use clap::Parser;
use std::{net::SocketAddr, path::PathBuf};

#[derive(Clone, Parser)]
pub struct Config {
    /// The public creation catalogue rendered from the host's canonical presets.
    #[arg(long, env = "LKJMC_SERVER_PRESETS")]
    pub server_presets: Option<PathBuf>,
    /// 18:00 UTC is 03:00 Japan time. Development instances never run automatic backups.
    #[arg(long, env = "LKJMC_BACKUP_HOUR_UTC", default_value = "18", value_parser = clap::value_parser!(u8).range(0..=23))]
    pub backup_hour_utc: u8,
    #[arg(long, env = "LKJMC_AUTOMATIC_BACKUPS", default_value = "true", action = clap::ArgAction::Set)]
    pub automatic_backups: bool,
    #[arg(
        long,
        env = "LKJMC_PG_DUMP",
        default_value = "/usr/lib/postgresql/18/bin/pg_dump"
    )]
    pub pg_dump: PathBuf,
    #[arg(long, env = "DATABASE_URL", hide_env_values = true)]
    pub database_url: String,
    #[arg(long, env = "LKJMC_BIND", default_value = "127.0.0.1:18091")]
    pub bind: SocketAddr,
    #[arg(
        long,
        env = "LKJMC_PUBLIC_URL",
        default_value = "https://lkjmc.lkjsxc.com"
    )]
    pub public_url: String,
    /// Public Minecraft ingress, including its port when required. No guessed address.
    #[arg(long, env = "LKJMC_GAME_ADDRESS")]
    pub game_address: Option<String>,
    #[arg(long, env = "LKJMC_STORAGE", default_value = "/var/lib/lkjmc")]
    pub storage: PathBuf,
    #[arg(long, env = "LKJMC_WEB", default_value = "web/dist")]
    pub web: PathBuf,
    #[arg(long, env = "LKJMC_OIDC_ISSUER")]
    pub oidc_issuer: Option<String>,
    #[arg(long, env = "LKJMC_OIDC_CLIENT_ID")]
    pub oidc_client_id: Option<String>,
    #[arg(long, env = "LKJMC_OIDC_SECRET", hide_env_values = true)]
    pub oidc_secret: Option<String>,
    #[arg(long, env = "LKJMC_VOICE_URL")]
    pub voice_url: Option<String>,
    #[arg(long, env = "LKJMC_VOICE_KEY", hide_env_values = true)]
    pub voice_key: Option<String>,
    #[arg(long, env = "LKJMC_VOICE_SECRET", hide_env_values = true)]
    pub voice_secret: Option<String>,
    #[arg(long, env = "LKJMC_DEVELOPMENT", default_value = "false")]
    pub development: bool,
    #[command(subcommand)]
    pub action: Action,
}
#[derive(Clone, clap::Subcommand)]
pub enum Action {
    Api,
    /// Local root maintenance; no browser or player session is created.
    AdminCommand {
        #[arg(long)]
        account: uuid::Uuid,
        #[arg(long)]
        request: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
    /// Root-only bounded artifact upload through the normal owner upload handler.
    AdminArtifact {
        #[arg(long)]
        account: uuid::Uuid,
        #[arg(long)]
        server: uuid::Uuid,
        #[arg(long)]
        file: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
    Migrate,
    Deployment {
        #[arg(value_enum)]
        action: crate::deployment::Action,
        #[arg(long)]
        owner: Option<uuid::Uuid>,
    },
    RegisterServer {
        id: uuid::Uuid,
        name: String,
        #[arg(long)]
        kind: String,
        #[arg(long)]
        version: String,
        #[arg(long)]
        address: String,
        #[arg(long, default_value = "8192")]
        memory_mib: i32,
        #[arg(long, default_value = "4000")]
        cpu_millis: i32,
        #[arg(long, default_value = "131072")]
        storage_mib: i64,
    },
    Account {
        name: String,
        #[arg(long)]
        admin: bool,
    },
    GrantAdmin {
        account: uuid::Uuid,
    },
    Credential {
        name: String,
        role: String,
        #[arg(long)]
        server: Option<uuid::Uuid>,
        output: PathBuf,
    },
    DevSession {
        account: uuid::Uuid,
        output: PathBuf,
    },
}
impl Config {
    /// The Java address players are shown. Minecraft assumes 25565, so that
    /// port is left out; every display derives from this one value.
    pub fn public_game_address(&self) -> Option<&str> {
        self.game_address.as_deref().map(without_default_port)
    }
    pub fn validate(&self) -> anyhow::Result<()> {
        if let Some(address) = &self.game_address {
            anyhow::ensure!(
                !address.is_empty()
                    && address.len() <= 255
                    && !address.chars().any(char::is_whitespace),
                "game address must be a hostname or IP address with an optional port"
            );
            let endpoint = reqwest::Url::parse(&format!("minecraft://{address}"))?;
            anyhow::ensure!(
                endpoint.host_str().is_some()
                    && endpoint.username().is_empty()
                    && endpoint.password().is_none()
                    && endpoint.path().is_empty()
                    && endpoint.query().is_none()
                    && endpoint.fragment().is_none(),
                "game address must not contain a URL path, credentials, query, or fragment"
            );
        }
        let url = reqwest::Url::parse(&self.public_url)?;
        anyhow::ensure!(
            url.path() == "/" && url.query().is_none() && url.fragment().is_none(),
            "public URL must be an origin"
        );
        if self.development {
            anyhow::ensure!(
                self.bind.ip().is_loopback(),
                "development mode requires a loopback listener"
            );
            anyhow::ensure!(
                matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "::1")),
                "development origin must be local"
            );
        } else {
            anyhow::ensure!(url.scheme() == "https", "production requires HTTPS");
            if matches!(self.action, Action::Api) {
                anyhow::ensure!(
                    self.oidc_issuer
                        .as_ref()
                        .is_some_and(|s| s.starts_with("https://"))
                        && self.oidc_client_id.is_some()
                        && self.oidc_secret.is_some(),
                    "production requires OIDC configuration"
                );
            }
        }
        Ok(())
    }
}
fn without_default_port(address: &str) -> &str {
    address
        .strip_suffix(":25565")
        .filter(|host| !host.is_empty())
        .unwrap_or(address)
}
#[cfg(test)]
mod tests {
    #[test]
    fn players_see_the_java_address_without_the_default_port() {
        for (configured, shown) in [
            ("lkjsxc.com", "lkjsxc.com"),
            ("lkjsxc.com:25565", "lkjsxc.com"),
            ("[::1]:25565", "[::1]"),
            ("lkjsxc.com:25591", "lkjsxc.com:25591"),
            ("127.0.0.1:25693", "127.0.0.1:25693"),
            (":25565", ":25565"),
        ] {
            assert_eq!(super::without_default_port(configured), shown);
        }
    }
}
