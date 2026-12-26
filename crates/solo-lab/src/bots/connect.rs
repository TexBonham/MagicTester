//! The connection to `solo_bots`, which plays the games.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use solo_bots::play::GameTable;
use solo_bots::report::{DeckCards, GameRecord, GameRecording, RunSettings, SettingsProblem};

use super::PlayGames;

impl PlayGames for GameTable {
    fn check(&self, settings: &RunSettings) -> Result<(), SettingsProblem> {
        GameTable::check(self, settings)
    }

    fn deck_cards(&self, settings: &RunSettings) -> DeckCards {
        GameTable::deck_cards(self, settings)
    }

    fn play(&self, settings: &RunSettings, number: u32, cancel: &AtomicBool) -> Option<GameRecord> {
        GameTable::play(self, settings, number, cancel)
    }

    fn record(&self, settings: &RunSettings, number: u32) -> Result<GameRecording, String> {
        GameTable::record(self, settings, number)
    }
}

pub fn open_table(card_data: &Path) -> Result<Arc<dyn PlayGames>, String> {
    Ok(Arc::new(GameTable::open(card_data)?))
}
