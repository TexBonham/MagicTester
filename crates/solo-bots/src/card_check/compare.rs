//! Compares two runs, and lists what a run shows without anybody reading it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::io::BufRead;

use engine::database::CardDatabase;
use engine::types::ability::{is_mana_ability, AbilityKind, TriggerDefinition};
use engine::types::triggers::TriggerMode;

use super::{CardRecord, Game, Played, TableKind};

/// Reads the lines of a run one by one: a file of all cards doesn't fit in memory.
pub fn records(file: impl BufRead) -> impl Iterator<Item = Result<CardRecord, String>> {
    file.lines().enumerate().map(|(index, line)| {
        let line = line.map_err(|error| error.to_string())?;
        serde_json::from_str(&line).map_err(|error| format!("line {}: {error}", index + 1))
    })
}

/// One block for each card that plays differently, and the count at the end.
pub fn compare(
    old: impl Iterator<Item = Result<CardRecord, String>>,
    new: impl Iterator<Item = Result<CardRecord, String>>,
    mut print: impl FnMut(&str),
) -> Result<usize, String> {
    let (mut old, mut new) = (old.fuse(), new.fuse());
    // Both runs are in the order of their list of names. Where the lists differ, a card
    // waits here for its other half.
    let mut waiting_old: BTreeMap<String, CardRecord> = BTreeMap::new();
    let mut waiting_new: BTreeMap<String, CardRecord> = BTreeMap::new();
    let (mut cards, mut different) = (0, 0);
    loop {
        let (left, right) = (old.next().transpose()?, new.next().transpose()?);
        if left.is_none() && right.is_none() {
            break;
        }
        waiting_old.extend(left.map(|record| (record.card.clone(), record)));
        let pairs = [
            right.and_then(|new| match waiting_old.remove(&new.card) {
                Some(old) => Some((old, new)),
                None => {
                    waiting_new.insert(new.card.clone(), new);
                    None
                }
            }),
            // The old card of this round, if its partner came earlier.
            waiting_old
                .keys()
                .find(|card| waiting_new.contains_key(*card))
                .cloned()
                .and_then(|card| waiting_old.remove(&card).zip(waiting_new.remove(&card))),
        ];
        for (old, new) in pairs.into_iter().flatten() {
            cards += 1;
            if let Some(block) = difference(&old, &new) {
                different += 1;
                print(&block);
            }
        }
    }
    for (side, waiting) in [("old", &waiting_old), ("new", &waiting_new)] {
        for card in waiting.keys() {
            print(&format!("{card}\n  only in the {side} run\n"));
        }
    }
    print(&format!(
        "{different} of {cards} cards play differently; {} only in the old run, {} only in the new one",
        waiting_old.len(),
        waiting_new.len()
    ));
    Ok(different)
}

/// The first line of each table that differs, on both sides.
fn difference(old: &CardRecord, new: &CardRecord) -> Option<String> {
    let kinds: BTreeSet<TableKind> = old
        .tables
        .keys()
        .chain(new.tables.keys())
        .copied()
        .collect();
    let mut block = String::new();
    for kind in kinds {
        let (was, is) = (lines(old.tables.get(&kind)), lines(new.tables.get(&kind)));
        let longest = was.len().max(is.len());
        let first = (0..longest).find(|&index| was.get(index) != is.get(index));
        if let Some(index) = first {
            let nothing = "(nothing more)".to_string();
            let _ = writeln!(
                block,
                "  {kind}, old: {}",
                was.get(index).unwrap_or(&nothing)
            );
            let _ = writeln!(
                block,
                "  {kind}, new: {}",
                is.get(index).unwrap_or(&nothing)
            );
        }
    }
    (!block.is_empty()).then(|| format!("{}\n{block}", old.card))
}

/// A game as lines, what happened first and the sums last: the first difference is then
/// the event that led to the others.
fn lines(played: Option<&Played>) -> Vec<String> {
    let game = match played {
        None => return vec!["not played".to_string()],
        Some(Played::Crashed { crashed }) => return vec![format!("crashed: {crashed}")],
        Some(Played::Game(game)) => game,
    };
    let Game {
        cast,
        how,
        stop,
        zone_at_end,
        abilities_used,
        triggers_fired,
        prompts,
        boards,
        log,
    } = &**game;
    let mut lines = log.clone();
    for board in boards {
        lines.push(format!("[{}] {}", board.when, board.players));
        for (word, rows) in [("new", &board.new), ("gone", &board.gone)] {
            lines.extend(
                rows.iter()
                    .map(|row| format!("[{}] {word}: {row}", board.when)),
            );
        }
    }
    lines.push(format!("came to the table: {cast}, {how}"));
    lines.push(format!("stop: {stop}"));
    lines.push(format!("at the end in: {zone_at_end}"));
    for (word, counts) in [("used", abilities_used), ("fired", triggers_fired)] {
        lines.extend(
            counts
                .iter()
                .map(|(text, times)| format!("{word} {times}: {text}")),
        );
    }
    lines.push(format!("asked: {}", prompts.join(", ")));
    lines
}

/// What looks wrong or was never tried, each with its cards.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Findings {
    pub cards: usize,
    pub crashed: Vec<String>,
    pub stuck: Vec<String>,
    pub never_cast: Vec<String>,
    pub ability_never_used: Vec<String>,
    pub trigger_never_fired: Vec<String>,
}

impl Findings {
    pub fn of(
        records: impl Iterator<Item = Result<CardRecord, String>>,
        cards: &CardDatabase,
    ) -> Result<Self, String> {
        let mut findings = Self::default();
        for record in records {
            findings.add(&record?, cards);
        }
        Ok(findings)
    }

    fn add(&mut self, record: &CardRecord, cards: &CardDatabase) {
        self.cards += 1;
        let name = &record.card;
        let mut games = Vec::new();
        for (kind, played) in &record.tables {
            match played {
                Played::Crashed { crashed } => {
                    self.crashed.push(format!("{name} ({kind}): {crashed}"));
                }
                Played::Game(game) => {
                    if game.stop.starts_with("stuck") {
                        self.stuck.push(format!("{name} ({kind}): {}", game.stop));
                    }
                    games.push(game);
                }
            }
        }
        if games.is_empty() {
            return;
        }
        if !games.iter().any(|game| game.cast) {
            self.never_cast.push(name.clone());
            return;
        }
        let Some(face) = cards.get_face_by_name(name) else {
            return;
        };
        let did = |counts: &dyn Fn(&Game) -> &BTreeMap<String, u32>, text: &str| {
            games.iter().any(|game| counts(game).contains_key(text))
        };
        for (index, ability) in face.abilities.iter().enumerate() {
            if ability.kind != AbilityKind::Activated {
                continue;
            }
            // As the game names it.
            let number = format!("ability {}", index + 1);
            let text = ability.description.as_deref().unwrap_or(&number);
            let is_used = did(&|game| &game.abilities_used, text)
                || is_mana_ability(ability) && did(&|game| &game.abilities_used, "mana");
            if !is_used {
                self.ability_never_used.push(format!("{name}: {text}"));
            }
        }
        // A trigger that makes mana does it at once, and nobody sees it wait. "You may exert"
        // is a choice of the attack.
        let shows = |trigger: &&TriggerDefinition| {
            let is_a_choice = trigger.mode == TriggerMode::Exerted && trigger.execute.is_none();
            trigger.mode != TriggerMode::TapsForMana && !is_a_choice
        };
        for trigger in face.triggers.iter().filter(shows) {
            let text = trigger.description.as_deref().unwrap_or("without a text");
            if !did(&|game| &game.triggers_fired, text) {
                self.trigger_never_fired.push(format!("{name}: {text}"));
            }
        }
    }

    pub fn print(&self) -> String {
        let mut text = format!("{} cards\n", self.cards);
        for (title, rows) in [
            ("Crashed", &self.crashed),
            ("Stuck", &self.stuck),
            ("Never cast", &self.never_cast),
            ("Activated ability never used", &self.ability_never_used),
            ("Trigger never fired", &self.trigger_never_fired),
        ] {
            let _ = writeln!(text, "\n{title}: {}", rows.len());
            for row in rows {
                let _ = writeln!(text, "- {row}");
            }
        }
        text
    }
}
