//! Layout for the chat TUI: header, charts, chat column, footer.

use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use super::charts::{self, ACCENT, MAGENTA, panel};
use super::commands;
use super::state::State;
use super::{bubbles, copy_menu, picker};

const DIM: Color = Color::Rgb(110, 118, 138);
const TEXT: Color = Color::Rgb(220, 224, 235);
const GREEN: Color = Color::Rgb(120, 220, 160);
const RED: Color = Color::Rgb(240, 130, 130);
const YELLOW: Color = Color::Rgb(240, 200, 120);

pub fn draw(frame: &mut Frame, state: &State) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(5),
            Constraint::Min(8),
            Constraint::Length(1),
        ])
        .split(frame.area());

    draw_header(frame, chunks[0], state);

    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(70), Constraint::Percentage(30)])
        .split(chunks[1]);
    charts::draw(frame, columns[0], state);
    draw_chat(frame, columns[1], state);
    draw_footer(frame, chunks[2], state);

    if state.picker.is_some() {
        picker::draw(frame, state);
    }
    if state.copy_menu.is_some() {
        copy_menu::draw(frame, state);
    }
}

fn draw_header(frame: &mut Frame, area: Rect, state: &State) {
    let daemon = if state.daemon_running {
        Span::styled("up", Style::default().fg(GREEN))
    } else {
        Span::styled("down", Style::default().fg(RED))
    };
    let lines = vec![
        Line::from(vec![
            Span::styled("endpoint : ", Style::default().fg(DIM)),
            Span::styled(state.endpoint.clone(), Style::default().fg(TEXT)),
        ]),
        Line::from(vec![
            Span::styled("key : ", Style::default().fg(DIM)),
            Span::styled(state.key.clone(), Style::default().fg(YELLOW)),
        ]),
        Line::from(vec![
            Span::styled("total models : ", Style::default().fg(DIM)),
            Span::styled(state.models.len().to_string(), Style::default().fg(MAGENTA)),
            Span::styled("    daemon : ", Style::default().fg(DIM)),
            daemon,
        ]),
    ];
    frame.render_widget(Paragraph::new(lines).block(panel("")), area);
}

fn draw_chat(frame: &mut Frame, area: Rect, state: &State) {
    let palette = palette_entries(state);
    let palette_height = if palette.is_empty() {
        0
    } else {
        (palette.len() as u16 + 2).min(8)
    };
    let input_height = (state.input.matches('\n').count() as u16 + 3).clamp(4, 8);
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(4),
            Constraint::Length(palette_height),
            Constraint::Length(input_height),
        ])
        .split(area);

    let inner_width = chunks[0].width.saturating_sub(2) as usize;
    let lines = bubbles::transcript_lines(state, inner_width);
    let inner_height = chunks[0].height.saturating_sub(2) as usize;
    let scroll = lines
        .len()
        .saturating_sub(inner_height)
        .saturating_sub(state.scroll_back);
    frame.render_widget(
        Paragraph::new(lines)
            .block(panel(" chat "))
            .scroll((scroll.min(u16::MAX as usize) as u16, 0)),
        chunks[0],
    );

    if palette_height > 0 {
        let width = chunks[1].width.saturating_sub(4) as usize;
        let lines: Vec<Line> = palette
            .iter()
            .take(palette_height.saturating_sub(2) as usize)
            .map(|(command, description)| {
                Line::from(vec![
                    Span::styled(
                        format!("{command:<14}"),
                        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        truncate(description, width.saturating_sub(14)),
                        Style::default().fg(DIM),
                    ),
                ])
            })
            .collect();
        frame.render_widget(Paragraph::new(lines).block(panel(" commands ")), chunks[1]);
    }

    draw_input(frame, chunks[2], state);
}

fn draw_input(frame: &mut Frame, area: Rect, state: &State) {
    let chars: Vec<char> = state.input.chars().collect();
    let cursor = state.cursor.min(chars.len());
    let before: String = chars[..cursor].iter().collect();
    let after: String = chars[cursor..].iter().collect();

    let mut spans = vec![
        Span::styled(
            "› ",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ),
        Span::raw(before),
        Span::styled(
            "▌",
            Style::default().fg(ACCENT).add_modifier(Modifier::REVERSED),
        ),
        Span::raw(after),
    ];
    if state.input.is_empty() {
        spans.push(Span::styled(
            "  type a message or /help",
            Style::default().fg(DIM),
        ));
    }
    frame.render_widget(
        Paragraph::new(Line::from(spans))
            .block(panel(" message "))
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn draw_footer(frame: &mut Frame, area: Rect, state: &State) {
    let line = if let Some(notice) = &state.notice {
        Line::from(vec![
            Span::styled("● ", Style::default().fg(YELLOW)),
            Span::styled(notice.clone(), Style::default().fg(YELLOW)),
        ])
    } else if state.streaming {
        let elapsed = state
            .stream_started
            .map(|started| started.elapsed().as_secs())
            .unwrap_or(0);
        Line::from(vec![
            Span::styled("● ", Style::default().fg(YELLOW)),
            Span::styled(format!("streaming {elapsed}s"), Style::default().fg(YELLOW)),
            Span::styled(
                "    esc stop displaying · ctrl+c quit",
                Style::default().fg(DIM),
            ),
            Span::styled(
                format!("    model {}", short_model(&state.model)),
                Style::default().fg(DIM),
            ),
        ])
    } else {
        let mut spans = vec![
            Span::styled("enter", Style::default().fg(ACCENT)),
            Span::styled(" send   ", Style::default().fg(DIM)),
            Span::styled("ctrl+j", Style::default().fg(ACCENT)),
            Span::styled(" newline   ", Style::default().fg(DIM)),
            Span::styled("/help", Style::default().fg(ACCENT)),
            Span::styled(" commands   ", Style::default().fg(DIM)),
            Span::styled("ctrl+y", Style::default().fg(ACCENT)),
            Span::styled(" copy   ", Style::default().fg(DIM)),
            Span::styled("ctrl+c", Style::default().fg(ACCENT)),
            Span::styled(" quit", Style::default().fg(DIM)),
        ];
        if !state.model.is_empty() {
            spans.push(Span::styled(
                format!("    model {}", short_model(&state.model)),
                Style::default().fg(DIM),
            ));
        }
        if let Some(usage) = state.usage {
            spans.push(Span::styled(
                format!(
                    "   tokens {}/{}",
                    usage.prompt_tokens, usage.completion_tokens
                ),
                Style::default().fg(DIM),
            ));
        }
        Line::from(spans)
    };
    frame.render_widget(Paragraph::new(line), area);
}

fn palette_entries(state: &State) -> Vec<(&'static str, &'static str)> {
    if state.picker.is_some() {
        return Vec::new();
    }
    let trimmed = state.input.trim_start();
    if !trimmed.starts_with('/') || trimmed.contains(' ') {
        return Vec::new();
    }
    commands::palette(trimmed)
}

fn short_model(model: &str) -> String {
    model.strip_prefix("pontoon/").unwrap_or(model).to_string()
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{cut}…")
}
