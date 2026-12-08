//! Interactive chat TUI. This is what bare `pontoon` launches.

mod bubbles;
mod charts;
mod commands;
mod copy;
mod copy_menu;
mod events;
mod format;
mod input;
mod picker;
mod render;
mod state;
mod style;

use std::io::{IsTerminal, stdout};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use crossterm::event::{self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use tokio::sync::mpsc;

use crate::cli::daemon;
use crate::client::{ChatEvent, Client};
use crate::config::Config;
use crate::key;

use self::events::Action;
use self::state::{AppEvent, Role, State};

pub async fn run() -> Result<()> {
    if !stdout().is_terminal() {
        bail!(
            "pontoon's chat UI needs an interactive terminal. Try `pontoon list` or `pontoon status`."
        );
    }

    let config = Config::load()?;
    let host = config.host.clone();
    let port = config.port;
    let api_key = key::load_or_create()?;

    let mut running = daemon::is_running(&host, port);
    if !running {
        println!("starting pontoon daemon on {host}:{port} …");
        daemon::spawn_background()?;
        running = daemon::wait_until_running(&host, port, Duration::from_secs(15));
        if !running {
            bail!("the daemon did not answer within 15s; run `pontoon logs` to see why");
        }
    }

    let client = Client::new(&host, port, api_key.clone())?;
    let (events_tx, events_rx) = mpsc::unbounded_channel();
    spawn_model_load(&client, &events_tx);
    spawn_metrics_poll(&client, &events_tx);

    enable_raw_mode().context("could not enable raw mode")?;
    let mut out = stdout();
    execute!(out, EnterAlternateScreen, EnableBracketedPaste)?;
    let backend = CrosstermBackend::new(out);
    let mut terminal = Terminal::new(backend)?;

    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let mut out = stdout();
        let _ = execute!(out, LeaveAlternateScreen, DisableBracketedPaste);
        previous_hook(info);
    }));

    let mut state = State::new(host, port, api_key, client, running, events_tx, events_rx);
    let mut last_tick = Instant::now();

    let result = loop {
        while let Ok(event) = state.events_rx.try_recv() {
            apply_event(&mut state, event);
        }
        drain_chat(&mut state);

        if last_tick.elapsed() >= Duration::from_millis(100) {
            state.tick = state.tick.wrapping_add(1);
            last_tick = Instant::now();
        }

        terminal.draw(|frame| render::draw(frame, &state))?;

        if event::poll(Duration::from_millis(40))? {
            loop {
                match event::read()? {
                    Event::Key(pressed) if pressed.kind == KeyEventKind::Press => {
                        match events::handle_key(&mut state, pressed) {
                            Action::Quit => state.quit = true,
                            Action::Submit(text) => submit(&mut state, text).await,
                            Action::None => {}
                        }
                    }
                    Event::Paste(text) => events::handle_paste(&mut state, &text),
                    _ => {}
                }
                if !event::poll(Duration::from_millis(0))? {
                    break;
                }
            }
        }

        if state.quit {
            break Ok(());
        }
    };

    disable_raw_mode().ok();
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableBracketedPaste
    )
    .ok();
    terminal.show_cursor().ok();
    let _ = std::panic::take_hook();
    if result.is_ok() && state.daemon_running {
        println!(
            "pontoon daemon is still running at {} (stop it with `pontoon stop`).",
            state.endpoint
        );
    }
    result
}

fn spawn_model_load(client: &Client, sender: &mpsc::UnboundedSender<AppEvent>) {
    let client = client.clone();
    let sender = sender.clone();
    tokio::spawn(async move {
        let event = match client.models().await {
            Ok(models) => AppEvent::Models(Ok(models)),
            Err(error) => AppEvent::Models(Err(error.to_string())),
        };
        let _ = sender.send(event);
    });
}

fn spawn_metrics_poll(client: &Client, sender: &mpsc::UnboundedSender<AppEvent>) {
    let client = client.clone();
    let sender = sender.clone();
    tokio::spawn(async move {
        loop {
            let event = match client.metrics().await {
                Ok(metrics) => AppEvent::Metrics(Ok(metrics)),
                Err(error) => AppEvent::Metrics(Err(error.to_string())),
            };
            if sender.send(event).is_err() {
                break;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
            if sender.is_closed() {
                break;
            }
        }
    });
}

async fn submit(state: &mut State, text: String) {
    state.notice = None;
    state.commit_history(&text);
    if text.trim_start().starts_with('/') {
        if commands::handle(state, &text).await {
            state.quit = true;
        }
    } else {
        state.send_chat(text);
    }
}

fn drain_chat(state: &mut State) {
    let Some(mut receiver) = state.chat_rx.take() else {
        return;
    };
    loop {
        match receiver.try_recv() {
            Ok(ChatEvent::Delta(text)) => state.append_delta(&text),
            Ok(ChatEvent::Done(usage)) => {
                state.finish_stream(usage);
                return;
            }
            Ok(ChatEvent::Error(error)) => {
                state.streaming = false;
                state.stream_started = None;
                state.usage = None;
                let empty = state
                    .messages
                    .last()
                    .map(|message| {
                        message.role == Role::Assistant && message.text.trim().is_empty()
                    })
                    .unwrap_or(false);
                if empty {
                    state.messages.pop();
                }
                state.error(error);
                return;
            }
            Err(mpsc::error::TryRecvError::Empty) => {
                state.chat_rx = Some(receiver);
                return;
            }
            Err(mpsc::error::TryRecvError::Disconnected) => {
                state.finish_stream(None);
                return;
            }
        }
    }
}

fn apply_event(state: &mut State, event: AppEvent) {
    match event {
        AppEvent::Models(Ok(models)) => {
            state.loading_models = false;
            state.models = models;
            if state.model.is_empty() {
                if let Some(first) = state
                    .models
                    .iter()
                    .find(|model| model.status == "ready" || model.status == "listed")
                {
                    state.model = first.id.clone();
                }
            }
            let count = state.models.len();
            state.notice = Some(format!("{count} models ready · /model to switch"));
        }
        AppEvent::Models(Err(error)) => {
            state.loading_models = false;
            state.error(format!("could not load models: {error}"));
        }
        AppEvent::Metrics(Ok(metrics)) => {
            state.metrics = metrics;
            state.daemon_running = true;
        }
        AppEvent::Metrics(Err(_)) => state.daemon_running = false,
        AppEvent::Notice(text) => state.notice = Some(text),
        AppEvent::Error(text) => state.error(text),
        AppEvent::Status(text) => state.system(text),
        AppEvent::Key(next) => {
            state.key = next.clone();
            match Client::new(&state.host, state.port, next) {
                Ok(client) => {
                    state.client = client;
                    state.system("api key rotated; update connected clients");
                }
                Err(error) => state.error(format!("could not use the new key: {error}")),
            }
        }
        AppEvent::Daemon(running) => state.daemon_running = running,
    }
}
