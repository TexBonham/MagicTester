//! solo-lab: runs the phase.rs web app on your own computer.

mod serve;

use std::io;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use clap::{Args, Parser, Subcommand};

use crate::serve::{app_router, start, Started};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    task: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Serve the app from a folder, to this computer only.
    Serve(ServeArgs),
}

#[derive(Args)]
struct ServeArgs {
    /// Folder that holds the built app.
    #[arg(long)]
    dir: PathBuf,
    #[arg(long, default_value_t = 5180)]
    port: u16,
    /// Open the app in the default browser.
    #[arg(long)]
    open: bool,
}

#[tokio::main]
async fn main() -> ExitCode {
    let Task::Serve(args) = Cli::parse().task;
    match serve(args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

async fn serve(args: ServeArgs) -> Result<(), String> {
    if !args.dir.join("index.html").is_file() {
        return Err(format!("There is no app in {}.", args.dir.display()));
    }
    // `localhost`, not 127.0.0.1: the browser keeps saved decks per address, so
    // the app must always open under the same one.
    let url = format!("http://localhost:{}/", args.port);
    let started = start(args.port, &args.dir)
        .await
        .map_err(|error| match error.kind() {
            io::ErrorKind::AddrInUse => format!(
                "Another program is using port {}. Close that program, then start this one again.",
                args.port
            ),
            _ => format!("Could not start on port {}: {error}", args.port),
        })?;
    if args.open && !matches!(started, Started::OtherBuildRunning) {
        open_in_browser(&url);
    }
    match started {
        Started::OtherBuildRunning => Err(
            "An older copy is still running. Close its window, then start this one again."
                .to_owned(),
        ),
        Started::AlreadyRunning => {
            println!("The simulator is already running at {url}");
            Ok(())
        }
        Started::Serving(listener) => {
            println!("The simulator is running at {url}");
            println!("Keep this window open while you play. Close it to stop.");
            axum::serve(listener, app_router(args.dir))
                .await
                .map_err(|error| format!("The simulator stopped: {error}"))
        }
    }
}

/// Failing to open a browser is not fatal: the address is printed either way.
fn open_in_browser(url: &str) {
    let mut command = if cfg!(target_os = "windows") {
        let mut command = Command::new("cmd");
        command.args(["/C", "start", "", url]);
        command
    } else if cfg!(target_os = "macos") {
        let mut command = Command::new("open");
        command.arg(url);
        command
    } else {
        let mut command = Command::new("xdg-open");
        command.arg(url);
        command
    };
    if let Err(error) = command.spawn() {
        eprintln!("Could not open a browser ({error}). Open the address yourself.");
    }
}
