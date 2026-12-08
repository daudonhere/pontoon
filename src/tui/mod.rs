//! Terminal UI: the default chat interface and the read-only monitor.

pub mod chat;
mod monitor;

pub use monitor::run as run_monitor;
