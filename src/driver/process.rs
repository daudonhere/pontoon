//! Child-process details shared by command drivers.

use tokio::process::{Child, Command};

use crate::model::UpstreamModel;

pub(super) fn apply_free_filter(models: &mut Vec<UpstreamModel>) {
    let has_flag = models.iter().any(|model| model.free.is_some());
    if has_flag {
        models.retain(|model| model.free == Some(true));
    } else {
        models.retain(|model| crate::parse::is_explicit_free(&model.full()));
    }
}

pub(super) fn configure_process(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.as_std_mut().process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        command
            .as_std_mut()
            .creation_flags(CREATE_NEW_PROCESS_GROUP);
    }
}

pub(super) async fn kill_tree(child: &mut Child) {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
    #[cfg(windows)]
    if let Some(pid) = child.id() {
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .output();
    }
    let _ = child.kill().await;
    let _ = child.wait().await;
}

pub(super) async fn finish_stderr(task: Option<tokio::task::JoinHandle<String>>) -> String {
    match task {
        Some(task) => task.await.unwrap_or_default(),
        None => String::new(),
    }
}

pub(super) fn suffix(stderr: &str) -> String {
    let text = stderr.trim();
    if text.is_empty() {
        String::new()
    } else {
        let tail: String = text.chars().rev().take(400).collect();
        format!(": {}", tail.chars().rev().collect::<String>())
    }
}
