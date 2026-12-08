//! Slash commands for the chat TUI.

use serde_json::Value;

use crate::cli::daemon;
use crate::key;

use super::copy;
use super::format;
use super::state::{AppEvent, Picker, State};

pub const COMMANDS: &[(&str, &str)] = &[
    ("/help", "show commands and keys"),
    ("/status", "daemon, key, models, traffic"),
    ("/model", "pick a model"),
    ("/models", "list discovered models"),
    ("/key", "show the full local API key"),
    ("/copy", "copy response, url, key, or model"),
    ("/config", "endpoint, model, masked key"),
    ("/detect", "re-detect drivers and models"),
    ("/background", "keep the HTTP server running"),
    ("/start", "start the background daemon"),
    ("/stop", "stop the background daemon"),
    ("/restart", "restart the daemon"),
    ("/refresh", "rotate the API key"),
    ("/clear", "clear the conversation"),
    ("/quit", "leave the TUI"),
    ("/exit", "leave the TUI"),
];

pub fn palette(query: &str) -> Vec<(&'static str, &'static str)> {
    let query = query.trim_start().to_lowercase();
    COMMANDS
        .iter()
        .copied()
        .filter(|(command, _)| command.starts_with(&query))
        .collect()
}

/// Returns true when the TUI should close.
pub async fn handle(state: &mut State, line: &str) -> bool {
    let line = line.trim();
    let (command, argument) = match line.split_once(char::is_whitespace) {
        Some((command, rest)) => (command, rest.trim()),
        None => (line, ""),
    };

    match command {
        "/help" => help(state),
        "/status" => spawn_status(state),
        "/model" => model(state, argument),
        "/models" => list_models(state),
        "/key" => show_key(state),
        "/copy" => copy::request(state, argument),
        "/config" => show_config(state),
        "/detect" => spawn_detect(state),
        "/background" => background(state),
        "/start" => spawn_daemon(state, DaemonAction::Start),
        "/stop" => spawn_daemon(state, DaemonAction::Stop),
        "/restart" => spawn_daemon(state, DaemonAction::Restart),
        "/refresh" => spawn_rotate(state),
        "/clear" => {
            state.messages.clear();
            state.system("conversation cleared");
        }
        "/quit" | "/exit" => return true,
        other => state.error(format!("unknown command {other}. Type /help for the list.")),
    }
    false
}

fn help(state: &mut State) {
    state.system(
        "commands\n\
         \n\
         /status              daemon, key, models, traffic\n\
         /model [id]          pick a model (no argument opens the picker)\n\
         /models              list discovered models\n\
         /key                 show the full local API key\n\
         /copy [what]         open the copy menu, or copy response/url/key/model\n\
         /config              endpoint, model, masked key\n\
         /detect              re-detect drivers and models\n\
         /background          keep the HTTP server running in the background\n\
         /start /stop         start or stop the background daemon\n\
         /restart             restart the daemon\n\
         /refresh             rotate the API key\n\
         /clear               clear this conversation\n\
         /quit                leave the TUI\n\
         \n\
         keys: Enter send · Ctrl+J newline · Ctrl+O copy menu · Ctrl+Y copy response · PgUp/PgDn scroll",
    );
}

fn model(state: &mut State, argument: &str) {
    if argument.is_empty() {
        if state.models.is_empty() {
            state.error("models are still loading; try again in a moment");
            return;
        }
        let selected = state
            .models
            .iter()
            .position(|model| model.id == state.model)
            .unwrap_or(0);
        state.picker = Some(Picker {
            query: String::new(),
            selected,
        });
        return;
    }

    let needle = argument.trim();
    let lower = needle.to_lowercase();
    let found = state
        .models
        .iter()
        .find(|model| model.id == needle)
        .or_else(|| {
            state
                .models
                .iter()
                .find(|model| model.id.to_lowercase().contains(&lower))
        })
        .map(|model| model.id.clone());
    match found {
        Some(id) => state.set_model(id),
        None => state.error(format!("no model matches {needle}; run /model to browse")),
    }
}

fn list_models(state: &mut State) {
    if state.models.is_empty() {
        state.system("models are still loading. Try /detect if this stays empty.");
        return;
    }
    let mut text = format!("{} models discovered\n", state.models.len());
    for model in state.models.iter().take(24) {
        text.push_str(&format!(
            "  {:<58} {}\n",
            format::short(&model.id, 58),
            model.status
        ));
    }
    if state.models.len() > 24 {
        text.push_str(&format!(
            "  … {} more. Use /model to browse all of them.",
            state.models.len() - 24
        ));
    }
    state.system(text);
}

fn show_key(state: &mut State) {
    state.system(format!(
        "endpoint: {}\napi key: {}\n\nAny OpenAI client on this machine can use these. /refresh rotates the key.",
        state.endpoint, state.key
    ));
}

fn show_config(state: &mut State) {
    state.system(format!(
        "endpoint: {}\nmodel: {}\ndaemon: {}\napi key: {}",
        state.endpoint,
        if state.model.is_empty() {
            "(none)"
        } else {
            &state.model
        },
        if state.daemon_running {
            "running in background"
        } else {
            "stopped"
        },
        key::mask(&state.key)
    ));
}

fn background(state: &mut State) {
    if state.daemon_running {
        state.notice(format!(
            "daemon already running in the background at {}",
            state.endpoint
        ));
    } else {
        spawn_daemon(state, DaemonAction::Start);
    }
}

#[derive(Clone, Copy)]
enum DaemonAction {
    Start,
    Stop,
    Restart,
}

fn spawn_daemon(state: &mut State, action: DaemonAction) {
    let host = state.host.clone();
    let port = state.port;
    let sender = state.events_tx.clone();
    tokio::spawn(async move {
        let result = tokio::task::spawn_blocking(move || run_daemon(&host, port, action)).await;
        match result {
            Ok(Ok((running, message))) => {
                let _ = sender.send(AppEvent::Daemon(running));
                let _ = sender.send(AppEvent::Notice(message));
            }
            Ok(Err(error)) => {
                let _ = sender.send(AppEvent::Error(format!("daemon: {error}")));
            }
            Err(error) => {
                let _ = sender.send(AppEvent::Error(format!("daemon task failed: {error}")));
            }
        }
    });
}

fn run_daemon(host: &str, port: u16, action: DaemonAction) -> anyhow::Result<(bool, String)> {
    match action {
        DaemonAction::Start => start_daemon(host, port),
        DaemonAction::Stop => {
            let was_running = daemon::stop(host, port)?;
            Ok((
                false,
                if was_running {
                    "daemon stopped".to_string()
                } else {
                    "daemon was not running".to_string()
                },
            ))
        }
        DaemonAction::Restart => {
            let _ = daemon::stop(host, port);
            start_daemon(host, port)
        }
    }
}

fn start_daemon(host: &str, port: u16) -> anyhow::Result<(bool, String)> {
    if daemon::is_running(host, port) {
        return Ok((
            true,
            format!("daemon already running in the background on port {port}"),
        ));
    }
    daemon::spawn_background()?;
    if daemon::wait_until_running(host, port, std::time::Duration::from_secs(15)) {
        Ok((
            true,
            format!("daemon started in the background on port {port}"),
        ))
    } else {
        anyhow::bail!("daemon did not answer within 15s; check `pontoon logs`")
    }
}

fn spawn_status(state: &mut State) {
    let client = state.client.clone();
    let sender = state.events_tx.clone();
    let current = state.model.clone();
    tokio::spawn(async move {
        match client.status().await {
            Ok(value) => {
                let _ = sender.send(AppEvent::Status(format::status(&value, &current)));
            }
            Err(error) => {
                let _ = sender.send(AppEvent::Error(format!("status: {error}")));
            }
        }
    });
}

fn spawn_detect(state: &mut State) {
    let client = state.client.clone();
    let sender = state.events_tx.clone();
    tokio::spawn(async move {
        match client.detect().await {
            Ok(value) => {
                let models = value.get("models").and_then(Value::as_u64).unwrap_or(0);
                let _ = sender.send(AppEvent::Notice(format!("re-detected {models} models")));
                match client.models().await {
                    Ok(list) => {
                        let _ = sender.send(AppEvent::Models(Ok(list)));
                    }
                    Err(error) => {
                        let _ = sender.send(AppEvent::Error(format!("models: {error}")));
                    }
                }
            }
            Err(error) => {
                let _ = sender.send(AppEvent::Error(format!("detect: {error}")));
            }
        }
    });
}

fn spawn_rotate(state: &mut State) {
    let client = state.client.clone();
    let sender = state.events_tx.clone();
    tokio::spawn(async move {
        match client.rotate().await {
            Ok(value) => {
                if let Some(next) = value.get("api_key").and_then(Value::as_str) {
                    let _ = sender.send(AppEvent::Key(next.to_string()));
                    let _ = sender.send(AppEvent::Notice(
                        "API key rotated; update connected clients".to_string(),
                    ));
                } else {
                    let _ = sender.send(AppEvent::Error("the daemon returned no new key".into()));
                }
            }
            Err(error) => {
                let _ = sender.send(AppEvent::Error(format!("refresh: {error}")));
            }
        }
    });
}
