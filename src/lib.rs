//! Pontoon — one OpenAI-compatible endpoint in front of the AI coding CLIs
//! installed on this machine.

pub mod app;
pub mod catalog;
pub mod cli;
pub mod client;
pub mod clipboard;
pub mod config;
pub mod core;
pub mod detect;
pub mod driver;
pub mod error;
pub mod key;
pub mod model;
pub mod parse;
pub mod paths;
pub mod prompt;
pub mod registry;
pub mod server;
pub mod tui;

pub const USER_AGENT: &str = concat!("pontoon/", env!("CARGO_PKG_VERSION"));
