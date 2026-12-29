//! A stand-in for the engine, for the tests of the queue and the API.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use engine::game::deck_loading::{DeckList, PlayerDeckList};
use engine::types::events::LossReason;
use engine::types::format::FormatConfig;
use engine::types::match_config::MatchConfig;
use engine::types::replay::{ReplayHeader, ReplayLog};
use engine::types::scheduled_event::{EventAim, EventTiming, ScheduledEventRequest};
use phase_ai::game_plan::{GamePlan, PlanRule};
use solo_bots::plan::PlanChoices;
use solo_bots::report::{
    DeckCards, Ending, GameRecord, GameRecording, RunSettings, SettingsProblem, MAX_GAMES,
    MAX_PLAN_RULES,
};

use super::{Bots, PlayGames};

/// Plays a game by calling a function with its number, which gives up when it is told to.
struct FakeGames<F>(F);

impl<F: Fn(u32, &AtomicBool) -> Option<GameRecord> + Send + Sync> PlayGames for FakeGames<F> {
    fn check(&self, settings: &RunSettings) -> Result<(), SettingsProblem> {
        if !(1..=MAX_GAMES).contains(&settings.games) {
            return Err(SettingsProblem::Games);
        }
        if settings.plan.rules.len() > MAX_PLAN_RULES {
            return Err(SettingsProblem::PlanRules);
        }
        if settings.deck_list.player.main_deck.is_empty() {
            return Err(SettingsProblem::NotACommanderDeck {
                reason: "no cards".to_owned(),
            });
        }
        Ok(())
    }

    fn suggest_plan(&self, deck: &PlayerDeckList) -> GamePlan {
        let early = |card: &String| PlanRule::PlayEarly { card: card.clone() };
        GamePlan {
            rules: deck.commander.iter().map(early).collect(),
        }
    }

    fn plan_choices(&self, deck: &PlayerDeckList, plan: &GamePlan) -> PlanChoices {
        let cards: BTreeSet<&String> = deck.commander.iter().chain(&deck.main_deck).collect();
        PlanChoices {
            cards: cards.into_iter().cloned().collect(),
            subtypes: vec!["Goblin".to_owned()],
            missing: vec![Vec::new(); plan.rules.len()],
        }
    }

    fn deck_cards(&self, settings: &RunSettings) -> DeckCards {
        let deck = &settings.deck_list.player;
        DeckCards {
            commanders: deck.commander.clone(),
            cards: [&deck.commander[..], &deck.main_deck].concat(),
        }
    }

    fn play(&self, _: &RunSettings, number: u32, cancel: &AtomicBool) -> Option<GameRecord> {
        (self.0)(number, cancel)
    }

    fn record(&self, settings: &RunSettings, number: u32) -> Result<GameRecording, String> {
        let nobody = AtomicBool::new(false);
        let record = (self.0)(number, &nobody).ok_or("nobody gave it up")?;
        let replay = ReplayLog::new(ReplayHeader {
            format_config: FormatConfig::commander(),
            match_config: MatchConfig::default(),
            player_count: 2,
            first_player: None,
            seed: number.into(),
            deck_data: Some(settings.deck_list.clone()),
            accepted_registrations: None,
        });
        Ok(GameRecording {
            replay,
            log: vec![Vec::new()],
            turn_starts: vec![0],
            record,
        })
    }
}

pub struct Fake {
    pub bots: Arc<Bots>,
    /// How often the card data was loaded.
    pub loaded: Arc<AtomicUsize>,
}

impl Fake {
    pub fn new(
        folder: &Path,
        threads: usize,
        play: impl Fn(u32) -> Ending + Send + Sync + 'static,
    ) -> Self {
        Self::of_build("aaa", folder, threads, play)
    }

    pub fn of_build(
        build: &str,
        folder: &Path,
        threads: usize,
        play: impl Fn(u32) -> Ending + Send + Sync + 'static,
    ) -> Self {
        Self::loading(build, folder, threads, || {}, play)
    }

    /// `load` takes the place of reading the card data.
    pub fn loading(
        build: &str,
        folder: &Path,
        threads: usize,
        load: impl Fn() + Send + Sync + 'static,
        play: impl Fn(u32) -> Ending + Send + Sync + 'static,
    ) -> Self {
        // These games don't listen, as one that hangs in the engine.
        let play = move |number, _: &AtomicBool| Some(play(number));
        Self::cancellable(build, folder, threads, load, play)
    }

    /// `play` is told when its game isn't wanted any more.
    pub fn cancellable(
        build: &str,
        folder: &Path,
        threads: usize,
        load: impl Fn() + Send + Sync + 'static,
        play: impl Fn(u32, &AtomicBool) -> Option<Ending> + Send + Sync + 'static,
    ) -> Self {
        let play = move |number, cancel: &AtomicBool| Some(game(number, play(number, cancel)?));
        Self::with_games(build, folder, threads, load, FakeGames(play))
    }

    /// `play` says everything that is kept of a game.
    pub fn of_records(
        folder: &Path,
        threads: usize,
        play: impl Fn(u32) -> GameRecord + Send + Sync + 'static,
    ) -> Self {
        let play = move |number, _: &AtomicBool| Some(play(number));
        Self::with_games("aaa", folder, threads, || {}, FakeGames(play))
    }

    fn with_games(
        build: &str,
        folder: &Path,
        threads: usize,
        load: impl Fn() + Send + Sync + 'static,
        games: impl PlayGames + 'static,
    ) -> Self {
        let loaded = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&loaded);
        let games: Arc<dyn PlayGames> = Arc::new(games);
        let open_table = move || {
            counter.fetch_add(1, Ordering::SeqCst);
            load();
            Ok(Arc::clone(&games))
        };
        let bots = Bots::new(
            build.to_owned(),
            threads,
            folder.to_owned(),
            Box::new(open_table),
        );
        Self {
            bots: Arc::new(bots),
            loaded,
        }
    }

    pub fn loaded(&self) -> usize {
        self.loaded.load(Ordering::SeqCst)
    }
}

pub fn game(number: u32, ending: Ending) -> GameRecord {
    GameRecord {
        number,
        ending,
        own_turns: 9,
        turns: Vec::new(),
        damage: BTreeMap::new(),
        cards: Vec::new(),
    }
}

pub fn won(turn: u32) -> Ending {
    Ending::Won {
        turn,
        reasons: BTreeSet::from([LossReason::LifeTotal]),
        card: None,
    }
}

pub fn never_ends() -> ! {
    loop {
        std::thread::park();
    }
}

/// A made-up deck against two opponents, one of whom wipes the board.
pub fn settings(games: u32) -> RunSettings {
    let deck = |commander: &str, land: &str| PlayerDeckList {
        main_deck: vec![land.to_owned(); 99],
        commander: vec![commander.to_owned()],
        ..PlayerDeckList::default()
    };
    let nobody = deck("Kenrith, the Returned King", "Plains");
    RunSettings {
        deck_name: "Goblins".to_owned(),
        deck_list: DeckList {
            player: deck("Krenko, Mob Boss", "Mountain"),
            opponent: nobody.clone(),
            ai_decks: vec![nobody],
            scheduled_events: vec![ScheduledEventRequest {
                after_turn: 6,
                card: "Wrath of God".to_owned(),
                aim: EventAim::BestTarget,
                timing: EventTiming::OwnTurn,
            }],
            ..DeckList::default()
        },
        games,
        plan: Default::default(),
    }
}

/// Waits for what other threads do, and gives up on what never comes.
pub fn until(what: &str, mut holds: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !holds() {
        assert!(Instant::now() < end, "never happened: {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}
