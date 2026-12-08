//! Turn catalog entries into concrete tool runtimes: binary, config, env.

use std::path::PathBuf;
use std::time::Duration;

use futures_util::future::join_all;
use tokio::process::Command;

use crate::catalog::{Capability, Catalog, ToolDef};
use crate::config::Config;
use crate::model::ModelStatus;
use crate::paths;

#[derive(Clone, Debug)]
pub struct ToolRuntime {
    pub def: ToolDef,
    pub bin: Option<PathBuf>,
    pub config_hits: Vec<PathBuf>,
    pub env_hits: Vec<String>,
    pub version: Option<String>,
    pub probe_error: Option<String>,
}

impl ToolRuntime {
    pub fn installed(&self) -> bool {
        self.bin.is_some()
    }

    /// Config files or environment variables suggest the tool has credentials.
    pub fn auth_hint(&self) -> bool {
        !self.config_hits.is_empty() || !self.env_hits.is_empty()
    }

    /// Status to attach to models discovered from this tool.
    pub fn model_status(&self) -> ModelStatus {
        if !self.installed() {
            return ModelStatus::Missing;
        }
        if self.def.capability == Capability::Drive && !self.auth_hint() {
            return ModelStatus::NeedsLogin;
        }
        ModelStatus::Listed
    }

    pub fn status_label(&self) -> &'static str {
        if !self.installed() {
            return "missing";
        }
        match self.def.capability {
            Capability::Drive if !self.auth_hint() => "needs_login",
            Capability::Drive => "listed",
            Capability::Manual => "manual",
            Capability::DetectOnly => "detect-only",
        }
    }
}

pub fn resolve(catalog: &Catalog, config: &Config) -> Vec<ToolRuntime> {
    catalog
        .tools()
        .iter()
        .filter(|tool| config.enabled(&tool.id))
        .map(|tool| resolve_tool(tool, config))
        .collect()
}

fn resolve_tool(tool: &ToolDef, config: &Config) -> ToolRuntime {
    let override_bin = config
        .tool(&tool.id)
        .and_then(|entry| entry.bin.as_deref())
        .and_then(find_binary);
    let bin = override_bin.or_else(|| tool.binaries.iter().find_map(|name| find_binary(name)));

    let config_hits = tool
        .config_paths
        .iter()
        .map(|path| paths::expand(path))
        .filter(|path| path.exists())
        .collect();

    let env_hits = tool
        .env_keys
        .iter()
        .filter(|key| {
            std::env::var(key)
                .map(|value| !value.trim().is_empty())
                .unwrap_or(false)
        })
        .cloned()
        .collect();

    ToolRuntime {
        def: tool.clone(),
        bin,
        config_hits,
        env_hits,
        version: None,
        probe_error: None,
    }
}

pub fn find_binary(name: &str) -> Option<PathBuf> {
    let path = PathBuf::from(name);
    if path.components().count() > 1 {
        return path.is_file().then_some(path);
    }
    which::which(name).ok()
}

/// Probe `--version` for every installed tool, concurrently, with a short timeout.
pub async fn probe_versions(runtimes: &mut [ToolRuntime]) {
    let bins: Vec<Option<PathBuf>> = runtimes.iter().map(|runtime| runtime.bin.clone()).collect();
    let probes = bins.into_iter().map(|bin| async move {
        let Some(bin) = bin else {
            return (None, None);
        };
        probe_one(&bin).await
    });
    for (runtime, (version, error)) in runtimes.iter_mut().zip(join_all(probes).await) {
        runtime.version = version;
        runtime.probe_error = error;
    }
}

async fn probe_one(bin: &PathBuf) -> (Option<String>, Option<String>) {
    let mut command = Command::new(bin);
    command.arg("--version").kill_on_drop(true);
    match tokio::time::timeout(Duration::from_secs(4), command.output()).await {
        Ok(Ok(output)) => {
            let mut text = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if text.is_empty() {
                text = String::from_utf8_lossy(&output.stderr).trim().to_string();
            }
            let line = text.lines().next().unwrap_or("").trim().to_string();
            if output.status.success() || !line.is_empty() {
                (Some(truncate(&line, 80)), None)
            } else {
                (
                    None,
                    Some(format!("--version exited with {}", output.status)),
                )
            }
        }
        Ok(Err(error)) => (None, Some(error.to_string())),
        Err(_) => (None, Some("--version timed out".to_string())),
    }
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect::<String>() + "…"
}
