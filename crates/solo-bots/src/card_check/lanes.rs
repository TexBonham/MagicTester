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

/// How long the run waits for its processes.
#[derive(Debug, Clone, Copy)]
pub struct Patience {
    /// No answer after this means that the engine is in an endless loop. Everything else
    /// that goes in circles ends by its number of steps.
    pub hangs: Duration,
    /// Between two tries to start a process, which can fail while the memory is full.
    pub pause: Duration,
}

impl Default for Patience {
    fn default() -> Self {
        Self {
            hangs: Duration::from_secs(300),
            pause: Duration::from_secs(20),
        }
    }
}

/// How often a process is started before its card is given up.
const STARTS: usize = 3;

/// Worth a word to the person who waits.
const SLOW: Duration = Duration::from_secs(10);

/// What a child writes once it has read the cards.
const READY: &str = "ready";

/// A run: the program that plays, what it plays with, and in how many processes.
pub struct Run<'a> {
    pub program: &'a Path,
    pub card_data: &'a Path,
    pub kinds: &'a [TableKind],
    pub threads: usize,
    pub patience: Patience,
}

impl Run<'_> {
    /// Plays every card of `names` and writes one line each, in their order.
    pub fn play(&self, names: &[String], out: impl Write) -> Result<(), String> {
        // One at first: a card file that can't be used is found out only once.
        let first = Lane::start(self)?;
        let next = AtomicUsize::new(0);
        let (sender, results) = channel();
        let mut out = BufWriter::new(out);
        thread::scope(|scope| {
            let mut first = Some(first);
            for _ in 0..self.threads.clamp(1, names.len().max(1)) {
                let mut lane = first.take();
                let (sender, next) = (sender.clone(), &next);
                scope.spawn(move || loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(card) = names.get(index) else { break };
                    let begun = Instant::now();
                    let record = self.play_card(&mut lane, card);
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

    /// All tables at once. If that takes the process down, one after another, to know which.
    fn play_card(&self, lane: &mut Option<Lane>, card: &str) -> CardRecord {
        if let Ok(record) = self.ask(lane, card, self.kinds) {
            return record;
        }
        let mut record = CardRecord {
            card: card.to_string(),
            tables: Default::default(),
        };
        for &kind in self.kinds {
            match self.ask(lane, card, &[kind]) {
                Ok(one) => record.tables.extend(one.tables),
                Err(crashed) => {
                    record.tables.insert(kind, Played::Crashed { crashed });
                }
            }
        }
        record
    }

    /// `Err` says how the lane ended. The next card gets another one.
    fn ask(
        &self,
        lane: &mut Option<Lane>,
        card: &str,
        kinds: &[TableKind],
    ) -> Result<CardRecord, String> {
        let mut running = match lane.take() {
            Some(running) => running,
            None => self.start_again()?,
        };
        let record = running.ask(card, kinds, self.patience)?;
        *lane = Some(running);
        Ok(record)
    }

    /// A process that doesn't start costs a card and not the run.
    fn start_again(&self) -> Result<Lane, String> {
        let mut problem = String::new();
        for start in 0..STARTS {
            if start > 0 {
                thread::sleep(self.patience.pause);
            }
            match Lane::start(self) {
                Ok(lane) => return Ok(lane),
                Err(error) => problem = error,
            }
        }
        Err(format!("no process to play it: {problem}"))
    }
}

/// Hands the results on by their number, whatever order they come in.
fn in_order(
    results: Receiver<(usize, CardRecord)>,
    mut write: impl FnMut(CardRecord) -> Result<(), String>,
) -> Result<(), String> {
    let mut early = std::collections::BTreeMap::new();
    let mut due = 0;
    for (index, record) in results {
        early.insert(index, record);
        while let Some(record) = early.remove(&due) {
            write(record)?;
            due += 1;
        }
    }
    Ok(())
}

struct Lane {
    child: Child,
    questions: ChildStdin,
    answers: Receiver<String>,
}

impl Lane {
    fn start(run: &Run) -> Result<Self, String> {
        let names: Vec<&str> = run.kinds.iter().map(|kind| kind.name()).collect();
        let mut child = Command::new(run.program)
            .arg("lane")
            .arg(run.card_data)
            .arg(names.join(","))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|error| format!("{}: {error}", run.program.display()))?;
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
        match lane.answers.recv_timeout(run.patience.hangs) {
            Ok(line) if line == READY => Ok(lane),
            Ok(problem) => Err(problem),
            Err(_) => Err("a process for the games didn't start".to_string()),
        }
    }

    /// `Err` says how the process ended. It's of no more use then.
    fn ask(
        &mut self,
        card: &str,
        kinds: &[TableKind],
        patience: Patience,
    ) -> Result<CardRecord, String> {
        let names: Vec<&str> = kinds.iter().map(|kind| kind.name()).collect();
        let is_asked = writeln!(self.questions, "{}\t{card}", names.join(","))
            .and_then(|()| self.questions.flush());
        let answer = match is_asked {
            Ok(()) => self.answers.recv_timeout(patience.hangs),
            Err(_) => Err(RecvTimeoutError::Disconnected),
        };
        match answer {
            Ok(line) => serde_json::from_str(&line).map_err(|error| error.to_string()),
            Err(RecvTimeoutError::Timeout) => Err(format!(
                "no answer from the engine for {} s",
                patience.hangs.as_secs()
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
