//! Rendering for the monitor TUI.

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Clear, Paragraph, Row, Table, Wrap};
use serde_json::Value;

struct DriverRow {
    id: String,
    name: String,
    status: String,
    version: String,
    models: u64,
}

struct RecentRow {
    model: String,
    status: u64,
    ms: u64,
}

#[derive(Default)]
pub(super) struct View {
    version: String,
    base_url: String,
    key_masked: String,
    uptime: u64,
    requests: u64,
    errors: u64,
    active: u64,
    average_ms: u64,
    models: u64,
    drivers: Vec<DriverRow>,
    recent: Vec<RecentRow>,
}

pub(super) fn parse(value: &Value) -> View {
    let service = value.get("service");
    let metrics = value.get("metrics");
    let get_u64 = |root: Option<&Value>, key: &str| {
        root.and_then(|root| root.get(key))
            .and_then(Value::as_u64)
            .unwrap_or(0)
    };

    let drivers = value
        .get("drivers")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| DriverRow {
                    id: string(Some(item), "id"),
                    name: string(Some(item), "name"),
                    status: string(Some(item), "capability"),
                    version: string(Some(item), "version"),
                    models: item.get("models").and_then(Value::as_u64).unwrap_or(0),
                })
                .collect()
        })
        .unwrap_or_default();

    let recent = metrics
        .and_then(|metrics| metrics.get("recent"))
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .rev()
                .take(8)
                .map(|item| RecentRow {
                    model: string(Some(item), "model"),
                    status: item.get("status").and_then(Value::as_u64).unwrap_or(0),
                    ms: item.get("duration_ms").and_then(Value::as_u64).unwrap_or(0),
                })
                .collect()
        })
        .unwrap_or_default();

    View {
        version: string(service, "version"),
        base_url: string(service, "base_url"),
        key_masked: string(value.get("key"), "masked"),
        uptime: get_u64(metrics, "uptime_secs"),
        requests: get_u64(metrics, "requests"),
        errors: get_u64(metrics, "errors"),
        active: get_u64(metrics, "active"),
        average_ms: get_u64(metrics, "average_ms"),
        models: get_u64(value.get("models"), "total"),
        drivers,
        recent,
    }
}

fn string(value: Option<&Value>, key: &str) -> String {
    value
        .and_then(|value| value.get(key))
        .and_then(Value::as_str)
        .unwrap_or("-")
        .to_string()
}

pub(super) fn draw(frame: &mut ratatui::Frame, view: &View, notice: &str, confirm: bool) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Min(9),
            Constraint::Length(9),
            Constraint::Length(2),
        ])
        .split(frame.area());

    let header = Paragraph::new(vec![
        Line::from(vec![
            Span::styled(
                "pontoon ",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(view.version.clone(), Style::default().fg(Color::DarkGray)),
            Span::raw("  "),
            Span::styled(view.base_url.clone(), Style::default().fg(Color::White)),
        ]),
        Line::from(vec![
            Span::styled("key ", Style::default().fg(Color::DarkGray)),
            Span::raw(view.key_masked.clone()),
            Span::styled("   uptime ", Style::default().fg(Color::DarkGray)),
            Span::raw(format_duration(view.uptime)),
        ]),
    ])
    .block(Block::default().borders(Borders::ALL).title(" overview "));
    frame.render_widget(header, chunks[0]);

    let stats = Paragraph::new(Line::from(vec![
        Span::styled("models ", Style::default().fg(Color::DarkGray)),
        Span::raw(view.models.to_string()),
        Span::styled("   requests ", Style::default().fg(Color::DarkGray)),
        Span::raw(view.requests.to_string()),
        Span::styled("   active ", Style::default().fg(Color::DarkGray)),
        Span::raw(view.active.to_string()),
        Span::styled("   avg ", Style::default().fg(Color::DarkGray)),
        Span::raw(format!("{}ms", view.average_ms)),
        Span::styled("   errors ", Style::default().fg(Color::DarkGray)),
        Span::styled(
            view.errors.to_string(),
            Style::default().fg(if view.errors > 0 {
                Color::Red
            } else {
                Color::Green
            }),
        ),
    ]))
    .block(Block::default().borders(Borders::ALL).title(" traffic "));
    frame.render_widget(stats, chunks[1]);

    let rows: Vec<Row> = view
        .drivers
        .iter()
        .map(|driver| {
            Row::new(vec![
                Cell::from(driver.id.clone()),
                Cell::from(driver.name.clone()),
                Cell::from(driver.status.clone()).style(status_style(&driver.status)),
                Cell::from(driver.models.to_string()),
                Cell::from(driver.version.clone()),
            ])
        })
        .collect();
    let drivers = Table::new(
        rows,
        [
            Constraint::Length(10),
            Constraint::Length(18),
            Constraint::Length(13),
            Constraint::Length(7),
            Constraint::Min(10),
        ],
    )
    .header(
        Row::new(["ID", "NAME", "STATUS", "MODELS", "VERSION"])
            .style(Style::default().fg(Color::DarkGray)),
    )
    .block(Block::default().borders(Borders::ALL).title(" drivers "));
    frame.render_widget(drivers, chunks[2]);

    let rows: Vec<Row> = view
        .recent
        .iter()
        .map(|recent| {
            Row::new(vec![
                Cell::from(recent.model.clone()),
                Cell::from(recent.status.to_string()).style(if recent.status >= 400 {
                    Style::default().fg(Color::Red)
                } else {
                    Style::default().fg(Color::Green)
                }),
                Cell::from(format!("{}ms", recent.ms)),
            ])
        })
        .collect();
    let recent = Table::new(
        rows,
        [
            Constraint::Min(24),
            Constraint::Length(6),
            Constraint::Length(9),
        ],
    )
    .header(Row::new(["MODEL", "STATUS", "TIME"]).style(Style::default().fg(Color::DarkGray)))
    .block(
        Block::default()
            .borders(Borders::ALL)
            .title(" recent requests "),
    );
    frame.render_widget(recent, chunks[3]);

    let footer = if notice.is_empty() {
        "q quit · r refresh · k rotate api key".to_string()
    } else {
        notice.to_string()
    };
    let footer = Paragraph::new(footer).style(if notice.is_empty() {
        Style::default().fg(Color::DarkGray)
    } else {
        Style::default().fg(Color::Yellow)
    });
    frame.render_widget(footer, chunks[4]);

    if confirm {
        let area = centered(frame.area(), 58, 6);
        frame.render_widget(Clear, area);
        let prompt = Paragraph::new("Rotate the API key?\nAll clients must be updated.  [y/N]")
            .wrap(Wrap { trim: true })
            .style(Style::default().fg(Color::Yellow))
            .block(Block::default().borders(Borders::ALL).title(" confirm "));
        frame.render_widget(prompt, area);
    }
}

fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect {
        x: area.x + (area.width.saturating_sub(width)) / 2,
        y: area.y + (area.height.saturating_sub(height)) / 2,
        width,
        height,
    }
}

fn status_style(status: &str) -> Style {
    match status {
        "missing" => Style::default().fg(Color::Red),
        "needs_login" | "manual" | "detect-only" => Style::default().fg(Color::Yellow),
        _ => Style::default().fg(Color::Green),
    }
}

fn format_duration(seconds: u64) -> String {
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3600 {
        format!("{}m {}s", seconds / 60, seconds % 60)
    } else {
        format!("{}h {}m", seconds / 3600, (seconds % 3600) / 60)
    }
}
