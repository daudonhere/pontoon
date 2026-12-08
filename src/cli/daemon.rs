//! Background daemon helpers: pid file, health probe, start, stop.

use std::net::{TcpStream, ToSocketAddrs};
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::paths;

fn address(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// A TCP connect is the cheapest cross-platform "is the daemon up?" check.
pub fn is_running(host: &str, port: u16) -> bool {
    let Ok(addresses) = address(host, port).to_socket_addrs() else {
        return false;
    };
    addresses
        .into_iter()
        .any(|socket| TcpStream::connect_timeout(&socket, Duration::from_millis(400)).is_ok())
}

pub fn read_pid() -> Option<u32> {
    let text = std::fs::read_to_string(paths::pid_file()).ok()?;
    text.trim().parse().ok()
}

pub fn write_pid() -> Result<()> {
    paths::write_private(&paths::pid_file(), &format!("{}\n", std::process::id()))
        .context("could not write the pid file")
}

pub fn clear_pid() {
    let _ = std::fs::remove_file(paths::pid_file());
}

/// Re-exec this binary as a detached `pontoon serve`, logging to the state dir.
pub fn spawn_background() -> Result<u32> {
    let exe = std::env::current_exe().context("could not find the pontoon binary")?;
    let log = paths::log_file();
    if let Some(parent) = log.parent() {
        paths::ensure_dir(parent).context("could not create the state directory")?;
    }
    let stdout = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log)
        .context("could not open the log file")?;
    let stderr = stdout.try_clone().context("could not open the log file")?;

    let mut command = std::process::Command::new(exe);
    command
        .arg("serve")
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr));

    #[cfg(unix)]
    unsafe {
        use std::os::unix::process::CommandExt;
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }

    let child = command
        .spawn()
        .context("could not start the pontoon daemon")?;
    Ok(child.id())
}

/// Terminate the daemon and wait for its port to close.
pub fn stop(host: &str, port: u16) -> Result<bool> {
    let running = is_running(host, port);
    let pid = read_pid();

    #[cfg(unix)]
    if let Some(pid) = pid {
        unsafe {
            libc::kill(pid as i32, libc::SIGTERM);
        }
    }
    #[cfg(windows)]
    if let Some(pid) = pid {
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .output();
    }

    if let Some(pid) = pid {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if !process_alive(pid) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if !is_running(host, port) {
            clear_pid();
            return Ok(running);
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    if !running && pid.is_none() {
        return Ok(false);
    }
    clear_pid();
    bail!("the daemon did not stop within 5s")
}

fn process_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        (unsafe { libc::kill(pid as i32, 0) }) == 0
    }
    #[cfg(windows)]
    {
        let output = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output();
        output
            .map(|output| String::from_utf8_lossy(&output.stdout).contains(&pid.to_string()))
            .unwrap_or(false)
    }
}

/// Wait until the daemon's port accepts connections.
pub fn wait_until_running(host: &str, port: u16, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if is_running(host, port) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    is_running(host, port)
}
