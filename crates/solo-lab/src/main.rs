//! solo-lab: runs the phase.rs web app on your own computer.

mod bots;
mod serve;

use std::env;
use std::io;
use std::num::NonZeroUsize;
use std::panic;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::sync::Arc;
use std::thread;

use clap::{Args, Parser, Subcommand};

use crate::bots::api::with_bots;
use crate::bots::{Bots, DEEP_STACK};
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
    /// Folder that keeps the runs of bot games [default: in the player's own data]
    #[arg(long)]
    data: Option<PathBuf>,
    /// How many bot games are played at once [default: one less than the computer has processors]
    #[arg(long)]
    threads: Option<NonZeroUsize>,
}

fn main() -> ExitCode {
    let Task::Serve(args) = Cli::parse().task;
    // What went wrong in a game is kept with its result. Here it could name the
    // cards of a deck, which this window never does.
    panic::set_hook(Box::new(|panic| {
        if let Some(place) = panic.location() {
            eprintln!("Something went wrong in the program, at {place}.");
        }
    }));
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_stack_size(DEEP_STACK)
        .build();
    let served = match runtime {
        Ok(runtime) => runtime.block_on(serve(args)),
        Err(error) => Err(format!("Could not start: {error}")),
    };
    match served {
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
            let folder = args.data.unwrap_or_else(bot_runs_folder);
            let threads = args
                .threads
                .map_or_else(spare_processors, NonZeroUsize::get);
            let bots = Arc::new(Bots::for_app(&args.dir, folder, threads));
            axum::serve(listener, with_bots(app_router(args.dir), bots, args.port))
                .await
                .map_err(|error| format!("The simulator stopped: {error}"))
        }
    }
}

/// Outside the folder of the program, so that a newer download finds the runs too.
fn bot_runs_folder() -> PathBuf {
    let data = if cfg!(target_os = "windows") {
        env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| env::home_dir().map(|home| home.join(".local/share")))
    };
    // Without any of them, beside the program.
    data.unwrap_or_default()
        .join("MTG Solo Simulator")
        .join("bot-runs")
}

/// One processor is left for the browser and everything else.
fn spare_processors() -> usize {
    let processors = thread::available_parallelism().map_or(1, NonZeroUsize::get);
    processors.saturating_sub(1).max(1)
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
