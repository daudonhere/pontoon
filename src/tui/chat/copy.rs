//! `/copy` and the Ctrl+Y shortcut.

use crate::clipboard;

use super::state::{Role, State};

pub fn run(state: &mut State, argument: &str) {
    let argument = argument.trim().to_lowercase();
    let (label, text) = match argument.as_str() {
        "" | "response" | "resp" | "last" => ("response", last_response(state)),
        "url" | "endpoint" => ("endpoint", state.endpoint.clone()),
        "key" | "api-key" | "api_key" | "token" => ("api key", state.key.clone()),
        "model" => ("model", state.model.clone()),
        _ => {
            state.error("usage: /copy [response|url|key|model]");
            return;
        }
    };

    if text.trim().is_empty() {
        state.error(format!("nothing to copy for {label}"));
        return;
    }
    match clipboard::copy(&text) {
        Ok(method) => state.notice(format!("copied {label} via {method}")),
        Err(error) => state.error(format!("copy failed: {error}")),
    }
}

pub fn response(state: &mut State) {
    run(state, "response");
}

fn last_response(state: &State) -> String {
    state
        .messages
        .iter()
        .rev()
        .find(|message| message.role == Role::Assistant && !message.text.trim().is_empty())
        .map(|message| message.text.clone())
        .unwrap_or_default()
}
