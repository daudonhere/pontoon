//! Command-line interface.

mod commands;
pub(crate) mod daemon;
mod inspect;

use clap::{Parser, Subcommand};
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(
    name = "pontoon",
    version,
    about = "Bridge your AI model from the CLI tools installed on this machine"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Open the interactive chat UI (default when no command is given).
    Chat,
    /// Start the daemon in the background.
    Start,
    /// Run the server in the foreground.
    Serve,
    /// Stop the background daemon.
    Stop,
    /// Restart the background daemon.
    Restart,
    /// Show the local endpoint and API key.
    Status {
        /// Print the full API key instead of a masked one.
        #[arg(long)]
        show_key: bool,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// List every model exposed by the installed tools.
    List {
        /// Include models from tools that are not installed or not logged in.
        #[arg(long)]
        all: bool,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Detect installed CLIs and their versions.
    Detect {
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Check the local setup and print problems.
    Doctor {
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Rotate the API key.
    Refresh {
        /// Print the new key in full.
        #[arg(long)]
        show: bool,
    },
    /// Print the daemon log.
    Logs {
        /// How many lines to show.
        #[arg(long, default_value_t = 50)]
        lines: usize,
        /// Keep printing new lines as they appear.
        #[arg(short, long)]
        follow: bool,
    },
    /// Monitor the daemon in a terminal UI.
    Top,
}

pub async fn run() -> anyhow::Result<()> {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn")),
        )
        .with_writer(std::io::stderr)
        .init();

    match cli.command {
        None | Some(Command::Chat) => crate::tui::chat::run().await,
        Some(Command::Start) => commands::start().await,
        Some(Command::Serve) => commands::serve().await,
        Some(Command::Stop) => commands::stop().await,
        Some(Command::Restart) => commands::restart().await,
        Some(Command::Status { show_key, json }) => commands::status(show_key, json).await,
        Some(Command::List { all, json }) => inspect::list(all, json).await,
        Some(Command::Detect { json }) => inspect::detect(json).await,
        Some(Command::Doctor { json }) => inspect::doctor(json).await,
        Some(Command::Refresh { show }) => commands::refresh(show).await,
        Some(Command::Logs { lines, follow }) => commands::logs(lines, follow).await,
        Some(Command::Top) => commands::top().await,
    }
}
