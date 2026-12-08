//! Usage charts for the left side of the chat TUI.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::symbols;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Axis, Block, BorderType, Borders, Chart, Dataset, GraphType, Paragraph};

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
    draw_line(frame, rows[0], &state.metrics);
    let bottom = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(44), Constraint::Percentage(56)])
        .split(rows[1]);
    draw_donut(frame, bottom[0], &state.metrics);
    draw_legend(frame, bottom[1], &state.metrics);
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

fn draw_line(frame: &mut Frame, area: Rect, metrics: &MetricsView) {
    let title = format!(
        " usage · {} req · {} tok ",
        metrics.requests,
        compact(metrics.tokens)
    );
    if metrics.recent.is_empty() {
        frame.render_widget(
            Paragraph::new("no requests yet")
                .block(panel(title))
                .alignment(Alignment::Center)
                .style(Style::default().fg(DIM)),
            area,
        );
        return;
    }

    let points: Vec<(f64, f64)> = metrics
        .recent
        .iter()
        .enumerate()
        .map(|(index, point)| (index as f64, point.tokens as f64))
        .collect();
    let max_y = points
        .iter()
        .map(|(_, y)| *y)
        .fold(1.0_f64, f64::max)
        .max(1.0);
    let mid = (max_y / 2.0).round();
    let datasets = vec![
        Dataset::default()
            .name("tokens")
            .marker(symbols::Marker::Braille)
            .graph_type(GraphType::Line)
            .style(Style::default().fg(ACCENT))
            .data(&points),
    ];
    let chart = Chart::new(datasets)
        .block(panel(title))
        .x_axis(
            Axis::default()
                .title("recent requests")
                .style(Style::default().fg(DIM))
                .bounds([0.0, (points.len().saturating_sub(1)) as f64]),
        )
        .y_axis(
            Axis::default()
                .style(Style::default().fg(DIM))
                .bounds([0.0, max_y])
                .labels(vec![
                    Span::raw("0"),
                    Span::raw(compact(mid as u64)),
                    Span::raw(compact(max_y as u64)),
                ]),
        );
    frame.render_widget(chart, area);
}

fn draw_donut(frame: &mut Frame, area: Rect, metrics: &MetricsView) {
    let block = panel(" model share ");
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let slices = slices(metrics);
    if slices.is_empty() || inner.width < 6 || inner.height < 3 {
        frame.render_widget(
            Paragraph::new("no traffic")
                .alignment(Alignment::Center)
                .style(Style::default().fg(DIM)),
            inner,
        );
        return;
    }

    let width = inner.width as usize;
    let height = inner.height as usize;
    let center_x = (width as f64 - 1.0) / 2.0;
    let center_y = (height as f64 - 1.0) / 2.0;
    let radius = (width as f64 / 2.0 - 1.0).min(height as f64 - 1.0);
    let inner_radius = radius * 0.54;
    let total: u64 = slices.iter().map(|slice| slice.1).sum();
    if total == 0 || radius <= 0.0 {
        return;
    }

    let mut lines = Vec::with_capacity(height);
    for row in 0..height {
        let mut spans = Vec::with_capacity(width);
        for column in 0..width {
            let dx = column as f64 - center_x;
            let dy = (row as f64 - center_y) * 2.0;
            let distance = (dx * dx + dy * dy).sqrt();
            if distance >= inner_radius && distance <= radius {
                let mut angle = dy.atan2(dx);
                if angle < 0.0 {
                    angle += std::f64::consts::TAU;
                }
                let fraction = angle / std::f64::consts::TAU;
                spans.push(Span::styled(
                    "█",
                    Style::default().fg(color_for(fraction, &slices, total)),
                ));
            } else {
                spans.push(Span::raw(" "));
            }
        }
        lines.push(Line::from(spans));
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

fn draw_legend(frame: &mut Frame, area: Rect, metrics: &MetricsView) {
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
    lines.push(Line::from(""));

    let slices = slices(metrics);
    let total: u64 = slices.iter().map(|slice| slice.1).sum();
    for (model, requests, color) in &slices {
        let percent = if total == 0 {
            0.0
        } else {
            *requests as f64 * 100.0 / total as f64
        };
        lines.push(Line::from(vec![
            Span::styled("● ", Style::default().fg(*color)),
            Span::styled(
                short(model, width.saturating_sub(14)),
                Style::default().fg(TEXT),
            ),
            Span::styled(format!("  {:>4.1}%", percent), Style::default().fg(DIM)),
        ]));
    }

    if let Some((day, stats)) = metrics.by_day.last() {
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled(format!("{day} "), Style::default().fg(DIM)),
            Span::styled(
                format!("{} req · {} tok", stats.requests, compact(stats.tokens)),
                Style::default().fg(TEXT),
            ),
        ]));
    }
    if metrics.active > 0 {
        lines.push(Line::from(Span::styled(
            format!("{} active request(s)", metrics.active),
            Style::default().fg(YELLOW),
        )));
    }

    frame.render_widget(Paragraph::new(lines).block(block), area);
}

fn slices(metrics: &MetricsView) -> Vec<(String, u64, Color)> {
    let mut out = Vec::new();
    let mut other = 0u64;
    for (index, (model, stats)) in metrics.by_model.iter().enumerate() {
        if index < 5 {
            out.push((
                model.clone(),
                stats.requests,
                PALETTE[index % PALETTE.len()],
            ));
        } else {
            other += stats.requests;
        }
    }
    if other > 0 {
        out.push(("other".to_string(), other, PALETTE[6]));
    }
    out
}

fn color_for(fraction: f64, slices: &[(String, u64, Color)], total: u64) -> Color {
    let mut seen = 0u64;
    let target = (fraction * total as f64) as u64;
    for (_, requests, color) in slices {
        seen += requests;
        if seen > target {
            return *color;
        }
    }
    slices
        .last()
        .map(|slice| slice.2)
        .unwrap_or(Color::DarkGray)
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
