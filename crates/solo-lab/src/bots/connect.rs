//! The connection to `solo_bots`. Its games (`GameTable`) and its statistics are
//! being written: until they are here, no run can start, and the results are the
//! few numbers below.

use std::path::Path;
use std::sync::Arc;

use engine::types::log::GameLogEntry;
use engine::types::replay::ReplayLog;
use serde::{Deserialize, Serialize};
use solo_bots::report::{Ending, Estimate, GameRecord, RunComparison, RunSummary, TURN_LIMIT};

use super::PlayGames;

/// Stands in for `solo_bots::report::GameRecording`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameRecording {
    pub replay: ReplayLog,
    /// `log[i]` holds the entries of action `i`.
    pub log: Vec<Vec<GameLogEntry>>,
}

pub fn open_table(_card_data: &Path) -> Result<Arc<dyn PlayGames>, String> {
    Err("This version of the program can't play bot games yet.".to_owned())
}

pub fn summarize(games: &[GameRecord]) -> RunSummary {
    let numbers = |of: fn(&Ending) -> bool| -> Vec<u32> {
        let mut numbers: Vec<u32> = games
            .iter()
            .filter(|game| of(&game.ending))
            .map(|game| game.number)
            .collect();
        numbers.sort_unstable();
        numbers
    };
    let count = |of| u32::try_from(numbers(of).len()).unwrap_or(u32::MAX);
    let mut turns: Vec<u32> = games
        .iter()
        .filter_map(|game| match game.ending {
            Ending::Won { turn, .. } => Some(turn),
            Ending::LostToOwnCards { .. } | Ending::TurnLimit => Some(TURN_LIMIT + 1),
            Ending::Stalled { .. } | Ending::Crashed { .. } => None,
        })
        .collect();
    turns.sort_unstable();
    RunSummary {
        games: u32::try_from(games.len()).unwrap_or(u32::MAX),
        won: count(|ending| matches!(ending, Ending::Won { .. })),
        no_win: count(|ending| matches!(ending, Ending::TurnLimit)),
        lost_to_own_cards: count(|ending| matches!(ending, Ending::LostToOwnCards { .. })),
        stalled: numbers(|ending| matches!(ending, Ending::Stalled { .. })),
        crashed: numbers(|ending| matches!(ending, Ending::Crashed { .. })),
        typical_win: turns
            .get(turns.len() / 2)
            .copied()
            .filter(|turn| *turn <= TURN_LIMIT),
        earliest_win: turns.first().copied().filter(|turn| *turn <= TURN_LIMIT),
        average_win: None,
        won_by_turn: Vec::new(),
        ways: Vec::new(),
        damage: Vec::new(),
        cards: Vec::new(),
        turns: Vec::new(),
    }
}

pub fn compare(first: &[GameRecord], second: &[GameRecord]) -> Option<RunComparison> {
    let shared = first
        .iter()
        .filter(|game| second.iter().any(|other| other.number == game.number))
        .count();
    let unknown = Estimate {
        value: 0.0,
        margin: None,
    };
    (shared > 0).then(|| RunComparison {
        games: u32::try_from(shared).unwrap_or(u32::MAX),
        turns: unknown,
        won: unknown,
    })
}
