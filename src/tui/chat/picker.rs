//! Model picker overlay.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};

use super::charts::{ACCENT, MAGENTA};
use super::state::State;
use super::style::status_color;

pub fn draw(frame: &mut Frame, state: &State) {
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
            Span::styled("▌", Style::default().fg(ACCENT)),
        ]),
        Line::from(""),
    ];
    for (index, model) in filtered.iter().enumerate().take(end).skip(start) {
        let chosen = index == selected;
        lines.push(Line::from(vec![
            Span::styled(
                if chosen { "› " } else { "  " },
                Style::default().fg(ACCENT),
            ),
            Span::styled(
                model.id.clone(),
                if chosen {
                    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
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
        Span::styled("↑↓", Style::default().fg(ACCENT)),
        Span::styled(" move   ", Style::default().fg(Color::DarkGray)),
        Span::styled("enter", Style::default().fg(ACCENT)),
        Span::styled(" select   ", Style::default().fg(Color::DarkGray)),
        Span::styled("esc", Style::default().fg(ACCENT)),
        Span::styled(" close", Style::default().fg(Color::DarkGray)),
    ]));

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(MAGENTA))
        .title(Span::styled(
            format!(" models · {} ", filtered.len()),
            Style::default().fg(MAGENTA).add_modifier(Modifier::BOLD),
        ));
    frame.render_widget(
        Paragraph::new(lines)
            .block(block)
            .wrap(Wrap { trim: false }),
        rect,
    );
}
