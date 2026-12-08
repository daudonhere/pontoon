//! State for the interactive chat TUI.

use std::time::Instant;

use tokio::sync::mpsc;

use crate::client::{ChatEvent, Client, MetricsView, ModelSummary, UsageSummary};
use crate::prompt::ChatMessage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
    System,
    Error,
}

#[derive(Clone, Debug)]
pub struct Message {
    pub role: Role,
    pub text: String,
}

pub struct Picker {
    pub query: String,
    pub selected: usize,
}

pub enum AppEvent {
    Models(Result<Vec<ModelSummary>, String>),
    Metrics(Result<MetricsView, String>),
    Notice(String),
    Error(String),
    Status(String),
    Key(String),
    Daemon(bool),
}

pub struct State {
    pub host: String,
    pub port: u16,
    pub endpoint: String,
    pub key: String,
    pub client: Client,
    pub daemon_running: bool,
    pub model: String,
    pub models: Vec<ModelSummary>,
    pub loading_models: bool,
    pub metrics: MetricsView,
    pub messages: Vec<Message>,
    pub input: String,
    pub cursor: usize,
    pub history: Vec<String>,
    pub(super) history_at: Option<usize>,
    pub picker: Option<Picker>,
    pub copy_menu: Option<usize>,
    pub streaming: bool,
    pub stream_started: Option<Instant>,
    pub chat_rx: Option<mpsc::UnboundedReceiver<ChatEvent>>,
    pub events_tx: mpsc::UnboundedSender<AppEvent>,
    pub events_rx: mpsc::UnboundedReceiver<AppEvent>,
    pub notice: Option<String>,
    pub tick: u64,
    pub scroll_back: usize,
    pub quit: bool,
    pub usage: Option<UsageSummary>,
}

impl State {
    pub fn new(
        host: String,
        port: u16,
        key: String,
        client: Client,
        daemon_running: bool,
        events_tx: mpsc::UnboundedSender<AppEvent>,
        events_rx: mpsc::UnboundedReceiver<AppEvent>,
    ) -> Self {
        let endpoint = client.endpoint();
        let mut state = Self {
            host,
            port,
            endpoint: endpoint.clone(),
            key,
            client,
            daemon_running,
            model: String::new(),
            models: Vec::new(),
            loading_models: true,
            metrics: MetricsView::default(),
            messages: Vec::new(),
            input: String::new(),
            cursor: 0,
            history: Vec::new(),
            history_at: None,
            picker: None,
            copy_menu: None,
            streaming: false,
            stream_started: None,
            chat_rx: None,
            events_tx,
            events_rx,
            notice: None,
            tick: 0,
            scroll_back: 0,
            quit: false,
            usage: None,
        };
        state.system(format!(
            "connected to {endpoint}\nType a message and press Enter. /help for commands."
        ));
        state.notice = Some("loading models…".to_string());
        state
    }

    pub fn push(&mut self, role: Role, text: impl Into<String>) {
        self.messages.push(Message {
            role,
            text: text.into(),
        });
        self.scroll_back = 0;
    }

    pub fn system(&mut self, text: impl Into<String>) {
        self.push(Role::System, text);
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.push(Role::Error, text);
    }

    pub fn notice(&mut self, text: impl Into<String>) {
        self.notice = Some(text.into());
    }

    pub fn send_chat(&mut self, text: String) {
        if text.trim().is_empty() {
            return;
        }
        if self.model.is_empty() {
            self.error("No model selected yet. Run /model to pick one.");
            return;
        }
        if self.streaming {
            self.notice("still streaming; wait for the current reply");
            return;
        }
        self.push(Role::User, text);
        let history = self.request_messages();
        self.push(Role::Assistant, "");
        self.streaming = true;
        self.stream_started = Some(Instant::now());
        self.usage = None;
        self.scroll_back = 0;

        let client = self.client.clone();
        let model = self.model.clone();
        let (sender, receiver) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            client.chat_stream(&model, &history, sender).await;
        });
        self.chat_rx = Some(receiver);
    }

    fn request_messages(&self) -> Vec<ChatMessage> {
        let usable: Vec<&Message> = self
            .messages
            .iter()
            .filter(|message| matches!(message.role, Role::User | Role::Assistant))
            .filter(|message| !message.text.trim().is_empty())
            .collect();
        let start = usable.len().saturating_sub(24);
        usable[start..]
            .iter()
            .map(|message| ChatMessage {
                role: match message.role {
                    Role::User => "user".to_string(),
                    _ => "assistant".to_string(),
                },
                content: serde_json::Value::String(message.text.clone()),
                name: None,
            })
            .collect()
    }

    pub fn append_delta(&mut self, text: &str) {
        if let Some(last) = self.messages.last_mut()
            && last.role == Role::Assistant
        {
            last.text.push_str(text);
        } else {
            self.push(Role::Assistant, text);
        }
        self.scroll_back = 0;
    }

    pub fn finish_stream(&mut self, usage: Option<UsageSummary>) {
        self.streaming = false;
        self.stream_started = None;
        self.chat_rx = None;
        self.usage = usage;
        if let Some(last) = self.messages.last()
            && last.role == Role::Assistant
            && last.text.trim().is_empty()
        {
            self.error("the model returned an empty response");
        }
    }

    pub fn set_model(&mut self, id: String) {
        let name = self
            .models
            .iter()
            .find(|model| model.id == id)
            .map(|model| model.name.clone())
            .unwrap_or_default();
        self.model = id.clone();
        self.picker = None;
        if name.is_empty() {
            self.system(format!("model → {id}"));
        } else {
            self.system(format!("model → {id}  ({name})"));
        }
    }

    pub fn filtered_models(&self) -> Vec<&ModelSummary> {
        let Some(picker) = &self.picker else {
            return self.models.iter().collect();
        };
        let query = picker.query.to_lowercase();
        self.models
            .iter()
            .filter(|model| {
                query.is_empty()
                    || model.id.to_lowercase().contains(&query)
                    || model.name.to_lowercase().contains(&query)
            })
            .collect()
    }

    pub fn picker_move(&mut self, delta: isize) {
        let count = self.filtered_models().len();
        if count == 0 {
            return;
        }
        if let Some(picker) = &mut self.picker {
            let next = picker.selected as isize + delta;
            picker.selected = next.clamp(0, count as isize - 1) as usize;
        }
    }

    pub fn picker_push(&mut self, ch: char) {
        if let Some(picker) = &mut self.picker {
            picker.query.push(ch);
            picker.selected = 0;
        }
    }

    pub fn picker_pop(&mut self) {
        if let Some(picker) = &mut self.picker {
            picker.query.pop();
            picker.selected = 0;
        }
    }

    pub fn picker_choose(&mut self) {
        let selected = self
            .picker
            .as_ref()
            .map(|picker| picker.selected)
            .unwrap_or(0);
        let id = self
            .filtered_models()
            .get(selected)
            .map(|model| model.id.clone());
        if let Some(id) = id {
            self.set_model(id);
        } else {
            self.picker = None;
        }
    }
}
