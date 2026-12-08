//! Text editing and history for the chat input.

use super::state::State;

impl State {
    pub fn input_len(&self) -> usize {
        self.input.chars().count()
    }

    fn byte_at(&self, position: usize) -> usize {
        self.input
            .char_indices()
            .nth(position)
            .map(|(byte, _)| byte)
            .unwrap_or(self.input.len())
    }

    pub fn insert_char(&mut self, ch: char) {
        let position = self.byte_at(self.cursor);
        self.input.insert(position, ch);
        self.cursor += 1;
        self.history_at = None;
    }

    pub fn insert_text(&mut self, text: &str) {
        let position = self.byte_at(self.cursor);
        self.input.insert_str(position, text);
        self.cursor += text.chars().count();
        self.history_at = None;
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let start = self.byte_at(self.cursor - 1);
        let end = self.byte_at(self.cursor);
        self.input.replace_range(start..end, "");
        self.cursor -= 1;
    }

    pub fn delete(&mut self) {
        if self.cursor >= self.input_len() {
            return;
        }
        let start = self.byte_at(self.cursor);
        let end = self.byte_at(self.cursor + 1);
        self.input.replace_range(start..end, "");
    }

    pub fn left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn right(&mut self) {
        self.cursor = (self.cursor + 1).min(self.input_len());
    }

    pub fn line_home(&mut self) {
        let chars: Vec<char> = self.input.chars().collect();
        let mut position = self.cursor;
        while position > 0 && chars[position - 1] != '\n' {
            position -= 1;
        }
        self.cursor = position;
    }

    pub fn line_end(&mut self) {
        let chars: Vec<char> = self.input.chars().collect();
        let mut position = self.cursor;
        while position < chars.len() && chars[position] != '\n' {
            position += 1;
        }
        self.cursor = position;
    }

    pub fn history_prev(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let index = match self.history_at {
            None => self.history.len() - 1,
            Some(0) => 0,
            Some(index) => index - 1,
        };
        self.history_at = Some(index);
        self.input = self.history[index].clone();
        self.cursor = self.input_len();
    }

    pub fn history_next(&mut self) {
        let Some(index) = self.history_at else {
            return;
        };
        if index + 1 < self.history.len() {
            self.history_at = Some(index + 1);
            self.input = self.history[index + 1].clone();
        } else {
            self.history_at = None;
            self.input.clear();
        }
        self.cursor = self.input_len();
    }

    pub fn commit_history(&mut self, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        if self.history.last().map(String::as_str) != Some(text) {
            self.history.push(text.to_string());
            if self.history.len() > 100 {
                self.history.remove(0);
            }
        }
        self.history_at = None;
    }

    pub fn take_input(&mut self) -> String {
        self.cursor = 0;
        self.history_at = None;
        std::mem::take(&mut self.input)
    }
}
