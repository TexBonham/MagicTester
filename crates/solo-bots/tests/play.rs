//! One numbered game of the bot, and its recording for the replay viewer.
//!
//! The decks are made up and small, from the engine's committed card fixture. Only
//! the tests of [`GameTable::check`] need a deck that is legal in Commander.

// As in phase-ai: the proof that a `GameState` is `Send` exceeds the default of 128.
#![recursion_limit = "512"]

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier, OnceLock};

use engine::database::integration_fixture::{self, Shard};
use engine::database::{CardDatabase, ComboTable};
use engine::game::deck_loading::{DeckList, PlayerDeckList};
use engine::game::replay::ReplayPlayer;
use engine::types::events::LossReason;
use engine::types::game_state::{GameState, WaitingFor};
use engine::types::player::PlayerId;
use engine::types::replay::{RecordedActionKind, ReplayLog};
use engine::types::scheduled_event::{EventAim, EventStage, EventTiming, ScheduledEventRequest};
use phase_ai::auto_play::AiActionResult;
use solo_bots::play::{GameTable, ACTIONS_PER_BATCH, ACTION_CAP};
use solo_bots::report::{Ending, GameRecord, RunSettings, SettingsProblem, MAX_GAMES, TURN_LIMIT};

const HOUND: &str = "Isamaru, Hound of Konda";
const CARDS: [&str; 5] = [
    HOUND,
    "Savannah Lions",
    "Serra Angel",
    "Wrath of God",
    "Plains",
];

/// The few cards of [`CARDS`], in a file like the app's.
struct Cards {
    table: GameTable,
    /// The same file, read a second time as the replay viewer does.
    viewer: Arc<CardDatabase>,
}

fn cards() -> &'static Cards {
    static CARDS: OnceLock<Cards> = OnceLock::new();
    CARDS.get_or_init(|| {
        let dir = tempfile::tempdir().expect("a folder for the cards");
        let file = dir.path().join("card-data.json");
        std::fs::write(&file, export()).expect("write the cards");
        Cards {
            table: GameTable::open(&file).expect("the cards can be read"),
            viewer: Arc::new(CardDatabase::from_export(&file).expect("the cards can be read")),
        }
    })
}

fn export() -> String {
    let keys: Vec<String> = CARDS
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
    assert_eq!(found, CARDS.len(), "every card is in the fixture");
    integration_fixture::splice(&shards).expect("the cards make one file")
}

fn copies(count: usize, name: &str) -> impl Iterator<Item = String> {
    std::iter::repeat_n(name.to_string(), count)
}

fn lands(count: usize) -> PlayerDeckList {
    PlayerDeckList {
        main_deck: copies(count, "Plains").collect(),
        ..Default::default()
    }
}

/// Small creatures that win by attacking.
fn hounds() -> PlayerDeckList {
    PlayerDeckList {
        main_deck: copies(26, "Plains")
            .chain(copies(22, "Savannah Lions"))
            .chain(copies(12, "Serra Angel"))
            .collect(),
        commander: vec![HOUND.to_string()],
        ..Default::default()
    }
}

/// Legal in Commander: basic lands are the one card that a deck may repeat.
fn legal() -> PlayerDeckList {
    PlayerDeckList {
        commander: vec![HOUND.to_string()],
        ..lands(99)
    }
}

fn settings<const OPPONENTS: usize>(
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
    }
}

fn event(after_turn: u32, card: &str) -> ScheduledEventRequest {
    ScheduledEventRequest {
        after_turn,
        card: card.to_string(),
        aim: EventAim::default(),
        timing: EventTiming::default(),
    }
}

fn play(settings: &RunSettings, number: u32) -> GameRecord {
    play_watched(settings, number, ACTION_CAP, &mut |_| {})
}

/// A game that nobody cancels, with a look at each of its actions.
fn play_watched(
    settings: &RunSettings,
    number: u32,
    action_cap: usize,
    on_action: &mut (dyn FnMut(&AiActionResult) + Send),
) -> GameRecord {
    cards()
        .table
        .play_observed(
            settings,
            number,
            action_cap,
            &AtomicBool::new(false),
            on_action,
        )
        .expect("nobody cancels it")
}

/// The game, and the state it ended with.
fn play_to_the_end(settings: &RunSettings, number: u32) -> (GameRecord, GameState) {
    let mut end = None;
    let record = play_watched(settings, number, ACTION_CAP, &mut |done| {
        end = Some(done.state.clone());
    });
    (record, end.expect("a game has at least one action"))
}

fn replay(settings: &RunSettings, number: u32) -> ReplayLog {
    let recording = cards().table.record(settings, number);
    recording.expect("a recording").replay
}

fn viewer(log: ReplayLog, combos: &ComboTable) -> ReplayPlayer {
    ReplayPlayer::load(log, Some(&cards().viewer), combos).expect("the recording loads")
}

/// What the viewer shows at the end of the recording of a game.
fn watched_end(settings: &RunSettings, number: u32) -> GameState {
    let mut player = viewer(replay(settings, number), &ComboTable::default());
    let end = player.len();
    player
        .seek(end)
        .expect("every recorded action applies")
        .clone()
}

fn winner(state: &GameState) -> Option<Option<PlayerId>> {
    match state.waiting_for {
        WaitingFor::GameOver { winner } => Some(winner),
        _ => None,
    }
}

fn assert_same_end(watched: &GameState, played: &GameState) {
    assert_eq!(winner(watched), winner(played));
    assert_eq!(
        watched.players.iter().map(|p| p.life).collect::<Vec<_>>(),
        played.players.iter().map(|p| p.life).collect::<Vec<_>>()
    );
    assert_eq!(watched.turn_number, played.turn_number);
    assert_eq!(
        watched.players[0].turns_taken,
        played.players[0].turns_taken
    );
    assert_eq!(watched.battlefield, played.battlefield);
}

#[test]
fn the_same_number_gives_the_same_game() {
    let settings = settings(hounds(), [lands(99)]);
    let (alone, beside, other) = std::thread::scope(|scope| {
        let beside = scope.spawn(|| play(&settings, 3));
        let other = scope.spawn(|| play(&settings, 4));
        (
            play(&settings, 3),
            beside.join().expect("game 3"),
            other.join().expect("game 4"),
        )
    });
    assert_eq!(alone, beside);
    assert_eq!((alone.number, other.number), (3, 4));

    // Two games can end alike and still differ on the way.
    let moves = |number| {
        serde_json::to_value(replay(&settings, number).actions).expect("actions serialize")
    };
    let third = moves(3);
    assert_eq!(third, moves(3));
    assert_ne!(third, moves(4));
}

#[test]
fn a_recording_plays_back_to_the_same_end() {
    let settings = settings(hounds(), [lands(99)]);
    let (record, played) = play_to_the_end(&settings, 3);
    let Ending::Won { turn, reasons, .. } = &record.ending else {
        panic!("the hounds win in time: {record:?}");
    };
    assert_eq!(*turn, record.own_turns);
    assert!(!reasons.is_empty());
    assert_eq!(winner(&played), Some(Some(PlayerId(0))));

    let recording = cards().table.record(&settings, 3).expect("a recording");
    assert_eq!(recording.log.len(), recording.replay.actions.len());
    assert!(recording.log.iter().any(|entries| !entries.is_empty()));
    let actions = &recording.replay.actions;
    for (kind, found) in [
        (
            "ordinary actions",
            actions
                .iter()
                .any(|action| action.kind == RecordedActionKind::Submitted),
        ),
        (
            "passes on an empty stack",
            actions
                .iter()
                .any(|action| matches!(action.kind, RecordedActionKind::OwnedPriorityPass { .. })),
        ),
        (
            "passes on a spell",
            actions.iter().any(|action| {
                matches!(
                    action.kind,
                    RecordedActionKind::VerifiedAiPriorityPass { .. }
                )
            }),
        ),
    ] {
        assert!(found, "the recording has no {kind}");
    }
    assert_same_end(&watched_end(&settings, 3), &played);
}

#[test]
fn a_combo_table_of_the_app_does_not_change_a_recording() {
    let settings = settings(hounds(), [lands(99)]);
    let log = replay(&settings, 3);
    let combos = ComboTable::from_json_str(
        &serde_json::json!({
            "provenance": {
                "snapshot_date": "2026-01-01",
                "table_version": "test",
                "attribution": "made up",
                "card_pool_version": "test",
                "filtered": {
                    "not_commander_legal": 0, "not_ok": 0, "template": 0, "one_card": 0,
                    "three_or_more": 0, "unknown_card": 0, "irrelevant": 0, "kept": 1,
                    "multi_zone_pieces": 0
                },
                "omitted": []
            },
            "entries": [{
                "pieces": [
                    { "key": "savannah lions", "display": "Savannah Lions", "zone": "library" },
                    { "key": "serra angel", "display": "Serra Angel", "zone": "library" }
                ],
                "relevance": "standalone",
                "setup": "as_printed",
                "mana_value_needed": 6,
                "assemble_cost": 6,
                "popularity": 1000,
                "outcomes": [{ "kind": "wins" }],
                "axes": []
            }]
        })
        .to_string(),
    )
    .expect("a combo table");

    let mut without = viewer(log.clone(), &ComboTable::default());
    let mut with = viewer(log, &combos);
    let estimate = |state: &GameState| state.deck_pools[0].estimated_bracket_tier;
    let start = without.seek(0).expect("the start").clone();
    let start_with = with.seek(0).expect("the start").clone();
    assert_ne!(
        estimate(&start),
        estimate(&start_with),
        "the table must matter for this deck, or the test shows nothing"
    );
    assert_eq!(start.players, start_with.players);
    let end = without.len();
    let without = without.seek(end).expect("plays back").clone();
    assert_same_end(with.seek(end).expect("plays back"), &without);
}

#[test]
fn an_event_is_in_the_recording() {
    let mut settings = settings(hounds(), [lands(99)]);
    settings.deck_list.scheduled_events = vec![event(2, "Wrath of God")];
    let log = replay(&settings, 3);
    let mut player = viewer(log, &ComboTable::default());
    let played = (0..=player.len()).find_map(|at| {
        let state = player.seek(at).expect("plays back");
        match state.scheduled_events[0].stage {
            EventStage::Played { turn, .. } => Some(turn),
            EventStage::Waiting { .. } | EventStage::Dealt { .. } => None,
        }
    });
    assert_eq!(played, Some(2));
}

#[test]
fn a_game_stops_after_the_twentieth_own_turn() {
    let settings = settings(lands(60), [lands(60)]);
    let (record, played) = play_to_the_end(&settings, 1);
    assert_eq!(record.ending, Ending::TurnLimit);
    assert_eq!(record.own_turns, 20);
    assert_eq!(record.own_turns, TURN_LIMIT);
    let watched = watched_end(&settings, 1);
    assert_eq!(watched.players[0].turns_taken, 20);
    assert_same_end(&watched, &played);
}

#[test]
fn three_opponents_are_counted_by_own_turns() {
    let settings = settings(lands(60), [lands(60), lands(60), lands(60)]);
    let (record, played) = play_to_the_end(&settings, 2);
    assert_eq!(played.players.len(), 4);
    assert_eq!(record.ending, Ending::TurnLimit);
    assert_eq!(record.own_turns, played.players[0].turns_taken);
    assert!(
        played.turn_number >= 4 * record.own_turns - 3,
        "the opponents had their turns too: {}",
        played.turn_number
    );
}

/// Opponents with small libraries run out of cards one after another.
#[test]
fn a_win_comes_with_the_last_opponents_loss() {
    let settings = settings(lands(60), [lands(8), lands(12), lands(9)]);
    let (record, played) = play_to_the_end(&settings, 1);
    assert_eq!(winner(&played), Some(Some(PlayerId(0))));
    // The second opponent draws its last card on its fifth turn.
    assert_eq!(
        record.ending,
        Ending::Won {
            turn: played.players[0].turns_taken,
            reasons: BTreeSet::from([LossReason::DrewFromEmptyLibrary]),
            card: None,
        }
    );
    assert!((5..=7).contains(&record.own_turns), "{record:?}");
}

/// Three opponents play on without the tested deck; its game is over all the same.
#[test]
fn a_game_ends_when_the_tested_deck_is_out() {
    let settings = settings(lands(9), [lands(60), lands(60), lands(60)]);
    let (record, played) = play_to_the_end(&settings, 1);
    assert_eq!(winner(&played), None, "the opponents are still at it");
    assert_eq!(
        record.ending,
        Ending::LostToOwnCards {
            turn: record.own_turns,
            reasons: BTreeSet::from([LossReason::DrewFromEmptyLibrary]),
            card: None,
        }
    );
    assert!(record.own_turns < TURN_LIMIT, "{record:?}");
    assert_eq!(record.own_turns, played.players[0].turns_taken);
}

#[test]
fn a_panic_is_a_crashed_game() {
    let settings = settings(lands(9), [lands(60)]);
    let unlucky = |number: u32| {
        play_watched(&settings, number, ACTION_CAP, &mut |_| {
            assert_ne!(number, 2, "no luck");
        })
    };
    let crashed = unlucky(2);
    let Ending::Crashed { message } = &crashed.ending else {
        panic!("game 2 crashes: {crashed:?}");
    };
    assert!(message.contains("no luck"), "{message}");
    assert_eq!(crashed.number, 2);
    let next = unlucky(3);
    assert!(matches!(next.ending, Ending::LostToOwnCards { .. }));
    assert_eq!(next, play(&settings, 3));
}

#[test]
fn a_game_without_an_end_is_a_stalled_game() {
    let settings = settings(lands(60), [lands(60)]);
    let record = play_watched(&settings, 1, 30, &mut |_| {});
    let Ending::Stalled { reason } = &record.ending else {
        panic!("30 actions are not a game: {record:?}");
    };
    assert!(reason.contains("30"), "{reason}");
    assert!(record.own_turns < TURN_LIMIT);
}

/// Another thread cancels the game after its first action, and the game waits for
/// that, so the test needs no clock.
#[test]
fn a_cancelled_game_goes_no_further_than_its_batch() {
    let settings = settings(lands(9), [lands(60)]);
    let table = &cards().table;
    let ordinary = table.play(&settings, 3, &AtomicBool::new(false));
    assert_eq!(ordinary, Some(play(&settings, 3)));

    let cancel = AtomicBool::new(false);
    let (begun, cancelled) = (Barrier::new(2), Barrier::new(2));
    let mut actions = 0;
    let game = std::thread::scope(|scope| {
        scope.spawn(|| {
            begun.wait();
            cancel.store(true, Ordering::Relaxed);
            cancelled.wait();
        });
        table.play_observed(&settings, 3, ACTION_CAP, &cancel, &mut |_| {
            actions += 1;
            if actions == 1 {
                begun.wait();
                cancelled.wait();
            }
        })
    });
    assert_eq!(game, None);
    assert!(actions <= ACTIONS_PER_BATCH, "{actions}");

    assert_eq!(table.play(&settings, 3, &cancel), None);
    assert_eq!(table.play(&settings, 3, &AtomicBool::new(false)), ordinary);
}

#[test]
fn a_file_without_cards_is_an_error() {
    let dir = tempfile::tempdir().expect("a folder");
    let missing = dir.path().join("card-data.json");
    let error = GameTable::open(&missing).err().expect("no such file");
    assert!(error.contains("card-data.json"), "{error}");
    std::fs::write(&missing, "not cards").expect("write the file");
    let error = GameTable::open(Path::new(&missing))
        .err()
        .expect("no cards");
    assert!(error.contains("card-data.json"), "{error}");
}

#[test]
fn a_run_with_a_legal_deck_can_start() {
    let mut settings = settings(legal(), [legal(), legal(), legal()]);
    settings.deck_list.scheduled_events = vec![event(3, "Wrath of God")];
    for games in [1, MAX_GAMES] {
        settings.games = games;
        assert_eq!(cards().table.check(&settings), Ok(()));
    }
}

#[test]
fn a_run_that_cannot_start_says_why() {
    let table = &cards().table;
    let problem = |change: fn(&mut RunSettings)| {
        let mut settings = settings(legal(), [legal()]);
        change(&mut settings);
        table.check(&settings).expect_err("a problem")
    };

    assert_eq!(problem(|s| s.games = 0), SettingsProblem::Games);
    assert_eq!(problem(|s| s.games = MAX_GAMES + 1), SettingsProblem::Games);
    assert_eq!(
        problem(|s| s.deck_list.ai_decks = vec![legal(); 3]),
        SettingsProblem::Opponents
    );
    assert_eq!(
        problem(|s| {
            s.deck_list.player.main_deck[7] = "Wrath of Gob".to_string();
            s.deck_list.player.main_deck[8] = "Wrath of Gob".to_string();
            s.deck_list.opponent.commander = vec!["Nobody".to_string()];
        }),
        SettingsProblem::UnknownCards {
            cards: vec!["Nobody".to_string(), "Wrath of Gob".to_string()]
        }
    );
    assert_eq!(
        problem(
            |s| s.deck_list.scheduled_events = vec![event(1, "Wrath of God"), event(2, "Plains")]
        ),
        SettingsProblem::UnplayableEvents {
            cards: vec!["Plains".to_string()]
        }
    );

    let short = problem(|s| s.deck_list.player.main_deck.truncate(98));
    let SettingsProblem::NotACommanderDeck { reason } = &short else {
        panic!("a deck of 99 cards is refused: {short:?}");
    };
    assert!(reason.contains("99"), "{reason}");
    let foreign = problem(|s| s.deck_list.opponent = lands(60));
    let SettingsProblem::NotACommanderDeck { reason } = &foreign else {
        panic!("an opponent without a commander is refused: {foreign:?}");
    };
    assert!(reason.contains("Opponent 1"), "{reason}");
}
