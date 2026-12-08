//! Copy text to the system clipboard, with an OSC 52 terminal fallback.

use std::io::{self, Write};
use std::process::{Command, Stdio};

use anyhow::{Result, bail};
use base64::Engine;

const EMPTY: &[&str] = &[];
const XCLIP: &[&str] = &["-selection", "clipboard"];
const XSEL: &[&str] = &["--clipboard", "--input"];

pub fn copy(text: &str) -> Result<String> {
    if text.trim().is_empty() {
        bail!("nothing to copy");
    }

    for (program, args) in candidates() {
        if try_copy(program, args, text) {
            return Ok(program.to_string());
        }
    }

    let encoded = base64::engine::general_purpose::STANDARD.encode(text.as_bytes());
    let mut out = io::stdout();
    write!(out, "\x1b]52;c;{encoded}\x07")?;
    out.flush()?;
    Ok("terminal OSC 52".to_string())
}

fn candidates() -> Vec<(&'static str, &'static [&'static str])> {
    #[cfg(target_os = "macos")]
    {
        return vec![("pbcopy", EMPTY)];
    }
    #[cfg(target_os = "windows")]
    {
        return vec![("clip", EMPTY)];
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let mut list = Vec::new();
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            list.push(("wl-copy", EMPTY));
        }
        if std::env::var_os("DISPLAY").is_some() {
            list.push(("xclip", XCLIP));
            list.push(("xsel", XSEL));
        }
        if list.is_empty() {
            list.push(("wl-copy", EMPTY));
            list.push(("xclip", XCLIP));
            list.push(("xsel", XSEL));
        }
        list
    }
}

fn try_copy(program: &str, args: &[&str], text: &str) -> bool {
    let Ok(mut child) = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };

    if let Some(mut stdin) = child.stdin.take() {
        if stdin.write_all(text.as_bytes()).is_err() {
            let _ = child.kill();
            return false;
        }
    }
    child.wait().map(|status| status.success()).unwrap_or(false)
}
