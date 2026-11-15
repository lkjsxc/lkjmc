use crate::{
    App,
    auth::Actor,
    error::{Error, Result},
};
use axum::{Json, extract::State};
use std::path::Path;

pub use crate::server_runtime::Runtime as Preset;

pub fn load(path: Option<&Path>) -> anyhow::Result<Vec<Preset>> {
    let Some(path) = path else {
        return Ok(Vec::new());
    };
    let values: Vec<Preset> = serde_json::from_slice(&std::fs::read(path)?)?;
    crate::server_runtime::validate_catalog(&values)?;
    Ok(values)
}

pub fn select<'a>(
    app: &'a App,
    software: &str,
    version: &str,
    loader: Option<&str>,
) -> Result<Option<&'a Preset>> {
    if software == "custom" {
        return Ok(None);
    }
    let values: Vec<_> = app
        .presets
        .iter()
        .filter(|p| {
            p.software == software
                && p.version == version
                && loader.is_none_or(|v| p.loader_version.as_deref() == Some(v))
        })
        .collect();
    if values.len() != 1 {
        return Err(Error::invalid(
            "text.this_server_software_and_version_are_not_available_on_the_host",
        ));
    }
    Ok(Some(values[0]))
}

pub fn validate(app: &App, software: &str, version: &str, storage_mib: i64) -> Result<()> {
    if !app.config.development && storage_mib < crate::hosting_limits::MIN_SERVER_STORAGE_MIB {
        return Err(Error::invalid(
            "text.servers_need_at_least_16384_mib_of_storage",
        ));
    }
    if software == "custom"
        || app
            .presets
            .iter()
            .any(|p| p.software == software && p.version == version)
    {
        Ok(())
    } else {
        Err(Error::invalid(
            "text.this_server_software_and_version_are_not_available_on_the_host",
        ))
    }
}

pub async fn list(State(app): State<App>, actor: Actor) -> Result<Json<serde_json::Value>> {
    Ok(Json(
        serde_json::json!({"hosting":crate::hosting_projection::for_account(&app,actor.id).await?,"minimum_storage_mib": if app.config.development {1024} else {crate::hosting_limits::MIN_SERVER_STORAGE_MIB}, "presets": app.presets.iter().map(|p| serde_json::json!({"runtime_ref":p.reference(),"listing":crate::server_listing::project(&serde_json::json!({"software":p.software,"version":p.version,"capabilities":p.capabilities()})),"software":p.software,"version":p.version,"loader_version":p.loader_version,"java":p.java,"launch":p.launch,"memory_profile":p.memory_profile,"memory_mib":p.memory_profile.memory_mib(),"cpu_millis":p.memory_profile.cpu_millis(),"startup":p.startup,"capabilities":p.capabilities()})).collect::<Vec<_>>()}),
    ))
}
