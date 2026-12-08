//! Chat transcript rendered as bubbles.

use ratatui::layout::Alignment;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use super::state::{Role, State};
use super::style::wrap_text;

const USER_BG: Color = Color::Rgb(22, 64, 82);
const USER_FG: Color = Color::Rgb(236, 246, 250);
const ASSISTANT_BG: Color = Color::Rgb(40, 42, 54);
const ASSISTANT_FG: Color = Color::Rgb(216, 220, 232);
const LABEL_USER: Color = Color::Rgb(96, 205, 220);
const LABEL_ASSISTANT: Color = Color::Rgb(196, 140, 240);
const SYSTEM: Color = Color::Rgb(125, 132, 152);
const ERROR: Color = Color::Rgb(240, 130, 130);

pub fn transcript_lines(state: &State, width: usize) -> Vec<Line<'static>> {
    let width = width.max(10);
    let mut lines = Vec::new();
    for (index, message) in state.messages.iter().enumerate() {
        if index > 0 {
            lines.push(Line::from(""));
        }
        match message.role {
            Role::System | Role::Error => {
                let (label, color) = if message.role == Role::System {
                    ("system", SYSTEM)
                } else {
                    ("error", ERROR)
                };
                lines.push(Line::from(Span::styled(
                    format!("· {label}"),
                    Style::default().fg(color).add_modifier(Modifier::BOLD),
                )));
                for line in wrap_text(&message.text, width.saturating_sub(2).max(8)) {
                    lines.push(Line::from(Span::styled(
                        format!("  {line}"),
                        Style::default().fg(color),
                    )));
                }
            }
            Role::User | Role::Assistant => {
                let user = message.role == Role::User;
                let last = index + 1 == state.messages.len();
                let mut text = message.text.clone();
                if state.streaming && !user && last && !text.is_empty() {
                    text.push('▌');
                }
                let wrapped = wrap_text(&text, width.saturating_sub(7).max(8));
                let content_width = wrapped
                    .iter()
                    .map(|line| line.chars().count())
                    .max()
                    .unwrap_or(0)
                    .min(width.saturating_sub(4));
                let bubble_width = content_width + 2;

                let label = if user { "you" } else { "pontoon" };
                let label_color = if user { LABEL_USER } else { LABEL_ASSISTANT };
                let mut header = Line::from(Span::styled(
                    format!(" {label}"),
                    Style::default()
                        .fg(label_color)
                        .add_modifier(Modifier::BOLD),
                ));
                if user {
                    header = header.alignment(Alignment::Right);
                }
                lines.push(header);

                let style = if user {
                    Style::default().fg(USER_FG).bg(USER_BG)
                } else {
                    Style::default().fg(ASSISTANT_FG).bg(ASSISTANT_BG)
                };
                for line in wrapped {
                    let padded = format!(" {line:<content_width$} ");
                    let indent = if user {
                        width.saturating_sub(bubble_width)
                    } else {
                        0
                    };
                    let mut spans = Vec::new();
                    if indent > 0 {
                        spans.push(Span::raw(" ".repeat(indent)));
                    }
                    spans.push(Span::styled(padded, style));
                    lines.push(Line::from(spans));
                }
            }
        }
    }
    lines
}
