mod capacity;
mod client;
mod config;
#[path = "../../hosting_limits.rs"]
mod hosting_limits;
mod imports;
mod incus;
mod inspection;
mod management;
mod probe;
mod retention;
mod runtime_check;
#[path = "../../server_runtime.rs"]
mod server_runtime;
mod state;
mod worker;
use anyhow::{Context, Result};
use clap::Parser;
use std::path::PathBuf;

#[derive(Parser)]
#[command(args_conflicts_with_subcommands = true, subcommand_negates_reqs = true)]
struct Args {
    #[arg(long, required = true)]
    config: Option<PathBuf>,
    /// Validate local configuration without taking a job or changing an instance.
    #[arg(long)]
    check: bool,
    #[command(subcommand)]
    action: Option<Action>,
}

#[derive(clap::Subcommand)]
enum Action {
    /// Check rendered release inputs offline without loading service configuration.
    CheckRuntimes(runtime_check::Inputs),
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let args = Args::parse();
    if let Some(Action::CheckRuntimes(inputs)) = args.action {
        return inputs.check();
    }
    let config = config::Config::load(args.config.as_deref().context("Missing --config")?)?;
    if args.check {
        println!(
            "Local configuration is valid; VM and network readiness require host verification."
        );
        return Ok(());
    }
    management::guard(&config).await?;
    worker::Worker::new(config)?.run().await
}

#[test]
fn offline_runtime_check_is_separate_from_agent_configuration() {
    let service = Args::try_parse_from(["agent", "--config", "agent.json"]).unwrap();
    assert!(service.action.is_none() && !service.check);
    let check = Args::try_parse_from(["agent", "--config", "agent.json", "--check"]).unwrap();
    assert!(check.action.is_none() && check.check);
    assert!(Args::try_parse_from(["agent", "--check"]).is_err());
    assert!(Args::try_parse_from(["agent", "check-runtimes"]).is_err());
    assert!(Args::try_parse_from(["agent", "--config", "agent.json", "check-runtimes"]).is_err());
}
