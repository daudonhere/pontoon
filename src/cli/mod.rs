//! Command-line interface.

mod commands;
mod daemon;
mod inspect;
mod local;

use clap::{Parser, Subcommand};
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(
    name = "pontoon",
    version,
    about = "Bridge your AI model from the CLI tools installed on this machine",
    arg_required_else_help = true
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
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
        Command::Start => commands::start().await,
        Command::Serve => commands::serve().await,
        Command::Stop => commands::stop().await,
        Command::Restart => commands::restart().await,
        Command::Status { show_key, json } => commands::status(show_key, json).await,
        Command::List { all, json } => inspect::list(all, json).await,
        Command::Detect { json } => inspect::detect(json).await,
        Command::Doctor { json } => inspect::doctor(json).await,
        Command::Refresh { show } => commands::refresh(show).await,
        Command::Logs { lines, follow } => commands::logs(lines, follow).await,
        Command::Top => commands::top().await,
    }
}
