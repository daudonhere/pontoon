//! Model discovery for the generic command driver.

use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use super::CommandDriver;
use super::process::{apply_free_filter, configure_process};
use crate::error::{BridgeError, BridgeResult};
use crate::model::UpstreamModel;
use crate::parse::models;

impl CommandDriver {
    pub(super) async fn discovery_output(
        &self,
        args: &[String],
    ) -> BridgeResult<(bool, String, String)> {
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

    pub(super) async fn discover_models(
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
