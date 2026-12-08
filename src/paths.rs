//! Cross-platform locations for config, state, cache, and data.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

fn base(which: fn() -> Option<PathBuf>, fallback: &str) -> PathBuf {
    which()
        .unwrap_or_else(|| PathBuf::from(fallback))
        .join("pontoon")
}

pub fn config_dir() -> PathBuf {
    base(dirs::config_dir, ".config")
}

pub fn data_dir() -> PathBuf {
    base(dirs::data_dir, ".local/share")
}

pub fn cache_dir() -> PathBuf {
    base(dirs::cache_dir, ".cache")
}

/// Mutable runtime state: API key, pid file, logs.
pub fn state_dir() -> PathBuf {
    if let Some(value) = std::env::var_os("XDG_STATE_HOME") {
        return PathBuf::from(value).join("pontoon");
    }
    #[cfg(target_os = "linux")]
    {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        home.join(".local/state/pontoon")
    }
    #[cfg(not(target_os = "linux"))]
    {
        data_dir().join("state")
    }
}

pub fn key_file() -> PathBuf {
    state_dir().join("api_key")
}

pub fn pid_file() -> PathBuf {
    state_dir().join("pontoon.pid")
}

pub fn log_file() -> PathBuf {
    state_dir().join("pontoon.log")
}

pub fn config_file() -> PathBuf {
    config_dir().join("pontoon.toml")
}

pub fn catalog_file() -> PathBuf {
    config_dir().join("tools.toml")
}

pub fn workspace_dir() -> PathBuf {
    data_dir().join("workspace")
}

/// Expand `~`, `$VAR`, and `${VAR}` in a catalog/config path.
pub fn expand(input: &str) -> PathBuf {
    let mut text = input.to_string();
    if let Some(rest) = text.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            text = home.join(rest).to_string_lossy().into_owned();
        }
    } else if text == "~" {
        if let Some(home) = dirs::home_dir() {
            text = home.to_string_lossy().into_owned();
        }
    }

    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '$' {
            out.push(ch);
            continue;
        }
        let (braced, name) = match chars.peek() {
            Some('{') => {
                chars.next();
                let mut name = String::new();
                for next in chars.by_ref() {
                    if next == '}' {
                        break;
                    }
                    name.push(next);
                }
                (true, name)
            }
            _ => {
                let mut name = String::new();
                while let Some(&next) = chars.peek() {
                    if next.is_ascii_alphanumeric() || next == '_' {
                        name.push(next);
                        chars.next();
                    } else {
                        break;
                    }
                }
                (false, name)
            }
        };
        if name.is_empty() {
            out.push('$');
            if braced {
                out.push('{');
            }
            continue;
        }
        match std::env::var(&name) {
            Ok(value) => out.push_str(&value),
            Err(_) => {
                out.push('$');
                if braced {
                    out.push('{');
                }
                out.push_str(&name);
                if braced {
                    out.push('}');
                }
            }
        }
    }
    PathBuf::from(out)
}

pub fn ensure_dir(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

/// Write a file that only the current user can read.
pub fn write_private(path: &Path, contents: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        ensure_dir(parent)?;
    }
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        file.write_all(contents.as_bytes())?;
    }
    #[cfg(not(unix))]
    {
        fs::write(path, contents)?;
    }
    Ok(())
}
