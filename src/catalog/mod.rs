//! The tool catalog: binaries, config paths, discovery, and invocation.
//!
//! The built-in catalog is data (`tools.toml`). A user catalog at
//! `~/.config/pontoon/tools.toml` can add tools or replace entries by id.

use std::collections::HashMap;

use serde::Deserialize;

use crate::error::{BridgeError, BridgeResult};
use crate::parse::{ChatParser, ModelParser};
use crate::paths;

const BUILTIN: &str = include_str!("tools.toml");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DriverKind {
    #[default]
    Command,
    Opencode,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Capability {
    #[default]
    Manual,
    Drive,
    DetectOnly,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(tag = "strategy", rename_all = "snake_case")]
pub enum ModelSpec {
    #[default]
    None,
    /// The named driver discovers its own models.
    Driver,
    Static {
        #[serde(default)]
        list: Vec<String>,
        #[serde(default)]
        provider: Option<String>,
    },
    Command {
        args: Vec<String>,
        #[serde(default)]
        fallback_args: Vec<String>,
        parser: ModelParser,
        #[serde(default)]
        provider: Option<String>,
        #[serde(default)]
        free_only: bool,
    },
}

#[derive(Clone, Debug, Deserialize)]
pub struct ChatSpec {
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub parser: ChatParser,
    #[serde(default)]
    pub stdin: bool,
    #[serde(default)]
    pub max_prompt_chars: Option<usize>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ToolDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub driver: DriverKind,
    #[serde(default)]
    pub binaries: Vec<String>,
    #[serde(default)]
    pub config_paths: Vec<String>,
    #[serde(default)]
    pub env_keys: Vec<String>,
    #[serde(default)]
    pub capability: Capability,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub models: ModelSpec,
    #[serde(default)]
    pub chat: Option<ChatSpec>,
}

#[derive(Deserialize)]
struct CatalogFile {
    #[serde(default)]
    tool: Vec<ToolDef>,
}

pub struct Catalog {
    tools: Vec<ToolDef>,
    index: HashMap<String, usize>,
}

impl Catalog {
    pub fn load() -> BridgeResult<Self> {
        let mut tools = parse(BUILTIN, "built-in catalog")?.tool;
        let user_path = paths::catalog_file();
        if user_path.is_file() {
            let text = std::fs::read_to_string(&user_path).map_err(|error| {
                BridgeError::internal(format!("could not read {}: {error}", user_path.display()))
            })?;
            let user = parse(&text, &user_path.display().to_string())?;
            merge(&mut tools, user.tool);
        }
        let mut index = HashMap::new();
        for (position, tool) in tools.iter().enumerate() {
            if tool.id.trim().is_empty() || tool.name.trim().is_empty() {
                return Err(BridgeError::internal(
                    "catalog entry is missing an id or name",
                ));
            }
            if index.insert(tool.id.clone(), position).is_some() {
                return Err(BridgeError::internal(format!(
                    "duplicate tool id \"{}\" in catalog",
                    tool.id
                )));
            }
        }
        Ok(Self { tools, index })
    }

    pub fn tools(&self) -> &[ToolDef] {
        &self.tools
    }

    pub fn get(&self, id: &str) -> Option<&ToolDef> {
        self.index.get(id).map(|position| &self.tools[*position])
    }
}

fn parse(text: &str, origin: &str) -> BridgeResult<CatalogFile> {
    toml::from_str(text)
        .map_err(|error| BridgeError::internal(format!("could not parse {origin}: {error}")))
}

fn merge(tools: &mut Vec<ToolDef>, incoming: Vec<ToolDef>) {
    for tool in incoming {
        match tools.iter().position(|existing| existing.id == tool.id) {
            Some(position) => tools[position] = tool,
            None => tools.push(tool),
        }
    }
}

impl ToolDef {
    pub fn timeout_secs(&self) -> u64 {
        self.timeout_secs.unwrap_or(300)
    }

    pub fn has_chat(&self) -> bool {
        self.capability == Capability::Drive && self.chat.is_some()
    }
}
