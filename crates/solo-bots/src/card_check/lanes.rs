//! Plays a list of cards in several processes at once.
//!
//! Each lane is a child process of the same program. A card that takes its process down
//! with it (no memory, no stack), or that never comes back from the engine, costs that
//! process and nothing else: the lane starts another one, notes the card and goes on.

use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use super::{remember_panics, CardRecord, Checker, Played, TableKind};

/// No answer after this means that the engine is in an endless loop. Everything else
/// that goes in circles ends by its number of steps.
const HANGS: Duration = Duration::from_secs(300);

/// Worth a word to the person who waits.
const SLOW: Duration = Duration::from_secs(10);

/// What a child writes once it has read the cards.
const READY: &str = "ready";

/// Plays every card of `names` and writes one line each, in their order.
pub fn play(
    program: &Path,
    card_data: &Path,
    names: &[String],
    kinds: &[TableKind],
    threads: usize,
    out: impl Write,
) -> Result<(), String> {
    // One at first: a card file that can't be used is found out only once.
    let first = Lane::start(program, card_data, kinds)?;
    let next = AtomicUsize::new(0);
    let (sender, results) = channel();
    let mut out = BufWriter::new(out);
    thread::scope(|scope| {
        let mut first = Some(first);
        for _ in 0..threads.clamp(1, names.len().max(1)) {
            let mut lane = first.take();
            let (sender, next) = (sender.clone(), &next);
            scope.spawn(move || loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                let Some(card) = names.get(index) else { break };
                let begun = Instant::now();
                let record = play_card(&mut lane, program, card_data, kinds, card);
                if begun.elapsed() > SLOW {
                    eprintln!("slow: {:.0} s for {card}", begun.elapsed().as_secs_f32());
                }
                let is_wanted = sender.send((index, record)).is_ok();
                if !is_wanted {
                    break;
                }
            });
        }
        drop(sender);
        in_order(results, |record| {
            let line = serde_json::to_string(&record).map_err(|error| error.to_string())?;
            writeln!(out, "{line}").map_err(|error| error.to_string())
        })
    })?;
    out.flush().map_err(|error| error.to_string())
}

/// Hands the results on by their number, whatever order they come in.
fn in_order(
    results: Receiver<(usize, Result<CardRecord, String>)>,
    mut write: impl FnMut(CardRecord) -> Result<(), String>,
) -> Result<(), String> {
    let mut early = std::collections::BTreeMap::new();
    let mut due = 0;
    for (index, record) in results {
        early.insert(index, record?);
        while let Some(record) = early.remove(&due) {
            write(record)?;
            due += 1;
        }
    }
    Ok(())
}

/// All tables at once. If that takes the process down, one after another, to know which.
fn play_card(
    lane: &mut Option<Lane>,
    program: &Path,
    card_data: &Path,
    kinds: &[TableKind],
    card: &str,
) -> Result<CardRecord, String> {
    let mut ask = |some: &[TableKind]| -> Result<Result<CardRecord, String>, String> {
        let running = match lane {
            Some(running) => running,
            None => lane.insert(Lane::start(program, card_data, kinds)?),
        };
        let answer = running.ask(card, some);
        if answer.is_err() {
            *lane = None;
        }
        Ok(answer)
    };
    if let Ok(record) = ask(kinds)? {
        return Ok(record);
    }
    let mut record = CardRecord {
        card: card.to_string(),
        tables: Default::default(),
    };
    for &kind in kinds {
        match ask(&[kind])? {
            Ok(one) => record.tables.extend(one.tables),
            Err(crashed) => {
                record.tables.insert(kind, Played::Crashed { crashed });
            }
        }
    }
    Ok(record)
}

struct Lane {
    child: Child,
    questions: ChildStdin,
    answers: Receiver<String>,
}

impl Lane {
    fn start(program: &Path, card_data: &Path, kinds: &[TableKind]) -> Result<Self, String> {
        let names: Vec<&str> = kinds.iter().map(|kind| kind.name()).collect();
        let mut child = Command::new(program)
            .arg("lane")
            .arg(card_data)
            .arg(names.join(","))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|error| format!("{}: {error}", program.display()))?;
        let questions = child.stdin.take().ok_or("a lane without an input")?;
        let output = child.stdout.take().ok_or("a lane without an output")?;
        let (sender, answers) = channel();
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        let lane = Self {
            child,
            questions,
            answers,
        };
        match lane.answers.recv_timeout(HANGS) {
            Ok(line) if line == READY => Ok(lane),
            Ok(problem) => Err(problem),
            Err(_) => Err("a process for the games didn't start".to_string()),
        }
    }

    /// `Err` says how the process ended. It's of no more use then.
    fn ask(&mut self, card: &str, kinds: &[TableKind]) -> Result<CardRecord, String> {
        let names: Vec<&str> = kinds.iter().map(|kind| kind.name()).collect();
        let is_asked = writeln!(self.questions, "{}\t{card}", names.join(","))
            .and_then(|()| self.questions.flush());
        let answer = match is_asked {
            Ok(()) => self.answers.recv_timeout(HANGS),
            Err(_) => Err(RecvTimeoutError::Disconnected),
        };
        match answer {
            Ok(line) => serde_json::from_str(&line).map_err(|error| error.to_string()),
            Err(RecvTimeoutError::Timeout) => Err(format!(
                "no answer from the engine for {} s",
                HANGS.as_secs()
            )),
            Err(RecvTimeoutError::Disconnected) => Err(match self.child.wait() {
                Ok(status) => format!("the process died: {status}"),
                Err(error) => format!("the process died: {error}"),
            }),
        }
    }
}

impl Drop for Lane {
    fn drop(&mut self) {
        // It may be in the middle of a game that never ends.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The child's side: answers each line of the input with a line of the output.
pub fn serve(
    card_data: &Path,
    kinds: &[TableKind],
    questions: impl BufRead,
    mut answers: impl Write,
) -> Result<(), String> {
    let mut say = |line: &str| {
        writeln!(answers, "{line}")
            .and_then(|()| answers.flush())
            .map_err(|error| error.to_string())
    };
    let checker = match Checker::open(card_data, kinds) {
        Ok(checker) => checker,
        Err(problem) => return say(&problem.replace('\n', " ")),
    };
    remember_panics();
    say(READY)?;
    for question in questions.lines() {
        let question = question.map_err(|error| error.to_string())?;
        let (kinds, card) = question
            .split_once('\t')
            .ok_or("a question is the tables, a tab and the card")?;
        let tables = kinds
            .split(',')
            .map(|kind| {
                let kind: TableKind = kind.parse()?;
                Ok((kind, checker.play(card, kind)))
            })
            .collect::<Result<_, String>>()?;
        let record = CardRecord {
            card: card.to_string(),
            tables,
        };
        say(&serde_json::to_string(&record).map_err(|error| error.to_string())?)?;
    }
    Ok(())
}
