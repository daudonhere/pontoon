//! Rendering for the interactive chat TUI.

use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

use super::state::{Role, State};
use super::style::{body_style, role_header, status_color, wrap_text};

const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

pub fn draw(frame: &mut Frame, state: &State) {
    let input_height = (state.input.matches('\n').count() as u16 + 3).clamp(5, 10);
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4),
            Constraint::Min(6),
            Constraint::Length(input_height),
            Constraint::Length(1),
        ])
        .split(frame.area());

    draw_header(frame, chunks[0], state);
    draw_chat(frame, chunks[1], state);
    draw_input(frame, chunks[2], state);
    draw_footer(frame, chunks[3], state);

    if state.picker.is_some() {
        draw_picker(frame, state);
    }
}

fn draw_header(frame: &mut Frame, area: Rect, state: &State) {
    let daemon = if state.daemon_running {
        Span::styled("up", Style::default().fg(Color::Green))
    } else {
        Span::styled("down", Style::default().fg(Color::Red))
    };
    let model = if !state.model.is_empty() {
        state.model.clone()
    } else if state.loading_models {
        "loading…".to_string()
    } else {
        "no model".to_string()
    };
    let stream = if state.streaming {
        format!(
            "  {} streaming",
            SPINNER[(state.tick as usize) % SPINNER.len()]
        )
    } else {
        String::new()
    };

    let lines = vec![
        Line::from(vec![
            Span::styled(
                "pontoon",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" ‿‿", Style::default().fg(Color::Magenta)),
            Span::styled("  local model bridge", Style::default().fg(Color::DarkGray)),
        ]),
        Line::from(vec![
            Span::styled("endpoint ", Style::default().fg(Color::DarkGray)),
            Span::raw(state.endpoint.clone()),
            Span::styled("   daemon ", Style::default().fg(Color::DarkGray)),
            daemon,
            Span::styled("   model ", Style::default().fg(Color::DarkGray)),
            Span::styled(model, Style::default().fg(Color::White)),
            Span::styled(stream, Style::default().fg(Color::Yellow)),
        ]),
    ];
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::DarkGray));
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

fn draw_chat(frame: &mut Frame, area: Rect, state: &State) {
    let width = area.width.saturating_sub(4).max(12) as usize;
    let mut lines: Vec<Line<'static>> = Vec::new();

    for (index, message) in state.messages.iter().enumerate() {
        if index > 0 {
            lines.push(Line::from(""));
        }
        lines.push(role_header(message.role));
        let mut text = message.text.clone();
        if state.streaming
            && message.role == Role::Assistant
            && index + 1 == state.messages.len()
            && !text.is_empty()
        {
            text.push('▌');
        }
        for line in wrap_text(&text, width) {
            lines.push(Line::from(Span::styled(line, body_style(message.role))));
        }
    }

    let inner = area.height.saturating_sub(2) as usize;
    let total = lines.len();
    let scroll = total
        .saturating_sub(inner)
        .saturating_sub(state.scroll_back);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::DarkGray))
        .title(Span::styled(" chat ", Style::default().fg(Color::Cyan)));

    frame.render_widget(
        Paragraph::new(lines)
            .block(block)
            .scroll((scroll.min(u16::MAX as usize) as u16, 0)),
        area,
    );
}

fn draw_input(frame: &mut Frame, area: Rect, state: &State) {
    let chars: Vec<char> = state.input.chars().collect();
    let cursor = state.cursor.min(chars.len());
    let before: String = chars[..cursor].iter().collect();
    let after: String = chars[cursor..].iter().collect();

    let mut spans = vec![
        Span::styled(
            "› ",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(before),
        Span::styled(
            "▌",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::REVERSED),
        ),
        Span::raw(after),
    ];
    if state.input.is_empty() {
        spans.push(Span::styled(
            "  type a message or /help",
            Style::default().fg(Color::DarkGray),
        ));
    }

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::DarkGray))
        .title(Span::styled(" message ", Style::default().fg(Color::Cyan)));
    frame.render_widget(
        Paragraph::new(Line::from(spans))
            .block(block)
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn draw_footer(frame: &mut Frame, area: Rect, state: &State) {
    let line = if let Some(notice) = &state.notice {
        Line::from(vec![
            Span::styled("● ", Style::default().fg(Color::Yellow)),
            Span::styled(notice.clone(), Style::default().fg(Color::Yellow)),
        ])
    } else if state.streaming {
        Line::from(vec![
            Span::styled(
                format!("{} ", SPINNER[(state.tick as usize) % SPINNER.len()]),
                Style::default().fg(Color::Yellow),
            ),
            Span::styled("streaming", Style::default().fg(Color::Yellow)),
            Span::styled(
                "   esc stop displaying · ctrl+c quit",
                Style::default().fg(Color::DarkGray),
            ),
        ])
    } else {
        let mut spans = vec![
            Span::styled("enter", Style::default().fg(Color::Cyan)),
            Span::styled(" send   ", Style::default().fg(Color::DarkGray)),
            Span::styled("ctrl+j", Style::default().fg(Color::Cyan)),
            Span::styled(" newline   ", Style::default().fg(Color::DarkGray)),
            Span::styled("/help", Style::default().fg(Color::Cyan)),
            Span::styled(" commands   ", Style::default().fg(Color::DarkGray)),
            Span::styled("ctrl+c", Style::default().fg(Color::Cyan)),
            Span::styled(" quit", Style::default().fg(Color::DarkGray)),
        ];
        if let Some(usage) = state.usage {
            spans.push(Span::styled(
                format!(
                    "   tokens {}/{}",
                    usage.prompt_tokens, usage.completion_tokens
                ),
                Style::default().fg(Color::DarkGray),
            ));
        }
        Line::from(spans)
    };
    frame.render_widget(Paragraph::new(line), area);
}

fn draw_picker(frame: &mut Frame, state: &State) {
    let area = frame.area();
    let width = (area.width * 4 / 5).clamp(40, 110).min(area.width);
    let height = (area.height * 3 / 4).clamp(12, 32).min(area.height);
    let rect = Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    };
    frame.render_widget(Clear, rect);

    let picker = state.picker.as_ref().expect("picker is open");
    let filtered = state.filtered_models();
    let selected = picker.selected.min(filtered.len().saturating_sub(1));
    let inner = rect.height.saturating_sub(2) as usize;
    let window = inner.saturating_sub(4).max(1);
    let start = selected.saturating_sub(window / 2);
    let end = (start + window).min(filtered.len());

    let mut lines = vec![
        Line::from(vec![
            Span::styled("filter  ", Style::default().fg(Color::DarkGray)),
            Span::raw(picker.query.clone()),
            Span::styled("▌", Style::default().fg(Color::Cyan)),
        ]),
        Line::from(""),
    ];
    for (index, model) in filtered.iter().enumerate().take(end).skip(start) {
        let chosen = index == selected;
        lines.push(Line::from(vec![
            Span::styled(
                if chosen { "› " } else { "  " },
                Style::default().fg(Color::Cyan),
            ),
            Span::styled(
                model.id.clone(),
                if chosen {
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                },
            ),
            Span::styled(
                format!("  {}", model.status),
                Style::default().fg(status_color(&model.status)),
            ),
        ]));
        if chosen && !model.name.is_empty() && model.name != model.id {
            lines.push(Line::from(Span::styled(
                format!("    {}", model.name),
                Style::default().fg(Color::DarkGray),
            )));
        }
    }
    if filtered.is_empty() {
        lines.push(Line::from(Span::styled(
            "  no model matches this filter",
            Style::default().fg(Color::DarkGray),
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled("↑↓", Style::default().fg(Color::Cyan)),
        Span::styled(" move   ", Style::default().fg(Color::DarkGray)),
        Span::styled("enter", Style::default().fg(Color::Cyan)),
        Span::styled(" select   ", Style::default().fg(Color::DarkGray)),
        Span::styled("esc", Style::default().fg(Color::Cyan)),
        Span::styled(" close", Style::default().fg(Color::DarkGray)),
    ]));

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan))
        .title(Span::styled(
            format!(" models · {} ", filtered.len()),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ));
    frame.render_widget(
        Paragraph::new(lines)
            .block(block)
            .wrap(Wrap { trim: false }),
        rect,
    );
}
