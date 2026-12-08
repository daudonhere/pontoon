//! The single local API key.

use uuid::Uuid;

use crate::error::{BridgeError, BridgeResult};
use crate::paths;

pub fn generate() -> String {
    format!(
        "sk-pontoon-{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    )
}

/// The stored key, without creating one. Honors `PONTOON_API_KEY`.
pub fn current() -> Option<String> {
    if let Ok(value) = std::env::var("PONTOON_API_KEY")
        && !value.trim().is_empty()
    {
        return Some(value.trim().to_string());
    }
    let key = std::fs::read_to_string(paths::key_file()).ok()?;
    let key = key.trim().to_string();
    (!key.is_empty()).then_some(key)
}

pub fn load_or_create() -> BridgeResult<String> {
    if let Ok(value) = std::env::var("PONTOON_API_KEY")
        && !value.trim().is_empty()
    {
        return Ok(value.trim().to_string());
    }
    let path = paths::key_file();
    if let Ok(key) = std::fs::read_to_string(&path) {
        let key = key.trim().to_string();
        if !key.is_empty() {
            return Ok(key);
        }
    }
    let key = generate();
    save(&key)?;
    Ok(key)
}

pub fn save(key: &str) -> BridgeResult<()> {
    paths::write_private(&paths::key_file(), &format!("{key}\n")).map_err(|error| {
        BridgeError::internal(format!(
            "could not write {}: {error}",
            paths::key_file().display()
        ))
    })
}

/// Replace the stored key and return the new one.
pub fn rotate(current: &str) -> BridgeResult<String> {
    let mut next = generate();
    while next == current {
        next = generate();
    }
    save(&next)?;
    Ok(next)
}

pub fn mask(key: &str) -> String {
    let visible = 12.min(key.len());
    if key.len() <= visible + 4 {
        return "*".repeat(key.len());
    }
    format!("{}…{}", &key[..visible], &key[key.len() - 4..])
}

/// Constant-time comparison for the bearer token.
pub fn matches(expected: &str, provided: &str) -> bool {
    let left = expected.as_bytes();
    let right = provided.as_bytes();
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}
