//! Copy menu overlay.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};

use super::charts::{ACCENT, MAGENTA};
use super::copy::MENU;
use super::state::State;

pub fn draw(frame: &mut Frame, state: &State) {
    let area = frame.area();
    let width = 66.min(area.width.saturating_sub(4)).max(30);
    let height = (MENU.len() as u16 + 5).min(area.height);
    let rect = Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    };
    frame.render_widget(Clear, rect);

    let selected = state
        .copy_menu
        .unwrap_or(0)
        .min(MENU.len().saturating_sub(1));
    let mut lines = Vec::new();
    for (index, (what, description)) in MENU.iter().enumerate() {
        let chosen = index == selected;
        lines.push(Line::from(vec![
            Span::styled(
                if chosen { "› " } else { "  " },
                Style::default().fg(ACCENT),
            ),
            Span::styled(
                format!("{what:<10}"),
                if chosen {
                    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                },
            ),
            Span::styled(
                preview(state, what, description),
                Style::default().fg(Color::DarkGray),
            ),
        ]));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled("enter", Style::default().fg(ACCENT)),
        Span::styled(" copy   ", Style::default().fg(Color::DarkGray)),
        Span::styled("esc", Style::default().fg(ACCENT)),
        Span::styled(" close", Style::default().fg(Color::DarkGray)),
    ]));

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(MAGENTA))
        .title(Span::styled(
            " copy to clipboard ",
            Style::default().fg(MAGENTA).add_modifier(Modifier::BOLD),
        ));
    frame.render_widget(
        Paragraph::new(lines)
            .block(block)
            .wrap(Wrap { trim: false }),
        rect,
    );
}

fn preview(state: &State, what: &str, description: &str) -> String {
    match what {
        "url" => truncate(&state.endpoint, 40),
        "key" => truncate(&state.key, 40),
        "model" => truncate(&state.model, 40),
        _ => description.to_string(),
    }
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{cut}…")
}
