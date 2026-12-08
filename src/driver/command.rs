//! Generic subprocess driver. Everything tool-specific comes from the catalog.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use super::process::{ProcessGuard, configure_process, finish_stderr, kill_tree, suffix};
use super::{ChatRequest, ChatResult, Driver};
use crate::catalog::{Capability, ChatSpec, ModelSpec, ToolDef};
use crate::config::Config;
use crate::detect::ToolRuntime;
use crate::error::{BridgeError, BridgeResult};
use crate::model::{Target, UpstreamModel};
use crate::parse::ChatAccumulator;
use crate::paths;

pub struct CommandDriver {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) bin: PathBuf,
    pub(super) tool: ToolDef,
    pub(super) timeout: Duration,
    pub(super) idle_timeout: Duration,
    pub(super) workdir: PathBuf,
    pub(super) env: HashMap<String, String>,
    pub(super) include_paid: bool,
}

impl CommandDriver {
    pub fn new(runtime: &ToolRuntime, config: &Config) -> Option<Self> {
        if runtime.def.capability != Capability::Drive
            || runtime.def.driver != crate::catalog::DriverKind::Command
        {
            return None;
        }
        let bin = runtime.bin.clone()?;
        let settings = config.tool(&runtime.def.id);
        let workdir = settings
            .and_then(|entry| entry.workdir.as_deref())
            .map(paths::expand)
            .unwrap_or_else(|| config.workdir.join(&runtime.def.id));
        let timeout = Duration::from_secs(
            settings
                .and_then(|entry| entry.timeout_secs)
                .unwrap_or_else(|| runtime.def.timeout_secs()),
        );
        let idle_timeout = config.first_token_timeout;
        let env = settings.map(|entry| entry.env.clone()).unwrap_or_default();
        Some(Self {
            id: runtime.def.id.clone(),
            name: runtime.def.name.clone(),
            bin,
            tool: runtime.def.clone(),
            timeout,
            idle_timeout,
            workdir,
            env,
            include_paid: config.include_paid,
        })
    }

    fn chat_spec(&self) -> BridgeResult<&ChatSpec> {
        self.tool.chat.as_ref().ok_or_else(|| {
            BridgeError::unavailable(
                "tool_not_callable",
                format!("{} has no verified invocation yet", self.name),
            )
        })
    }
}

#[async_trait]
impl Driver for CommandDriver {
    fn id(&self) -> &str {
        &self.id
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn target(&self, model: &UpstreamModel) -> Target {
        Target::Command(model.model.clone())
    }

    async fn list_models(&self) -> BridgeResult<Vec<UpstreamModel>> {
        let mut found = match &self.tool.models {
            ModelSpec::Static { list, provider } => {
                let provider = provider.clone().or_else(|| self.tool.provider.clone());
                list.iter()
                    .map(|model| UpstreamModel::new(provider.clone(), model, model))
                    .collect()
            }
            ModelSpec::Command {
                args,
                fallback_args,
                parser,
                provider,
                free_only,
            } => {
                let primary = self
                    .discover_models(args, *parser, provider.as_deref(), *free_only)
                    .await;
                match primary {
                    Ok(models) if !models.is_empty() => models,
                    first => {
                        if fallback_args.is_empty() {
                            first?
                        } else {
                            self.discover_models(
                                fallback_args,
                                *parser,
                                provider.as_deref(),
                                *free_only,
                            )
                            .await
                            .or(first)?
                        }
                    }
                }
            }
            ModelSpec::None | ModelSpec::Driver => Vec::new(),
        };
        let provider = self.tool.provider.clone();
        for model in &mut found {
            if model.provider.is_none() {
                model.provider = provider.clone();
            }
            if model.display.is_empty() {
                model.display = model.model.clone();
            }
        }
        Ok(found)
    }

    async fn chat(&self, request: ChatRequest) -> BridgeResult<ChatResult> {
        let spec = self.chat_spec()?;
        let model = match &request.target {
            Target::Command(model) => model.clone(),
            Target::Opencode { .. } => {
                return Err(BridgeError::not_found(
                    "model_not_found",
                    format!("{} cannot run an OpenCode model", self.name),
                ));
            }
        };

        let limit = spec.max_prompt_chars.unwrap_or(100_000);
        if request.prompt.chars().count() > limit {
            return Err(BridgeError::new(
                413,
                "prompt_too_large",
                format!(
                    "prompt is too large for {} ({} chars, max {limit})",
                    self.name,
                    request.prompt.chars().count()
                ),
            ));
        }

        let mut args = Vec::with_capacity(spec.args.len() + 1);
        let mut prompt_in_args = false;
        for template in &spec.args {
            if template == "{prompt}" {
                prompt_in_args = true;
            }
            args.push(
                template
                    .replace("{prompt}", &request.prompt)
                    .replace("{model}", &model),
            );
        }
        let stdin_prompt = spec.stdin || !prompt_in_args;
        if !prompt_in_args && !spec.stdin {
            args.push(request.prompt.clone());
        }

        std::fs::create_dir_all(&self.workdir).ok();
        let mut command = Command::new(&self.bin);
        command
            .args(&args)
            .current_dir(&self.workdir)
            .envs(&self.env)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        command.stdin(if stdin_prompt {
            Stdio::piped()
        } else {
            Stdio::null()
        });
        configure_process(&mut command);

        let mut child = command.spawn().map_err(|error| {
            BridgeError::upstream(
                "tool_spawn_failed",
                format!("could not run {}: {error}", self.bin.display()),
            )
        })?;
        let mut guard = ProcessGuard::new(&child);
        let cancel = request.cancel.clone();

        if stdin_prompt && let Some(mut stdin) = child.stdin.take() {
            let prompt = request.prompt.clone();
            tokio::spawn(async move {
                let _ = stdin.write_all(prompt.as_bytes()).await;
                let _ = stdin.shutdown().await;
            });
        }

        let stdout = child.stdout.take().ok_or_else(|| {
            BridgeError::internal(format!("{} did not provide stdout", self.name))
        })?;
        let stderr = child.stderr.take();
        let stderr_task = stderr.map(|stderr| {
            tokio::spawn(async move {
                let mut buffer = String::new();
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    if buffer.len() < 8_000 {
                        buffer.push_str(&line);
                        buffer.push('\n');
                    }
                }
                buffer
            })
        });

        let mut accumulator = ChatAccumulator::new(spec.parser);
        let mut lines = BufReader::new(stdout).lines();
        let got_text = Arc::new(AtomicBool::new(false));
        let got_text_emit = got_text.clone();
        let mut emit = move |text: &str| {
            if !text.is_empty() {
                got_text_emit.store(true, Ordering::Relaxed);
            }
            request.emit(text);
        };
        let deadline = tokio::time::sleep(self.timeout);
        tokio::pin!(deadline);
        let idle = tokio::time::sleep(self.idle_timeout);
        tokio::pin!(idle);

        loop {
            tokio::select! {
                _ = wait_cancelled(cancel.clone()) => {
                    guard.disarm();
                    kill_tree(&mut child).await;
                    return Err(BridgeError::new(
                        499,
                        "client_closed",
                        format!("{} request cancelled by the client", self.name),
                    ));
                }
                _ = &mut deadline => {
                    guard.disarm();
                    kill_tree(&mut child).await;
                    let stderr = finish_stderr(stderr_task).await;
                    return Err(BridgeError::timeout(
                        "request_timeout",
                        format!(
                            "{} timed out after {}s{}",
                            self.name,
                            self.timeout.as_secs(),
                            suffix(&stderr)
                        ),
                    ));
                }
                _ = &mut idle => {
                    guard.disarm();
                    kill_tree(&mut child).await;
                    return Err(BridgeError::timeout(
                        "model_stalled",
                        format!(
                            "{} produced no output for {}s; the model may be unavailable",
                            self.name,
                            self.idle_timeout.as_secs()
                        ),
                    ));
                }
                line = lines.next_line() => {
                    match line {
                        Ok(Some(line)) => {
                            accumulator.push_line(&line, &mut emit);
                            if got_text.load(Ordering::Relaxed) {
                                idle.as_mut()
                                    .reset(tokio::time::Instant::now() + self.idle_timeout);
                            }
                        }
                        Ok(None) => break,
                        Err(error) => {
                            guard.disarm();
                            kill_tree(&mut child).await;
                            return Err(BridgeError::upstream(
                                "tool_output_error",
                                format!("could not read {} output: {error}", self.name),
                            ));
                        }
                    }
                }
            }
        }

        let status = child.wait().await.map_err(|error| {
            BridgeError::upstream(
                "tool_wait_failed",
                format!("could not wait for {}: {error}", self.name),
            )
        })?;
        guard.disarm();
        let stderr = finish_stderr(stderr_task).await;
        if !status.success() {
            return Err(BridgeError::upstream(
                "tool_failed",
                format!("{} exited with {}{}", self.name, status, suffix(&stderr)),
            ));
        }
        accumulator.finish(&mut emit)
    }
}

async fn wait_cancelled(flag: Arc<AtomicBool>) {
    loop {
        if flag.load(Ordering::Relaxed) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}
