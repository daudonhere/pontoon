//! Read-only monitor: drivers, models, live metrics, and key rotation.

mod render;

use std::io::stdout;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use reqwest::{Client, Method};
use serde_json::Value;

use render::{View, draw, parse};

pub async fn run(host: &str, port: u16, key: String) -> Result<()> {
    let base = if host.contains(':') && !host.starts_with('[') {
        format!("http://[{host}]:{port}")
    } else {
        format!("http://{host}:{port}")
    };
    let client = Client::builder()
        .user_agent(crate::USER_AGENT)
        .timeout(Duration::from_secs(30))
        .build()?;
    let mut key = key;

    enable_raw_mode().context("could not enable raw mode")?;
    let mut out = stdout();
    execute!(out, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(out);
    let mut terminal = Terminal::new(backend)?;

    let mut view = View::default();
    let mut notice = String::new();
    let mut confirm = false;
    let mut last_fetch: Option<Instant> = None;

    let result = loop {
        if last_fetch
            .map(|at| at.elapsed() >= Duration::from_secs(1))
            .unwrap_or(true)
        {
            match fetch(&client, &base, &key).await {
                Ok(value) => {
                    view = parse(&value);
                    notice.clear();
                }
                Err(error) => notice = format!("status unavailable: {error}"),
            }
            last_fetch = Some(Instant::now());
        }

        terminal.draw(|frame| draw(frame, &view, &notice, confirm))?;

        if event::poll(Duration::from_millis(200))? {
            let Event::Key(pressed) = event::read()? else {
                continue;
            };
            if pressed.kind != KeyEventKind::Press {
                continue;
            }
            if confirm {
                confirm = false;
                if matches!(pressed.code, KeyCode::Char('y') | KeyCode::Char('Y')) {
                    match rotate(&client, &base, &key).await {
                        Ok(next) => {
                            key = next;
                            notice = "api key rotated; update connected clients".to_string();
                            last_fetch = None;
                        }
                        Err(error) => notice = format!("rotation failed: {error}"),
                    }
                }
                continue;
            }
            match pressed.code {
                KeyCode::Char('q') | KeyCode::Esc => break Ok(()),
                KeyCode::Char('r') => last_fetch = None,
                KeyCode::Char('k') => confirm = true,
                _ => {}
            }
        }
    };

    disable_raw_mode().ok();
    execute!(terminal.backend_mut(), LeaveAlternateScreen).ok();
    terminal.show_cursor().ok();
    result
}

async fn fetch(client: &Client, base: &str, key: &str) -> Result<Value> {
    let response = client
        .get(format!("{base}/api/status"))
        .bearer_auth(key)
        .send()
        .await?;
    if !response.status().is_success() {
        anyhow::bail!("HTTP {}", response.status());
    }
    Ok(response.json().await?)
}

async fn rotate(client: &Client, base: &str, key: &str) -> Result<String> {
    let response = client
        .request(Method::POST, format!("{base}/api/key/rotate"))
        .bearer_auth(key)
        .json(&serde_json::json!({}))
        .send()
        .await?;
    if !response.status().is_success() {
        anyhow::bail!("HTTP {}", response.status());
    }
    let value: Value = response.json().await?;
    value
        .get("api_key")
        .and_then(Value::as_str)
        .map(str::to_string)
        .context("the daemon did not return a new key")
}
