//! Models as reported by a tool, and models as exposed to clients.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelStatus {
    /// At least one request has succeeded with this model.
    Ready,
    /// Discovered from the tool, but not exercised yet.
    Listed,
    /// The tool is installed but its auth/config is missing.
    NeedsLogin,
    /// The last discovery or request failed.
    Error,
    /// The tool binary is not installed.
    Missing,
}

impl ModelStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Listed => "listed",
            Self::NeedsLogin => "needs_login",
            Self::Error => "error",
            Self::Missing => "missing",
        }
    }

    pub fn usable(self) -> bool {
        matches!(self, Self::Ready | Self::Listed)
    }
}

impl fmt::Display for ModelStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What to pass to the tool when a request is made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A single model id for a command-line driver.
    Command(String),
    /// OpenCode needs both its provider id and model id.
    Opencode { provider: String, model: String },
}

/// A model discovered from a driver before Pontoon namespaces it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpstreamModel {
    pub provider: Option<String>,
    pub model: String,
    pub display: String,
    /// `Some(true)` / `Some(false)` when the tool reports free/paid explicitly.
    pub free: Option<bool>,
}

impl UpstreamModel {
    pub fn new(
        provider: Option<String>,
        model: impl Into<String>,
        display: impl Into<String>,
    ) -> Self {
        Self {
            provider,
            model: model.into(),
            display: display.into(),
            free: None,
        }
    }

    /// The upstream id as the tool knows it, provider included when present.
    pub fn full(&self) -> String {
        match &self.provider {
            Some(provider)
                if !provider.is_empty() && !self.model.starts_with(&format!("{provider}/")) =>
            {
                format!("{provider}/{}", self.model)
            }
            _ => self.model.clone(),
        }
    }

    /// The shortest unambiguous model name: the provider prefix is dropped.
    pub fn leaf(&self) -> String {
        match &self.provider {
            Some(provider) if !provider.is_empty() => self
                .model
                .strip_prefix(&format!("{provider}/"))
                .unwrap_or(&self.model)
                .to_string(),
            _ => self.model.clone(),
        }
    }
}

/// A model with its public `pontoon/<driver>/...` identity.
#[derive(Clone, Debug)]
pub struct PublicModel {
    pub id: String,
    pub short_id: String,
    pub long_id: String,
    pub driver: String,
    pub provider: Option<String>,
    pub model: String,
    pub display: String,
    pub status: ModelStatus,
    pub target: Target,
}

impl PublicModel {
    /// `owned_by` for the OpenAI model list.
    pub fn owned_by(&self) -> String {
        self.provider.clone().unwrap_or_else(|| self.driver.clone())
    }
}

/// A resolved request target, detached from the registry cache.
#[derive(Clone, Debug)]
pub struct ResolvedModel {
    pub public_id: String,
    pub driver: String,
    pub target: Target,
    pub display: String,
    pub provider: Option<String>,
    pub status: ModelStatus,
}
