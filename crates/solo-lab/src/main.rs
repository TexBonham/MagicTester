//! solo-lab: runs the phase.rs web app on your own computer.

mod bots;
mod serve;

use std::env;
use std::ffi::OsString;
use std::io;
use std::num::NonZeroUsize;
use std::panic;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::sync::Arc;
use std::thread;

use clap::{Args, Parser, Subcommand};

use crate::bots::api::with_bots;
use crate::bots::Bots;
use crate::serve::{app_router, start, Started};

/// Bot games on many threads take a tenth less time with it.
#[global_allocator]
static MEMORY: mimalloc::MiMalloc = mimalloc::MiMalloc;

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

#[tokio::main]
async fn main() -> ExitCode {
    let Task::Serve(args) = Cli::parse().task;
    // What went wrong in a game is kept with its result. Here it would name the
    // cards of a deck, and this window belongs to the player.
    panic::set_hook(Box::new(|_| {}));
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
            let folder = args
                .data
                .unwrap_or_else(|| bot_runs_folder(|name| env::var_os(name)));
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
fn bot_runs_folder(variable: impl Fn(&str) -> Option<OsString>) -> PathBuf {
    let folder = |name| {
        let value = variable(name).filter(|value| !value.is_empty())?;
        Some(PathBuf::from(value))
    };
    let data = if cfg!(target_os = "windows") {
        folder("LOCALAPPDATA")
    } else {
        folder("XDG_DATA_HOME").or_else(|| folder("HOME").map(|home| home.join(".local/share")))
    };
    // Without any of them, in the folder that the program is started in, which
    // start.bat makes its own.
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn a_variable_without_a_value_is_no_folder() {
        let runs = Path::new("MTG Solo Simulator").join("bot-runs");
        let of = |variables: &[(&str, &str)]| {
            bot_runs_folder(|name| {
                let (_, value) = variables.iter().find(|(known, _)| *known == name)?;
                Some(OsString::from(value))
            })
        };
        if cfg!(target_os = "windows") {
            assert_eq!(
                of(&[("LOCALAPPDATA", "data")]),
                Path::new("data").join(&runs)
            );
        } else {
            let home = Path::new("home/.local/share").join(&runs);
            let both = [("XDG_DATA_HOME", "data"), ("HOME", "home")];
            assert_eq!(of(&both), Path::new("data").join(&runs));
            assert_eq!(of(&both[1..]), home);
            assert_eq!(of(&[("XDG_DATA_HOME", ""), ("HOME", "home")]), home);
        }
        // Without any, it is in the folder that the program was started in.
        assert_eq!(of(&[]), runs);
    }
}
