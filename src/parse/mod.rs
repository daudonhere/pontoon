//! Named parsers. The catalog picks one by name; no tool name appears here.

mod chat;
mod extract;
mod models;

pub use chat::ChatAccumulator;
pub use models::{
    ModelParser, OpencodeFilter, is_explicit_free, parse_models, parse_opencode_models,
};

use serde::Deserialize;

use crate::error::BridgeResult;
use crate::model::UpstreamModel;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatParser {
    #[default]
    Text,
    JsonResult,
    ClaudeStream,
    GeminiStream,
    CodexJsonl,
    KiloJsonl,
    JsonlText,
}

/// Parse model discovery output with the parser selected by the catalog.
pub fn models(
    kind: ModelParser,
    stdout: &str,
    provider: Option<&str>,
) -> BridgeResult<Vec<UpstreamModel>> {
    parse_models(kind, stdout, provider)
}
