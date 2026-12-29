//! The connection to `solo_bots`, which plays the games.

use std::panic::resume_unwind;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use engine::game::deck_loading::PlayerDeckList;
use phase_ai::game_plan::suggest::suggest;
use phase_ai::game_plan::GamePlan;
use solo_bots::plan::PlanChoices;
use solo_bots::play::{on_deep_stack, GameTable};
use solo_bots::report::{DeckCards, GameRecord, GameRecording, RunSettings, SettingsProblem};

use super::PlayGames;

impl PlayGames for GameTable {
    fn check(&self, settings: &RunSettings) -> Result<(), SettingsProblem> {
        GameTable::check(self, settings)
    }

    fn deck_cards(&self, settings: &RunSettings) -> DeckCards {
        GameTable::deck_cards(self, settings)
    }

    fn suggest_plan(&self, deck: &PlayerDeckList) -> GamePlan {
        let others = deck.main_deck.iter().chain(&deck.companion);
        let (commanders, others) = (self.front_faces(&deck.commander), self.front_faces(others));
        on_deep_stack(|| suggest(&commanders, &others))
            .unwrap_or_else(|payload| resume_unwind(payload))
    }

    fn plan_choices(&self, deck: &PlayerDeckList, plan: &GamePlan) -> PlanChoices {
        GameTable::plan_choices(self, deck, plan)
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
