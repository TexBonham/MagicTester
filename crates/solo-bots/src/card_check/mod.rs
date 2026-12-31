//! Plays single cards at three prepared tables and writes down what happened, so that
//! somebody can judge a card from one sheet, and a change of the engine shows every
//! card that plays differently.
//!
//! A game depends on nothing but the card, the table and the card file: the same
//! input gives the same bytes, however many games run beside it.

pub mod compare;
pub mod lanes;
mod play;
mod record;
pub mod table;

use std::collections::BTreeMap;
use std::panic;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use engine::database::CardDatabase;
use engine::types::game_state::GameState;
use phase_ai::harness_game::panic_message;
use serde::{Deserialize, Serialize};

pub use table::TableKind;

use crate::play::on_deep_stack;

/// One card and what happened with it, a line of the program's file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardRecord {
    pub card: String,
    pub tables: BTreeMap<TableKind, Played>,
}

/// A game at one table. A crash is a result too, and the run goes on after it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Played {
    Crashed { crashed: String },
    Game(Box<Game>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Game {
    /// Whether the card came to the table: cast, played as a land or put there.
    pub cast: bool,
    /// The way it came, in words.
    pub how: String,
    /// `end`, `game over`, or why the game went no further.
    pub stop: String,
    /// Where the first copy of the card was at the end.
    pub zone_at_end: String,
    /// How often each ability of the card was used, by its text.
    pub abilities_used: BTreeMap<String, u32>,
    /// How often each trigger of the card fired, by its text.
    pub triggers_fired: BTreeMap<String, u32>,
    /// What the players were asked, each question once, in the order of the game.
    pub prompts: Vec<String>,
    pub boards: Vec<Board>,
    pub log: Vec<String>,
}

/// The table at one moment, told by what is different from the moment before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Board {
    pub when: String,
    pub players: String,
    /// Permanents that weren't there before, or looked different.
    pub new: Vec<String>,
    pub gone: Vec<String>,
}

/// Where the last crash was. One game runs at a time in a process that remembers.
static LAST_PANIC: Mutex<Option<String>> = Mutex::new(None);

/// Keeps the place of a crash for the record, in place of a message on the screen.
fn remember_panics() {
    panic::set_hook(Box::new(|info| {
        let place = info.location().map(ToString::to_string);
        *LAST_PANIC.lock().unwrap_or_else(PoisonError::into_inner) = place;
    }));
}

fn last_panic() -> Option<String> {
    LAST_PANIC
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
}

/// The card file and the three tables, ready for any number of cards.
pub struct Checker {
    cards: Arc<CardDatabase>,
    tables: BTreeMap<TableKind, GameState>,
}

impl Checker {
    /// Reads the card file and sets the tables. Fails if a card that the tables need
    /// isn't in the file.
    pub fn open(card_data: &Path, kinds: &[TableKind]) -> Result<Self, String> {
        on_deep_stack(|| {
            let cards = CardDatabase::from_export(card_data).map_err(|error| error.to_string())?;
            let cards = Arc::new(cards);
            let tables = kinds
                .iter()
                .map(|&kind| Ok((kind, table::set(&cards, kind, None)?)))
                .collect::<Result<_, String>>()?;
            Ok(Self { cards, tables })
        })
        .unwrap_or_else(|payload| Err(panic_message(&*payload)))
        .map_err(|error| format!("{}: {error}", card_data.display()))
    }

    pub fn knows(&self, card: &str) -> bool {
        self.cards.get_face_by_name(card).is_some()
    }

    /// Plays the card at one table.
    pub fn play(&self, card: &str, kind: TableKind) -> Played {
        on_deep_stack(|| match self.seat(card, kind) {
            Ok(seated) => Played::Game(Box::new(play::play(seated, kind))),
            Err(crashed) => Played::Crashed { crashed },
        })
        .unwrap_or_else(|payload| {
            let message = panic_message(&*payload);
            Played::Crashed {
                crashed: match last_panic() {
                    Some(place) => format!("{message}, at {place}"),
                    None => message,
                },
            }
        })
    }

    fn seat(&self, card: &str, kind: TableKind) -> Result<table::Seated, String> {
        let face = self
            .cards
            .get_face_by_name(card)
            .ok_or_else(|| format!("no card is called {card}"))?;
        let table = self
            .tables
            .get(&kind)
            .ok_or_else(|| format!("the {kind} table isn't set"))?;
        table::seat(&self.cards, table, kind, face)
    }
}
