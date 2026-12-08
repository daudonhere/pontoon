//! Streaming response parsing shared by every command-line driver.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use tokio::sync::mpsc;

use crate::error::BridgeResult;
use crate::model::{Target, UpstreamModel};

pub mod command;
mod command_models;
pub mod opencode;
mod opencode_body;
pub(crate) mod process;

pub use command::CommandDriver;
pub use opencode::OpencodeDriver;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinishReason {
    Stop,
    Length,
    ContentFilter,
}

impl FinishReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stop => "stop",
            Self::Length => "length",
            Self::ContentFilter => "content_filter",
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Usage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
}

impl Usage {
    pub fn new(prompt: u64, completion: u64) -> Self {
        Self {
            prompt_tokens: prompt,
            completion_tokens: completion,
            total_tokens: prompt + completion,
        }
    }
}

pub struct ChatRequest {
    pub target: Target,
    pub prompt: String,
    pub delta: Option<mpsc::UnboundedSender<String>>,
    pub cancel: Arc<AtomicBool>,
}

impl ChatRequest {
    pub fn emit(&self, text: &str) {
        if text.is_empty() {
            return;
        }
        if let Some(sender) = &self.delta
            && sender.send(text.to_string()).is_err()
        {
            self.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

#[derive(Debug)]
pub struct ChatResult {
    pub text: String,
    pub finish_reason: FinishReason,
    pub usage: Option<Usage>,
}

#[async_trait]
pub trait Driver: Send + Sync {
    fn id(&self) -> &str;
    fn name(&self) -> &str;
    /// How a discovered model is addressed when a request is made.
    fn target(&self, model: &UpstreamModel) -> Target;
    async fn list_models(&self) -> BridgeResult<Vec<UpstreamModel>>;
    async fn chat(&self, request: ChatRequest) -> BridgeResult<ChatResult>;
}
