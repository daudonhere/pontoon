//! Lifecycle commands: serve, start, stop, restart, status, refresh, logs, top.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::app::AppState;
use crate::client::Client;
use crate::config::Config;
use crate::core::Core;
use crate::key;
use crate::paths;
use crate::server;
use crate::tui;

use super::daemon;

fn base_url(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("http://[{host}]:{port}")
    } else {
        format!("http://{host}:{port}")
    }
}

pub async fn serve() -> Result<()> {
    let core = Core::load()?;
    let host = core.config.host.clone();
    let port = core.config.port;
    if daemon::is_running(&host, port) {
        bail!("pontoon is already running at {}/v1", base_url(&host, port));
    }
    daemon::write_pid().ok();
    let key = core.key.clone();
    println!(
        "pontoon {} · {}/v1",
        env!("CARGO_PKG_VERSION"),
        base_url(&host, port)
    );
    println!("api key: {key}");
    println!("press Ctrl+C to stop");

    let state = Arc::new(AppState::new(core));
    let result = server::serve(state, &host, port).await;
    daemon::clear_pid();
    result
}

pub async fn start() -> Result<()> {
    let config = Config::load()?;
    let (host, port) = (config.host.clone(), config.port);
    if daemon::is_running(&host, port) {
        println!("pontoon is already running at {}/v1", base_url(&host, port));
        return print_endpoint(&host, port);
    }
    daemon::spawn_background()?;
    if !daemon::wait_until_running(&host, port, Duration::from_secs(15)) {
        bail!("pontoon started but did not answer yet; check `pontoon logs --follow`");
    }
    println!("pontoon started at {}/v1", base_url(&host, port));
    print_endpoint(&host, port)
}

fn print_endpoint(host: &str, port: u16) -> Result<()> {
    let masked = key::current()
        .map(|key| key::mask(&key))
        .unwrap_or_default();
    println!("endpoint: {}/v1", base_url(host, port));
    println!("api key: {masked}   (show with `pontoon status --show-key`)");
    Ok(())
}

pub async fn stop() -> Result<()> {
    let config = Config::load()?;
    let stopped = daemon::stop(&config.host, config.port)?;
    println!(
        "{}",
        if stopped {
            "pontoon stopped"
        } else {
            "pontoon was not running"
        }
    );
    Ok(())
}

pub async fn restart() -> Result<()> {
    let config = Config::load()?;
    let _ = daemon::stop(&config.host, config.port);
    start().await
}

pub async fn status(show_key: bool, json: bool) -> Result<()> {
    let config = Config::load()?;
    let host = config.host.clone();
    let port = config.port;
    let running = daemon::is_running(&host, port);
    let stored = key::current();
    let shown = match (&stored, show_key) {
        (Some(key), true) => key.clone(),
        (Some(key), false) => key::mask(key),
        (None, _) => "(not created yet)".to_string(),
    };

    let mut models = None;
    let mut drivers = None;
    if running
        && let Some(key) = &stored
        && let Ok(client) = Client::new(&host, port, key.clone())
        && let Ok(snapshot) = client.status().await
    {
        models = snapshot
            .get("models")
            .and_then(|models| models.get("total"))
            .and_then(Value::as_u64);
        drivers = snapshot
            .get("models")
            .and_then(|models| models.get("drivers"))
            .and_then(Value::as_object)
            .map(|drivers| drivers.len() as u64);
    }

    if json {
        let body = serde_json::json!({
            "base_url": format!("{}/v1", base_url(&host, port)),
            "api_key": shown,
            "running": running,
            "models": models,
            "drivers": drivers,
        });
        println!("{}", serde_json::to_string_pretty(&body)?);
        return Ok(());
    }

    println!("pontoon status");
    println!("  endpoint  {}/v1", base_url(&host, port));
    println!("  api key   {shown}");
    println!(
        "  daemon    {}",
        if running { "running" } else { "stopped" }
    );
    if let Some(models) = models {
        println!(
            "  models    {models} across {} drivers",
            drivers.unwrap_or(0)
        );
    }
    Ok(())
}

pub async fn refresh(show: bool) -> Result<()> {
    let config = Config::load()?;
    let running = daemon::is_running(&config.host, config.port);
    let current = key::current();

    let next = if running && current.is_some() {
        let client = Client::new(&config.host, config.port, current.clone().unwrap())?;
        let value = client.rotate().await.context("could not rotate the key")?;
        value
            .get("api_key")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    } else {
        let next = key::rotate(current.as_deref().unwrap_or(""))?;
        if running {
            eprintln!("note: the daemon still holds the old key; run `pontoon restart`");
        }
        next
    };

    println!(
        "new api key: {}",
        if show { next } else { key::mask(&next) }
    );
    Ok(())
}

pub async fn logs(lines: usize, follow: bool) -> Result<()> {
    let path = paths::log_file();
    if !path.exists() {
        println!("no log file yet at {}", path.display());
        return Ok(());
    }
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let all: Vec<&str> = text.lines().collect();
    let start = all.len().saturating_sub(lines);
    for line in &all[start..] {
        println!("{line}");
    }
    if !follow {
        return Ok(());
    }

    use tokio::io::{AsyncReadExt, AsyncSeekExt};
    let mut file = tokio::fs::File::open(&path).await?;
    let position = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
    file.seek(std::io::SeekFrom::Start(position)).await?;
    loop {
        let mut buffer = String::new();
        let read = file.read_to_string(&mut buffer).await?;
        if read > 0 {
            print!("{buffer}");
        } else {
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
    }
}

pub async fn top() -> Result<()> {
    let config = Config::load()?;
    let key = key::current().context("no api key yet; run `pontoon start` first")?;
    tui::run_monitor(&config.host, config.port, key).await
}

/// Used by `doctor` through the inspect module.
pub(crate) fn daemon_running(host: &str, port: u16) -> bool {
    daemon::is_running(host, port)
}
