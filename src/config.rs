//! Runtime configuration: `pontoon.toml` plus environment overrides.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;

use crate::error::{BridgeError, BridgeResult};
use crate::paths;

#[derive(Clone, Debug)]
pub struct OpencodeConfig {
    pub service_file: PathBuf,
    pub url: Option<String>,
    pub password: Option<String>,
    pub deny_tools: bool,
    pub timeout: Duration,
    pub first_token_timeout: Duration,
    pub exclude_providers: Vec<String>,
    pub free_only_providers: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ToolOverride {
    pub enabled: Option<bool>,
    pub bin: Option<String>,
    pub timeout_secs: Option<u64>,
    pub workdir: Option<String>,
    pub env: HashMap<String, String>,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub models_ttl: Duration,
    pub request_timeout: Duration,
    pub first_token_timeout: Duration,
    pub workdir: PathBuf,
    pub include_paid: bool,
    pub opencode: OpencodeConfig,
    pub tools: HashMap<String, ToolOverride>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct FileConfig {
    host: Option<String>,
    port: Option<u16>,
    models_ttl_secs: Option<u64>,
    request_timeout_secs: Option<u64>,
    first_token_timeout_secs: Option<u64>,
    workdir: Option<String>,
    include_paid: Option<bool>,
    opencode: FileOpencode,
    tools: HashMap<String, ToolOverride>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct FileOpencode {
    service_file: Option<String>,
    url: Option<String>,
    password: Option<String>,
    deny_tools: Option<bool>,
    timeout_secs: Option<u64>,
    exclude_providers: Option<Vec<String>>,
    free_only_providers: Option<Vec<String>>,
}

impl Config {
    pub fn load() -> BridgeResult<Self> {
        let path = std::env::var_os("PONTOON_CONFIG")
            .map(PathBuf::from)
            .unwrap_or_else(paths::config_file);
        let file = if path.is_file() {
            let text = std::fs::read_to_string(&path).map_err(|error| {
                BridgeError::internal(format!("could not read {}: {error}", path.display()))
            })?;
            toml::from_str::<FileConfig>(&text).map_err(|error| {
                BridgeError::internal(format!("could not parse {}: {error}", path.display()))
            })?
        } else {
            FileConfig::default()
        };

        let service_file = env_string("PONTOON_OPENCODE_SERVICE_FILE")
            .or(env_string("OPENCODE_SERVICE_FILE"))
            .or(file.opencode.service_file)
            .map(|value| paths::expand(&value))
            .unwrap_or_else(|| paths::state_dir().with_file_name("opencode/service.json"));

        let first_token_timeout = Duration::from_secs(
            env_parse("PONTOON_FIRST_TOKEN_TIMEOUT_SECS")
                .or(file.first_token_timeout_secs)
                .unwrap_or(120),
        );

        Ok(Self {
            host: env_string("PONTOON_HOST")
                .or(file.host)
                .unwrap_or_else(|| "127.0.0.1".to_string()),
            port: env_parse("PONTOON_PORT").or(file.port).unwrap_or(8790),
            models_ttl: Duration::from_secs(
                env_parse("PONTOON_MODELS_TTL_SECS")
                    .or(file.models_ttl_secs)
                    .unwrap_or(60),
            ),
            request_timeout: Duration::from_secs(
                env_parse("PONTOON_REQUEST_TIMEOUT_SECS")
                    .or(file.request_timeout_secs)
                    .unwrap_or(300),
            ),
            first_token_timeout,
            workdir: env_string("PONTOON_WORKDIR")
                .or(file.workdir)
                .map(|value| paths::expand(&value))
                .unwrap_or_else(paths::workspace_dir),
            include_paid: env_bool("PONTOON_INCLUDE_PAID")
                .or(file.include_paid)
                .unwrap_or(false),
            opencode: OpencodeConfig {
                service_file,
                url: env_string("PONTOON_OPENCODE_URL")
                    .or(env_string("OPENCODE_URL"))
                    .or(file.opencode.url),
                password: env_string("PONTOON_OPENCODE_PASSWORD")
                    .or(env_string("OPENCODE_PASSWORD"))
                    .or(file.opencode.password),
                deny_tools: env_bool("PONTOON_OPENCODE_DENY_TOOLS")
                    .or(file.opencode.deny_tools)
                    .unwrap_or(true),
                timeout: Duration::from_secs(
                    env_parse("PONTOON_OPENCODE_TIMEOUT_SECS")
                        .or(file.opencode.timeout_secs)
                        .unwrap_or(300),
                ),
                first_token_timeout,
                exclude_providers: env_list("PONTOON_OPENCODE_EXCLUDE_PROVIDERS")
                    .or(file.opencode.exclude_providers)
                    .unwrap_or_else(|| vec!["ollama".to_string()]),
                free_only_providers: env_list("PONTOON_OPENCODE_FREE_ONLY_PROVIDERS")
                    .or(file.opencode.free_only_providers)
                    .unwrap_or_else(|| vec!["tokenharbor".to_string()]),
            },
            tools: file.tools,
        })
    }

    pub fn enabled(&self, tool: &str) -> bool {
        self.tools
            .get(tool)
            .and_then(|entry| entry.enabled)
            .unwrap_or(true)
    }

    pub fn tool(&self, tool: &str) -> Option<&ToolOverride> {
        self.tools.get(tool)
    }

    pub fn is_loopback(&self) -> bool {
        self.host == "127.0.0.1" || self.host == "localhost" || self.host == "::1"
    }
}

fn env_string(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

fn env_parse<T: std::str::FromStr>(key: &str) -> Option<T> {
    env_string(key).and_then(|value| value.parse().ok())
}

fn env_bool(key: &str) -> Option<bool> {
    env_string(key).map(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

fn env_list(key: &str) -> Option<Vec<String>> {
    env_string(key).map(|value| {
        value
            .split(',')
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_string)
            .collect()
    })
}
