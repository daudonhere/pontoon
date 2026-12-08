//! Styling and text layout helpers for the chat TUI.

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use super::state::Role;

pub(super) fn role_header(role: Role) -> Line<'static> {
    match role {
        Role::User => Line::from(Span::styled(
            "▌ you",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )),
        Role::Assistant => Line::from(Span::styled(
            "▌ pontoon",
            Style::default()
                .fg(Color::Magenta)
                .add_modifier(Modifier::BOLD),
        )),
        Role::System => Line::from(Span::styled(
            "· system",
            Style::default().fg(Color::DarkGray),
        )),
        Role::Error => Line::from(Span::styled(
            "! error",
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        )),
    }
}

pub(super) fn body_style(role: Role) -> Style {
    match role {
        Role::User => Style::default().fg(Color::White),
        Role::Assistant => Style::default().fg(Color::Gray),
        Role::System => Style::default().fg(Color::DarkGray),
        Role::Error => Style::default().fg(Color::Red),
    }
}

pub(super) fn status_color(status: &str) -> Color {
    match status {
        "ready" | "listed" => Color::Green,
        "needs_login" => Color::Yellow,
        "error" | "missing" => Color::Red,
        _ => Color::DarkGray,
    }
}

pub(super) fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let width = width.max(8);
    let mut out = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut line = String::new();
        for word in paragraph.split(' ') {
            let mut word = word;
            loop {
                let used = line.chars().count();
                let word_len = word.chars().count();
                if used == 0 && word_len > width {
                    let chunk: String = word.chars().take(width).collect();
                    let taken = chunk.len();
                    out.push(chunk);
                    word = &word[taken..];
                    continue;
                }
                if used == 0 {
                    line.push_str(word);
                    break;
                }
                if used + 1 + word_len <= width {
                    line.push(' ');
                    line.push_str(word);
                    break;
                }
                out.push(std::mem::take(&mut line));
            }
        }
        if !line.is_empty() {
            out.push(line);
        }
    }
    out
}
