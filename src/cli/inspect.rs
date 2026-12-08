//! Read-only inspection commands: list, detect, doctor.

use anyhow::Result;
use serde_json::Value;

use crate::catalog::Catalog;
use crate::config::Config;
use crate::core::Core;
use crate::detect;
use crate::key;
use crate::model::PublicModel;
use crate::paths;

use super::commands;

pub async fn list(all: bool, json: bool) -> Result<()> {
    let core = Core::load()?;
    let models = core.registry.list().await;
    let shown: Vec<&PublicModel> = models
        .iter()
        .filter(|model| all || model.status != crate::model::ModelStatus::Missing)
        .collect();

    if json {
        let data: Vec<Value> = shown
            .iter()
            .map(|model| {
                serde_json::json!({
                    "id": model.id,
                    "status": model.status.as_str(),
                    "driver": model.driver,
                    "provider": model.provider,
                    "model": model.model,
                    "name": model.display,
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&data)?);
        return Ok(());
    }

    if shown.is_empty() {
        println!("no models found. run `pontoon detect` to see which tools were found.");
        return Ok(());
    }
    let id_width = shown
        .iter()
        .map(|model| model.id.chars().count())
        .chain(std::iter::once(2))
        .max()
        .unwrap_or(2)
        .min(64);
    println!("{:<id_width$}  {:<11}  NAME", "MODEL", "STATUS");
    for model in &shown {
        println!(
            "{:<id_width$}  {:<11}  {}",
            model.id,
            model.status.as_str(),
            model.display
        );
    }
    println!("\n{} models", shown.len());
    Ok(())
}

pub async fn detect(json: bool) -> Result<()> {
    let config = Config::load()?;
    let catalog = Catalog::load()?;
    let mut runtimes = detect::resolve(&catalog, &config);
    detect::probe_versions(&mut runtimes).await;

    if json {
        let data: Vec<Value> = runtimes
            .iter()
            .map(|runtime| {
                serde_json::json!({
                    "id": runtime.def.id,
                    "name": runtime.def.name,
                    "installed": runtime.installed(),
                    "status": runtime.status_label(),
                    "bin": runtime.bin.as_ref().map(|path| path.display().to_string()),
                    "version": runtime.version,
                    "error": runtime.probe_error,
                    "notes": runtime.def.notes,
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&data)?);
        return Ok(());
    }

    print_detect_table(&runtimes);
    Ok(())
}

pub async fn doctor(json: bool) -> Result<()> {
    let mut checks: Vec<(&'static str, String, String)> = Vec::new();
    let config = match Config::load() {
        Ok(config) => {
            checks.push(("ok", "config".into(), "loaded".into()));
            Some(config)
        }
        Err(error) => {
            checks.push(("fail", "config".into(), error.to_string()));
            None
        }
    };

    match paths::ensure_dir(&paths::state_dir()) {
        Ok(()) => checks.push((
            "ok",
            "state dir".into(),
            paths::state_dir().display().to_string(),
        )),
        Err(error) => checks.push(("fail", "state dir".into(), error.to_string())),
    }

    match key::current() {
        Some(_) => checks.push(("ok", "api key".into(), "present".into())),
        None => checks.push((
            "warn",
            "api key".into(),
            "not created yet; `pontoon start` will create one".into(),
        )),
    }

    if let Some(config) = &config {
        let running = commands::daemon_running(&config.host, config.port);
        checks.push((
            if running { "ok" } else { "warn" },
            "daemon".into(),
            if running {
                format!("listening on {}:{}", config.host, config.port)
            } else {
                "not running; start it with `pontoon start`".into()
            },
        ));

        match Catalog::load() {
            Ok(catalog) => {
                checks.push((
                    "ok",
                    "catalog".into(),
                    format!("{} tools", catalog.tools().len()),
                ));
                let runtimes = detect::resolve(&catalog, config);
                for runtime in &runtimes {
                    if !runtime.installed() {
                        continue;
                    }
                    if runtime.def.capability == crate::catalog::Capability::Drive
                        && !runtime.auth_hint()
                    {
                        checks.push((
                            "warn",
                            runtime.def.id.clone(),
                            "installed but no credentials found; run its login command".into(),
                        ));
                    }
                }
            }
            Err(error) => checks.push(("fail", "catalog".into(), error.to_string())),
        }
    }

    let failures = checks.iter().filter(|check| check.0 == "fail").count();

    if json {
        let data: Vec<Value> = checks
            .iter()
            .map(|(level, name, detail)| {
                serde_json::json!({ "level": level, "check": name, "detail": detail })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&data)?);
    } else {
        for (level, name, detail) in &checks {
            let marker = match *level {
                "ok" => "ok  ",
                "warn" => "warn",
                _ => "FAIL",
            };
            println!("[{marker}] {name:<12} {detail}");
        }
    }

    if failures > 0 {
        std::process::exit(1);
    }
    Ok(())
}

fn print_detect_table(runtimes: &[detect::ToolRuntime]) {
    println!("{:<10}  {:<18}  {:<9}  VERSION", "ID", "NAME", "STATUS");
    for runtime in runtimes {
        let version = runtime
            .version
            .clone()
            .or_else(|| runtime.probe_error.clone())
            .unwrap_or_else(|| "-".to_string());
        println!(
            "{:<10}  {:<18}  {:<9}  {}",
            runtime.def.id,
            runtime.def.name,
            runtime.status_label(),
            version
        );
    }
    let installed = runtimes
        .iter()
        .filter(|runtime| runtime.installed())
        .count();
    println!("\n{} of {} tools installed", installed, runtimes.len());
}
