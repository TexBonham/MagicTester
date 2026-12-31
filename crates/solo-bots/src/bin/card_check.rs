//! Plays Magic cards at prepared tables and compares two runs.

use std::fs::{read_to_string, File};
use std::io::{stdin, stdout, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use engine::database::CardDatabase;
use solo_bots::card_check::compare::{compare, records, Findings, Strangers};
use solo_bots::card_check::lanes::{serve, Patience, Run};
use solo_bots::card_check::TableKind;
use solo_bots::play::on_deep_stack;

const USAGE: &str = "\
card_check play CARD_DATA NAMES OUT.jsonl [--threads N] [--tables willing,hostile,rich]
    plays each card of the file NAMES (one name a line) and writes one line for each
card_check compare OLD.jsonl NEW.jsonl [--names]
    the cards that play differently, each with the first line that differs, and how many
    cards only one of the runs has; with --names also which
card_check findings OUT.jsonl CARD_DATA
    crashed, stuck, never cast, offered and then refused, ability never used, trigger
    never fired";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["play", card_data, names, out, options @ ..] => {
            play(Path::new(card_data), names, out, options)
        }
        ["compare", old, new] => differences(old, new, Strangers::Counted),
        ["compare", old, new, "--names"] => differences(old, new, Strangers::Named),
        ["findings", out, card_data] => {
            let cards = on_deep_stack(|| {
                CardDatabase::from_export(Path::new(card_data)).map_err(|error| error.to_string())
            })
            .map_err(|_| "the card file crashed the reader".to_string())??;
            print!("{}", Findings::of(records(open(out)?), &cards)?.print());
            Ok(())
        }
        // For `play` itself, which starts one such process for each thread.
        ["lane", card_data, tables] => serve(
            Path::new(card_data),
            &kinds(tables)?,
            stdin().lock(),
            stdout().lock(),
        ),
        _ => Err(USAGE.to_string()),
    }
}

fn differences(old: &str, new: &str, strangers: Strangers) -> Result<(), String> {
    let mut screen = stdout().lock();
    compare(
        || open(old),
        || open(new),
        strangers,
        |text| {
            // A reader that has seen enough closes the pipe.
            let _ = writeln!(screen, "{text}");
        },
    )
    .map(|_| ())
}

fn play(card_data: &Path, names: &str, out: &str, options: &[&str]) -> Result<(), String> {
    let mut threads = 2;
    let mut tables = TableKind::ALL.to_vec();
    for option in options.chunks(2) {
        match option {
            ["--threads", number] => {
                threads = number
                    .parse()
                    .map_err(|_| format!("{number} is no number of threads"))?;
            }
            ["--tables", names] => tables = kinds(names)?,
            _ => return Err(USAGE.to_string()),
        }
    }
    let names: Vec<String> = read_to_string(names)
        .map_err(|error| format!("{names}: {error}"))?
        .lines()
        .filter(|name| !name.trim().is_empty())
        .map(str::to_owned)
        .collect();
    let program: PathBuf = std::env::current_exe().map_err(|error| error.to_string())?;
    let file = File::create(out).map_err(|error| format!("{out}: {error}"))?;
    let run = Run {
        program: &program,
        card_data,
        kinds: &tables,
        threads,
        patience: Patience::default(),
    };
    run.play(&names, file)
}

fn kinds(names: &str) -> Result<Vec<TableKind>, String> {
    names.split(',').map(str::parse).collect()
}

fn open(path: &str) -> Result<BufReader<File>, String> {
    File::open(path)
        .map(BufReader::new)
        .map_err(|error| format!("{path}: {error}"))
}
