//! Usage chart and breakdown for the left side of the chat TUI.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Bar, BarChart, Block, BorderType, Borders, Paragraph};

use crate::client::MetricsView;

use super::state::State;

pub const ACCENT: Color = Color::Rgb(96, 205, 220);
pub const MAGENTA: Color = Color::Rgb(196, 140, 240);
const GREEN: Color = Color::Rgb(120, 220, 160);
const YELLOW: Color = Color::Rgb(240, 200, 120);
const ORANGE: Color = Color::Rgb(240, 150, 100);
const BLUE: Color = Color::Rgb(120, 160, 250);
const DIM: Color = Color::Rgb(110, 118, 138);
const TEXT: Color = Color::Rgb(220, 224, 235);

const PALETTE: [Color; 7] = [ACCENT, MAGENTA, GREEN, YELLOW, ORANGE, BLUE, DIM];

pub fn draw(frame: &mut Frame, area: Rect, state: &State) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(58), Constraint::Percentage(42)])
        .split(area);
    draw_bars(frame, rows[0], &state.metrics);
    draw_breakdown(frame, rows[1], &state.metrics);
}

pub fn panel(title: impl Into<String>) -> Block<'static> {
    let title = title.into();
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::Rgb(58, 66, 82)));
    if title.is_empty() {
        block
    } else {
        block.title(Span::styled(title, Style::default().fg(ACCENT)))
    }
}

fn draw_bars(frame: &mut Frame, area: Rect, metrics: &MetricsView) {
    let groups = groups(metrics, 6);
    let max = groups.iter().map(|group| group.2).max().unwrap_or(0);
    let title = format!(
        " usage · tokens by model · {} tok ",
        compact(metrics.tokens)
    );
    if groups.is_empty() || max == 0 {
        frame.render_widget(
            Paragraph::new("no token usage yet")
                .block(panel(title))
                .alignment(Alignment::Center)
                .style(Style::default().fg(DIM)),
            area,
        );
        return;
    }

    let bars: Vec<Bar> = groups
        .iter()
        .filter(|group| group.2 > 0)
        .map(|(model, _, tokens, color)| {
            Bar::default()
                .value(*tokens)
                .label(short(model, 12))
                .style(Style::default().fg(*color))
        })
        .collect();
    let chart = BarChart::new(bars)
        .block(panel(title))
        .max(max)
        .bar_width(12)
        .bar_gap(2)
        .bar_style(Style::default().fg(ACCENT))
        .label_style(Style::default().fg(DIM));
    frame.render_widget(chart, area);
}

fn draw_breakdown(frame: &mut Frame, area: Rect, metrics: &MetricsView) {
    let block = panel(" breakdown ");
    let inner = block.inner(area);
    let width = inner.width.saturating_sub(2) as usize;
    let mut lines = Vec::new();
    lines.push(Line::from(vec![
        Span::styled("total ", Style::default().fg(DIM)),
        Span::styled(
            format!("{} req", metrics.requests),
            Style::default().fg(TEXT),
        ),
        Span::styled("   tokens ", Style::default().fg(DIM)),
        Span::styled(compact(metrics.tokens), Style::default().fg(TEXT)),
        Span::styled("   avg ", Style::default().fg(DIM)),
        Span::styled(
            format!("{}ms", metrics.average_ms),
            Style::default().fg(TEXT),
        ),
    ]));
    if metrics.errors > 0 {
        lines.push(Line::from(vec![
            Span::styled("errors ", Style::default().fg(DIM)),
            Span::styled(metrics.errors.to_string(), Style::default().fg(YELLOW)),
            Span::styled("   active ", Style::default().fg(DIM)),
            Span::styled(metrics.active.to_string(), Style::default().fg(YELLOW)),
        ]));
    }
    lines.push(Line::from(""));

    let groups = groups(metrics, 6);
    let total: u64 = groups.iter().map(|group| group.1).sum();
    for (model, requests, tokens, color) in &groups {
        let percent = if total == 0 {
            0.0
        } else {
            *requests as f64 * 100.0 / total as f64
        };
        lines.push(Line::from(vec![
            Span::styled("● ", Style::default().fg(*color)),
            Span::styled(
                short(model, width.saturating_sub(22)),
                Style::default().fg(TEXT),
            ),
            Span::styled(format!("  {percent:>4.1}%"), Style::default().fg(DIM)),
            Span::styled(
                format!("   {} req · {} tok", compact(*requests), compact(*tokens)),
                Style::default().fg(DIM),
            ),
        ]));
    }
    if groups.is_empty() {
        lines.push(Line::from(Span::styled(
            "no traffic yet",
            Style::default().fg(DIM),
        )));
    }

    if let Some((day, stats)) = metrics.by_day.last() {
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled(format!("{day} "), Style::default().fg(DIM)),
            Span::styled(
                format!("{} req · {} tok", stats.requests, compact(stats.tokens)),
                Style::default().fg(TEXT),
            ),
            Span::styled(
                format!("   uptime {}s", metrics.uptime_secs),
                Style::default().fg(DIM),
            ),
        ]));
    }

    frame.render_widget(Paragraph::new(lines).block(block), area);
}

fn groups(metrics: &MetricsView, limit: usize) -> Vec<(String, u64, u64, Color)> {
    let mut out = Vec::new();
    let mut other_requests = 0u64;
    let mut other_tokens = 0u64;
    for (index, (model, stats)) in metrics.by_model.iter().enumerate() {
        if index < limit {
            out.push((
                model.clone(),
                stats.requests,
                stats.tokens,
                PALETTE[index % PALETTE.len()],
            ));
        } else {
            other_requests += stats.requests;
            other_tokens += stats.tokens;
        }
    }
    if other_requests > 0 {
        out.push((
            "other".to_string(),
            other_requests,
            other_tokens,
            PALETTE[limit % PALETTE.len()],
        ));
    }
    out
}

fn short(text: &str, max: usize) -> String {
    let text = text.strip_prefix("pontoon/").unwrap_or(text);
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{cut}…")
}

fn compact(value: u64) -> String {
    if value >= 1_000_000 {
        format!("{:.1}m", value as f64 / 1_000_000.0)
    } else if value >= 1_000 {
        format!("{:.1}k", value as f64 / 1_000.0)
    } else {
        value.to_string()
    }
}
