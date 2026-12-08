//! Child-process details shared by command drivers.

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

use tokio::process::{Child, Command};

use crate::model::UpstreamModel;

fn active() -> &'static Mutex<HashSet<u32>> {
    static ACTIVE: OnceLock<Mutex<HashSet<u32>>> = OnceLock::new();
    ACTIVE.get_or_init(|| Mutex::new(HashSet::new()))
}

fn register(pid: u32) {
    if let Ok(mut active) = active().lock() {
        active.insert(pid);
    }
}

fn unregister(pid: u32) -> bool {
    if let Ok(mut active) = active().lock() {
        return active.remove(&pid);
    }
    false
}

/// Kill every child process group still owned by a driver.
pub(crate) fn kill_all_active() {
    let pids: Vec<u32> = active()
        .lock()
        .map(|mut active| active.drain().collect())
        .unwrap_or_default();
    for pid in pids {
        kill_group(pid);
    }
}

/// Kills the child's process group when the request future is dropped.
///
/// `kill_on_drop` only signals the direct child; coding CLIs often wrap their
/// real binary in node or a shell shim, so the group is what has to go.
pub(super) struct ProcessGuard {
    pid: Option<u32>,
}

impl ProcessGuard {
    pub(super) fn new(child: &Child) -> Self {
        let pid = child.id();
        if let Some(pid) = pid {
            register(pid);
        }
        Self { pid }
    }

    pub(super) fn disarm(&mut self) {
        if let Some(pid) = self.pid.take() {
            unregister(pid);
        }
    }
}

impl Drop for ProcessGuard {
    fn drop(&mut self) {
        if let Some(pid) = self.pid.take()
            && unregister(pid)
        {
            kill_group(pid);
        }
    }
}

pub(super) fn kill_group(pid: u32) {
    #[cfg(unix)]
    unsafe {
        libc::kill(-(pid as i32), libc::SIGKILL);
    }
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .output();
    }
}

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
    if let Some(pid) = child.id() {
        kill_group(pid);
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
