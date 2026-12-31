//! Made-up decks and a small card file for the tests of whole games.

use std::path::PathBuf;
use std::sync::Arc;

use engine::database::integration_fixture::{self, Shard};
use engine::database::CardDatabase;
use engine::game::deck_loading::{DeckList, PlayerDeckList};
use solo_bots::play::GameTable;
use solo_bots::report::RunSettings;
use tempfile::TempDir;

/// A few cards of the engine's fixture, in a file like the app's.
pub struct Cards {
    pub table: GameTable,
    /// The same file, read a second time as the replay viewer does.
    pub database: Arc<CardDatabase>,
}

/// The cards in a file of a folder that is gone when it's dropped.
pub fn card_file(names: &[&str]) -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("a folder for the cards");
    let file = dir.path().join("card-data.json");
    std::fs::write(&file, export(names)).expect("write the cards");
    (dir, file)
}

impl Cards {
    pub fn named(names: &[&str]) -> Self {
        let (_dir, file) = card_file(names);
        Self {
            table: GameTable::open(&file).expect("the cards can be read"),
            database: Arc::new(CardDatabase::from_export(&file).expect("the cards can be read")),
        }
    }
}

fn export(names: &[&str]) -> String {
    let keys: Vec<String> = names
        .iter()
        .map(|name| format!(r#"{{"key":"{}","#, name.to_lowercase()))
        .collect();
    let shards: Vec<Shard> = integration_fixture::read_shards(&integration_fixture::path())
        .expect("the fixture can be read")
        .into_iter()
        .map(|shard| Shard {
            text: shard
                .text
                .lines()
                .filter(|line| keys.iter().any(|key| line.starts_with(key)))
                .collect::<Vec<_>>()
                .join("\n"),
            name: shard.name,
        })
        .collect();
    let found: usize = shards.iter().map(|shard| shard.text.lines().count()).sum();
    assert_eq!(found, names.len(), "every card is in the fixture");
    integration_fixture::splice(&shards).expect("the cards make one file")
}

pub fn deck(cards: &[(usize, &str)]) -> PlayerDeckList {
    PlayerDeckList {
        main_deck: cards
            .iter()
            .flat_map(|&(count, name)| std::iter::repeat_n(name.to_string(), count))
            .collect(),
        ..Default::default()
    }
}

pub fn lands(count: usize) -> PlayerDeckList {
    deck(&[(count, "Plains")])
}

pub fn settings<const OPPONENTS: usize>(
    player: PlayerDeckList,
    opponents: [PlayerDeckList; OPPONENTS],
) -> RunSettings {
    let mut opponents = opponents.into_iter();
    RunSettings {
        deck_name: "Made up".to_string(),
        deck_list: DeckList {
            player,
            opponent: opponents.next().expect("at least one opponent"),
            ai_decks: opponents.collect(),
            ..Default::default()
        },
        games: 5,
        plan: Default::default(),
    }
}
