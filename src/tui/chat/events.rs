//! Keyboard and paste handling for the chat TUI.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::commands;
use super::copy;
use super::state::State;

pub enum Action {
    None,
    Submit(String),
    Quit,
}

pub fn handle_key(state: &mut State, key: KeyEvent) -> Action {
    if state.copy_menu.is_some() {
        handle_copy_menu(state, key);
        return Action::None;
    }
    if state.picker.is_some() {
        handle_picker(state, key);
        return Action::None;
    }

    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);

    match key.code {
        KeyCode::Char('c') | KeyCode::Char('q') if ctrl => Action::Quit,
        KeyCode::Char('j') if ctrl => {
            state.insert_char('\n');
            Action::None
        }
        KeyCode::Char('u') if ctrl => {
            state.input.clear();
            state.cursor = 0;
            Action::None
        }
        KeyCode::Char('y') if ctrl => {
            copy::response(state);
            Action::None
        }
        KeyCode::Char('o') if ctrl => {
            copy::open(state);
            Action::None
        }
        KeyCode::Char('a') if ctrl => {
            state.line_home();
            Action::None
        }
        KeyCode::Char('e') if ctrl => {
            state.line_end();
            Action::None
        }
        KeyCode::Enter if alt || key.modifiers.contains(KeyModifiers::SHIFT) => {
            state.insert_char('\n');
            Action::None
        }
        KeyCode::Enter => {
            let text = state.take_input();
            if text.trim().is_empty() {
                Action::None
            } else {
                Action::Submit(text)
            }
        }
        KeyCode::Tab => {
            complete_command(state);
            Action::None
        }
        KeyCode::Backspace => {
            state.backspace();
            Action::None
        }
        KeyCode::Delete => {
            state.delete();
            Action::None
        }
        KeyCode::Left => {
            state.left();
            Action::None
        }
        KeyCode::Right => {
            state.right();
            Action::None
        }
        KeyCode::Home => {
            state.line_home();
            Action::None
        }
        KeyCode::End => {
            state.line_end();
            Action::None
        }
        KeyCode::Up => {
            state.history_prev();
            Action::None
        }
        KeyCode::Down => {
            state.history_next();
            Action::None
        }
        KeyCode::PageUp => {
            state.scroll_back = state.scroll_back.saturating_add(5);
            Action::None
        }
        KeyCode::PageDown => {
            state.scroll_back = state.scroll_back.saturating_sub(5);
            Action::None
        }
        KeyCode::Esc => {
            if state.streaming {
                state.streaming = false;
                state.stream_started = None;
                state.chat_rx = None;
                state.notice("stopped displaying the reply; the daemon may still be finishing");
            } else {
                state.notice = None;
            }
            Action::None
        }
        KeyCode::Char(ch) if !ctrl && !alt => {
            state.insert_char(ch);
            Action::None
        }
        _ => Action::None,
    }
}

pub fn handle_paste(state: &mut State, text: &str) {
    if state.picker.is_some() {
        for ch in text.chars().filter(|ch| *ch != '\r') {
            if ch == '\n' {
                continue;
            }
            state.picker_push(ch);
        }
        return;
    }
    state.insert_text(text);
}

fn handle_copy_menu(state: &mut State, key: KeyEvent) {
    match key.code {
        KeyCode::Esc => copy::close(state),
        KeyCode::Enter => copy::choose(state),
        KeyCode::Up => copy::move_selection(state, -1),
        KeyCode::Down => copy::move_selection(state, 1),
        _ => {}
    }
}

fn handle_picker(state: &mut State, key: KeyEvent) {
    match key.code {
        KeyCode::Esc => state.picker = None,
        KeyCode::Enter => state.picker_choose(),
        KeyCode::Up => state.picker_move(-1),
        KeyCode::Down => state.picker_move(1),
        KeyCode::PageUp => state.picker_move(-10),
        KeyCode::PageDown => state.picker_move(10),
        KeyCode::Backspace => state.picker_pop(),
        KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
            state.picker_push(ch)
        }
        _ => {}
    }
}

fn complete_command(state: &mut State) {
    let trimmed = state.input.trim_start();
    if !trimmed.starts_with('/') || trimmed.contains(' ') {
        return;
    }
    let prefix = trimmed.trim_end();
    let matches: Vec<&str> = commands::COMMANDS
        .iter()
        .map(|(command, _)| *command)
        .filter(|command| command.starts_with(prefix))
        .collect();
    if let Some(first) = matches.first() {
        let rest = if matches.len() == 1 { " " } else { "" };
        state.input = format!("{first}{rest}");
        state.cursor = state.input.chars().count();
    }
}
