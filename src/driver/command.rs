//! Generic subprocess driver. Everything tool-specific comes from the catalog.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use super::process::{apply_free_filter, configure_process, finish_stderr, kill_tree, suffix};
use super::{ChatRequest, ChatResult, Driver};
use crate::catalog::{Capability, ChatSpec, ModelSpec, ToolDef};
use crate::config::Config;
use crate::detect::ToolRuntime;
use crate::error::{BridgeError, BridgeResult};
use crate::model::{Target, UpstreamModel};
use crate::parse::{ChatAccumulator, models};
use crate::paths;

pub struct CommandDriver {
    id: String,
    name: String,
    bin: PathBuf,
    tool: ToolDef,
    timeout: Duration,
    workdir: PathBuf,
    env: HashMap<String, String>,
    include_paid: bool,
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
        let env = settings.map(|entry| entry.env.clone()).unwrap_or_default();
        Some(Self {
            id: runtime.def.id.clone(),
            name: runtime.def.name.clone(),
            bin,
            tool: runtime.def.clone(),
            timeout,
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

    async fn discovery_output(&self, args: &[String]) -> BridgeResult<(bool, String, String)> {
        std::fs::create_dir_all(&self.workdir).ok();
        let mut command = Command::new(&self.bin);
        command
            .args(args)
            .current_dir(&self.workdir)
            .envs(&self.env)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        configure_process(&mut command);
        let output = tokio::time::timeout(Duration::from_secs(30), command.output())
            .await
            .map_err(|_| {
                BridgeError::timeout(
                    "model_list_timeout",
                    format!("{} did not list models within 30s", self.name),
                )
            })?
            .map_err(|error| {
                BridgeError::upstream(
                    "tool_spawn_failed",
                    format!("could not run {}: {error}", self.bin.display()),
                )
            })?;
        Ok((
            output.status.success(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ))
    }

    async fn discover_models(
        &self,
        args: &[String],
        parser: crate::parse::ModelParser,
        provider: Option<&str>,
        free_only: bool,
    ) -> BridgeResult<Vec<UpstreamModel>> {
        let (ok, stdout, stderr) = self.discovery_output(args).await?;
        if !ok {
            return Err(BridgeError::upstream(
                "model_list_failed",
                format!(
                    "{} exited with an error while listing models: {}",
                    self.name,
                    stderr.trim().chars().take(300).collect::<String>()
                ),
            ));
        }
        let mut found = models(parser, &stdout, provider.or(self.tool.provider.as_deref()))?;
        if free_only && !self.include_paid {
            apply_free_filter(&mut found);
        }
        Ok(found)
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
        let mut emit = |text: &str| request.emit(text);
        let deadline = tokio::time::sleep(self.timeout);
        tokio::pin!(deadline);

        loop {
            tokio::select! {
                _ = &mut deadline => {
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
                line = lines.next_line() => {
                    match line {
                        Ok(Some(line)) => accumulator.push_line(&line, &mut emit),
                        Ok(None) => break,
                        Err(error) => {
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
