//! `/copy`, Ctrl+Y, and the copy menu.

use crate::clipboard;

use super::state::{Role, State};

pub const MENU: &[(&str, &str)] = &[
    ("response", "last assistant message"),
    ("url", "endpoint URL"),
    ("key", "full API key"),
    ("model", "current model"),
];

pub fn request(state: &mut State, argument: &str) {
    if argument.trim().is_empty() {
        open(state);
    } else {
        run(state, argument);
    }
}

pub fn open(state: &mut State) {
    state.copy_menu = Some(0);
}

pub fn close(state: &mut State) {
    state.copy_menu = None;
}

pub fn move_selection(state: &mut State, delta: isize) {
    if let Some(selected) = state.copy_menu {
        let next = selected as isize + delta;
        state.copy_menu = Some(next.clamp(0, MENU.len() as isize - 1) as usize);
    }
}

pub fn choose(state: &mut State) {
    let selected = state.copy_menu.take().unwrap_or(0);
    if let Some((what, _)) = MENU.get(selected) {
        run(state, what);
    }
}

pub fn response(state: &mut State) {
    run(state, "response");
}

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

fn last_response(state: &State) -> String {
    state
        .messages
        .iter()
        .rev()
        .find(|message| message.role == Role::Assistant && !message.text.trim().is_empty())
        .map(|message| message.text.clone())
        .unwrap_or_default()
}
