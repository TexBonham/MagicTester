//! One numbered game of the bot, and its recording for the replay viewer.
//!
//! The decks are made up and small, from the engine's committed card fixture. Only
//! the tests of [`GameTable::check`] need a deck that is legal in Commander.

// As in phase-ai: the proof that a `GameState` is `Send` exceeds the default of 128.
#![recursion_limit = "512"]

mod common;

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::OnceLock;

use common::{deck, lands, settings, Cards};
use engine::database::ComboTable;
use engine::game::deck_loading::PlayerDeckList;
use engine::game::game_object::GameObject;
use engine::game::replay::ReplayPlayer;
use engine::types::card_printing::{CardPrinting, DeckPrinting, DeckSection};
use engine::types::card_type::CoreType;
use engine::types::events::LossReason;
use engine::types::game_state::{GameState, StackEntry, WaitingFor};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::replay::{RecordedActionKind, ReplayLog};
use engine::types::scheduled_event::{EventAim, EventStage, EventTiming, ScheduledEventRequest};
use engine::types::zones::Zone;
use phase_ai::auto_play::AiActionResult;
use phase_ai::game_plan::{GamePlan, PlanRule, Until, Wanted};
use solo_bots::plan::PlanChoices;
use solo_bots::play::{GameTable, ACTION_CAP};
use solo_bots::report::{
    CardFate, DeckCards, Ending, Fate, GameRecord, RunSettings, SettingsProblem, MAX_GAMES,
    MAX_PLAN_RULES, TURN_LIMIT,
};

const HOUND: &str = "Isamaru, Hound of Konda";
const PROTECTION: &str = "Flare of Fortitude";
const CARDS: [&str; 9] = [
    HOUND,
    PROTECTION,
    "Savannah Lions",
    "Serra Angel",
    "Wrath of God",
    "Counterspell",
    "Plains",
    "Branchloft Pathway",
    "Boulderloft Pathway",
];

fn cards() -> &'static Cards {
    static TABLE: OnceLock<Cards> = OnceLock::new();
    TABLE.get_or_init(|| Cards::named(&CARDS))
}

/// Small creatures that win by attacking.
fn hounds() -> PlayerDeckList {
    PlayerDeckList {
        commander: vec![HOUND.to_string()],
        ..deck(&[(26, "Plains"), (22, "Savannah Lions"), (12, "Serra Angel")])
    }
}

/// Legal in Commander: basic lands are the one card that a deck may repeat.
fn legal() -> PlayerDeckList {
    PlayerDeckList {
        commander: vec![HOUND.to_string()],
        ..lands(99)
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

/// The game, and the state after each of its actions.
fn play_through(settings: &RunSettings, number: u32) -> (GameRecord, Vec<GameState>) {
    let mut states = Vec::new();
    let record = play_watched(settings, number, ACTION_CAP, &mut |done| {
        states.push(done.state.clone());
    });
    (record, states)
}

/// The game, and the state it ended with.
fn play_to_the_end(settings: &RunSettings, number: u32) -> (GameRecord, GameState) {
    let (record, mut states) = play_through(settings, number);
    (
        record,
        states.pop().expect("a game has at least one action"),
    )
}

fn replay(settings: &RunSettings, number: u32) -> ReplayLog {
    let recording = cards().table.record(settings, number);
    recording.expect("a recording").replay
}

fn viewer(log: ReplayLog, combos: &ComboTable) -> ReplayPlayer {
    ReplayPlayer::load(log, Some(&cards().database), combos).expect("the recording loads")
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
    let Ending::Won {
        turn,
        reasons,
        card: None,
    } = &record.ending
    else {
        panic!("the hounds win in time, and by no card's word: {record:?}");
    };
    assert_eq!(*turn, record.own_turns);
    assert!(!reasons.is_empty());
    assert_eq!(winner(&played), Some(Some(PlayerId(0))));

    let recording = cards().table.record(&settings, 3).expect("a recording");
    assert_eq!(recording.log.len(), recording.replay.actions.len());
    assert!(recording.log.iter().any(|entries| !entries.is_empty()));
    assert_eq!(recording.record, record);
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

/// How many Serra Angels a game played.
fn angels_played(record: &GameRecord) -> usize {
    let is_played =
        |fate: &CardFate| fate.card == "Serra Angel" && matches!(fate.fate, Fate::Played { .. });
    record.cards.iter().filter(|card| is_played(card)).count()
}

#[test]
fn the_tested_deck_follows_the_plan_of_the_settings_also_in_a_recording() {
    let without = settings(hounds(), [lands(99)]);
    let with = RunSettings {
        plan: GamePlan {
            rules: vec![PlanRule::SaveUntil {
                card: "Serra Angel".into(),
                until: Until::Turn { turn: TURN_LIMIT },
            }],
        },
        ..without.clone()
    };
    let numbers = 1..=4;
    let played = |settings: &RunSettings| -> usize {
        numbers
            .clone()
            .map(|number| angels_played(&play(settings, number)))
            .sum()
    };
    assert!(played(&without) > 0, "the deck plays them by itself");
    assert_eq!(played(&with), 0);

    let recording = cards().table.record(&with, 3).expect("a recording");
    assert_eq!(recording.record, play(&with, 3));
}

#[test]
fn a_plan_about_cards_that_the_deck_does_not_have_changes_no_game() {
    let without = settings(hounds(), [lands(99)]);
    let with = RunSettings {
        plan: GamePlan {
            rules: vec![
                PlanRule::FindFirst {
                    wanted: vec![Wanted::NewOfType {
                        subtype: "Shrine".into(),
                    }],
                },
                PlanRule::SaveUntil {
                    card: "Overwhelming Stampede".into(),
                    until: Until::ItWins,
                },
                PlanRule::UseEveryTurn {
                    card: "Door to Nothingness".into(),
                },
            ],
        },
        ..without.clone()
    };
    for number in 1..=3 {
        assert_eq!(play(&with, number), play(&without, number));
    }
}

/// Where the viewer jumps to for each turn of the game, the opponents' among them.
#[test]
fn a_recording_says_where_each_turn_begins() {
    let settings = settings(hounds(), [lands(99)]);
    let recording = cards().table.record(&settings, 3).expect("a recording");
    let (_, end) = play_to_the_end(&settings, 3);
    assert_eq!(recording.turn_starts.len(), end.turn_number as usize);
    let mut player = viewer(recording.replay, &ComboTable::default());
    for (turn, &start) in (1..).zip(&recording.turn_starts) {
        let state = player.seek(start).expect("plays back");
        assert_eq!(state.turn_number, turn);
        assert_ne!(state.phase, Phase::Untap, "the mulligans are over");
        let before = player.seek(start - 1).expect("plays back");
        assert!(
            before.turn_number < turn || before.phase == Phase::Untap,
            "turn {turn} begins no earlier than action {start}"
        );
    }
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
    let (_, end) = play_to_the_end(&settings, 3);
    let mut player = viewer(replay(&settings, 3), &ComboTable::default());
    let played = (0..=player.len()).find_map(|at| {
        let state = player.seek(at).expect("plays back");
        match state.scheduled_events[0].stage {
            EventStage::Played { turn, .. } => Some(turn),
            EventStage::Waiting { .. } | EventStage::Dealt { .. } => None,
        }
    });
    assert_eq!(played, Some(2));
    let last = player.len();
    assert_same_end(player.seek(last).expect("plays back"), &end);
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

/// The opponent answers the first spell that the deck casts once its second turn is over.
#[test]
fn a_counterspell_event_stops_a_spell_of_the_deck() {
    let mut settings = settings(hounds(), [lands(99)]);
    settings.deck_list.scheduled_events = vec![ScheduledEventRequest {
        timing: EventTiming::InResponse,
        ..event(2, "Counterspell")
    }];
    let (record, states) = play_through(&settings, 3);
    let end = states.last().expect("a game");
    let EventStage::Played {
        caster: PlayerId(1),
        answers: Some(spell),
        turn: 3..,
        ..
    } = end.scheduled_events[0].stage
    else {
        panic!("it answers a spell: {:?}", end.scheduled_events[0].stage);
    };
    let countered = &end.objects[&spell];
    assert_eq!(countered.owner, PlayerId(0));
    assert_eq!(countered.zone, Zone::Graveyard);
    let enters = |state: &GameState| state.battlefield.contains(&spell);
    assert!(
        !states.iter().any(enters),
        "{} never enters",
        countered.name
    );
    // For the deck it is a card that was played.
    let played = |card: &CardFate| {
        card.card == countered.name && matches!(card.fate, Fate::Played { turn: 3.. })
    };
    assert!(record.cards.iter().any(played), "{record:?}");
    assert_same_end(&watched_end(&settings, 3), end);
}

/// The bot plays to win fast, but it still keeps its protection for a day of need: it casts
/// none of it while the opponent does nothing, and the wipe finds it in hand.
#[test]
fn a_board_wipe_event_is_answered_with_the_protection_that_waited() {
    let mut guarded = hounds();
    for card in &mut guarded.main_deck {
        if card == "Serra Angel" {
            *card = PROTECTION.to_string();
        }
    }
    let mut settings = settings(guarded, [lands(99)]);
    settings.deck_list.scheduled_events = vec![event(5, "Wrath of God")];
    let on_the_stack = |state: &GameState, name: &str| {
        let named = |entry: &StackEntry| {
            let source = state.objects.get(&entry.source_id);
            source.is_some_and(|source| source.name == name)
        };
        state.stack.iter().any(named)
    };
    let mut answered = 0;
    for number in 1..=8 {
        let (_, states) = play_through(&settings, number);
        let casts: Vec<_> = states
            .iter()
            .filter(|state| on_the_stack(state, PROTECTION))
            .collect();
        assert!(
            casts
                .iter()
                .all(|state| on_the_stack(state, "Wrath of God")),
            "game {number}: cast for nothing"
        );
        answered += u32::from(!casts.is_empty());
    }
    assert!(answered >= 4, "answered in {answered} of 8 games");
}

/// With three opponents an event still comes once, after the deck's own turns.
#[test]
fn one_of_three_opponents_plays_an_event() {
    let mut settings = settings(hounds(), [lands(60), lands(60), lands(60)]);
    settings.deck_list.scheduled_events = vec![event(3, "Wrath of God")];
    let (record, states) = play_through(&settings, 2);
    let is_played =
        |state: &GameState| matches!(state.scheduled_events[0].stage, EventStage::Played { .. });
    let creatures = |state: &GameState| {
        let is_creature = |id| {
            state.objects[id]
                .card_types
                .core_types
                .contains(&CoreType::Creature)
        };
        state
            .battlefield
            .iter()
            .filter(|id| is_creature(id))
            .count()
    };
    let when = states.iter().position(is_played).expect("it is played");
    assert_eq!(states[when].players[0].turns_taken, 3);
    assert_ne!(states[when].active_player, PlayerId(0));
    assert!(
        creatures(&states[when - 1]) > 0,
        "it has something to destroy"
    );
    let resolved = states[when..].iter().find(|state| state.stack.is_empty());
    assert_eq!(resolved.map(creatures), Some(0));
    let end = states.last().expect("a game");
    let is_wrath = |object: &GameObject| object.name == "Wrath of God";
    assert_eq!(
        end.objects
            .iter()
            .filter(|(_, object)| is_wrath(object))
            .count(),
        1
    );
    assert!(record.own_turns > 3, "the game goes on: {record:?}");
    assert_same_end(&watched_end(&settings, 2), end);
}

/// The turn after its twentieth belongs to it, and the deck's next one doesn't. The
/// opponent runs out of cards: 7 in hand, and one for each of its turns but the first
/// if it starts.
#[test]
fn the_twentieth_turn_lasts_until_the_next_own_one() {
    for number in [1, 2, 3, 4] {
        let after = settings(lands(60), [lands(26)]);
        let (record, played) = play_to_the_end(&after, number);
        assert_eq!(played.active_player, PlayerId(1), "game {number}");
        assert_eq!(
            record.ending,
            Ending::Won {
                turn: TURN_LIMIT,
                reasons: BTreeSet::from([LossReason::DrewFromEmptyLibrary]),
                card: None,
            }
        );
        let too_late = settings(lands(60), [lands(27)]);
        assert_eq!(play(&too_late, number).ending, Ending::TurnLimit);
    }
}

#[test]
fn a_recording_with_three_opponents_plays_back_to_the_same_end() {
    let settings = settings(hounds(), [lands(60), lands(60), lands(60)]);
    let (record, played) = play_to_the_end(&settings, 2);
    assert!(matches!(record.ending, Ending::Won { .. }), "{record:?}");
    assert_same_end(&watched_end(&settings, 2), &played);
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
fn a_cancelled_game_goes_no_further() {
    let settings = settings(lands(9), [lands(60)]);
    let table = &cards().table;
    let ordinary = table.play(&settings, 3, &AtomicBool::new(false));
    assert_eq!(ordinary, Some(play(&settings, 3)));

    let cancel = AtomicBool::new(false);
    let (begin, begun) = channel();
    let (answer, cancelled) = channel();
    let mut actions = 0;
    let game = std::thread::scope(|scope| {
        let cancel = &cancel;
        scope.spawn(move || {
            // An error is a game that ended before its first action.
            if begun.recv().is_ok() {
                cancel.store(true, Ordering::Relaxed);
                answer.send(()).expect("the game waits for it");
            }
        });
        let actions = &mut actions;
        table.play_observed(&settings, 3, ACTION_CAP, cancel, &mut move |_| {
            *actions += 1;
            if *actions == 1 {
                begin.send(()).expect("the other thread waits for it");
                cancelled.recv().expect("the other thread cancels");
            }
        })
    });
    assert_eq!(game, None);
    assert_eq!(actions, 1);

    assert_eq!(table.play(&settings, 3, &cancel), None);
    assert_eq!(table.play(&settings, 3, &AtomicBool::new(false)), ordinary);
}

#[test]
fn a_deck_is_known_by_the_names_of_its_front_faces() {
    let names = |names: &[&str]| names.iter().map(|name| name.to_string()).collect();
    let player = PlayerDeckList {
        commander: names(&["isamaru, hound of konda"]),
        main_deck: names(&[
            "Plains",
            "Boulderloft Pathway",
            "Branchloft Pathway // Boulderloft Pathway",
            "Plains",
            "Branchloft Pathway",
            "Not a card",
        ]),
        companion: names(&["Serra Angel"]),
        ..Default::default()
    };
    assert_eq!(
        cards().table.deck_cards(&settings(player, [lands(60)])),
        DeckCards {
            commanders: names(&[HOUND]),
            cards: names(&[
                "Branchloft Pathway",
                "Branchloft Pathway",
                "Branchloft Pathway",
                HOUND,
                "Not a card",
                "Plains",
                "Plains",
                "Serra Angel",
            ]),
        }
    );
}

/// A rule of a game plan names a card as the bot sees it, and a type as the card has it.
#[test]
fn a_plan_is_chosen_from_the_cards_of_the_deck() {
    let names =
        |cards: &[&str]| -> Vec<String> { cards.iter().map(|name| name.to_string()).collect() };
    let player = PlayerDeckList {
        commander: names(&[HOUND]),
        main_deck: names(&["Plains", "Plains", "Boulderloft Pathway", "Not a card"]),
        companion: names(&["Serra Angel"]),
        ..Default::default()
    };
    let find = |wanted: Vec<Wanted>| PlanRule::FindFirst { wanted };
    let card = |name: &str| Wanted::Card {
        name: name.to_string(),
    };
    let new_of_type = |subtype: &str| Wanted::NewOfType {
        subtype: subtype.to_string(),
    };
    let plan = GamePlan {
        rules: vec![
            // By the name of its back face no rule would ever meet it.
            find(vec![card("Boulderloft Pathway"), card(HOUND)]),
            find(vec![
                new_of_type("Shrine"),
                card("Greed"),
                new_of_type("Dog"),
            ]),
            PlanRule::PlayEarly {
                card: "Serra Angel".to_string(),
            },
            PlanRule::StopAtLife {
                card: "Greed".to_string(),
                life: 10,
            },
        ],
    };
    assert_eq!(
        cards().table.plan_choices(&player, &plan),
        PlanChoices {
            cards: names(&[
                "Branchloft Pathway",
                HOUND,
                "Not a card",
                "Plains",
                "Serra Angel",
            ]),
            subtypes: names(&["Angel", "Dog", "Plains"]),
            missing: vec![
                names(&["Boulderloft Pathway"]),
                names(&["Greed", "Shrine"]),
                names(&[]),
                names(&["Greed"]),
            ],
        }
    );
    let list = names(&[
        "Boulderloft Pathway",
        "Not a card",
        "Plains",
        "Branchloft Pathway",
    ]);
    let entries: Vec<(String, u32)> = cards()
        .table
        .front_faces(&list)
        .into_iter()
        .map(|entry| (entry.card.name, entry.count))
        .collect();
    let expected = [("Branchloft Pathway", 2), ("Plains", 1)];
    assert_eq!(
        entries,
        expected.map(|(name, count)| (name.to_string(), count))
    );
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

fn long_plan(rules: usize) -> GamePlan {
    let rule = PlanRule::PlayEarly {
        card: HOUND.to_string(),
    };
    GamePlan {
        rules: vec![rule; rules],
    }
}

#[test]
fn a_run_with_a_legal_deck_can_start() {
    let mut settings = settings(legal(), [legal(), legal(), legal()]);
    settings.deck_list.scheduled_events = vec![event(3, "Wrath of God")];
    settings.plan = long_plan(MAX_PLAN_RULES);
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
        problem(|s| s.plan = long_plan(MAX_PLAN_RULES + 1)),
        SettingsProblem::PlanRules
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
    let too_many = problem(|s| {
        let printing = DeckPrinting {
            section: DeckSection::MainDeck,
            name: "Plains".to_string(),
            count: 1,
            printing: CardPrinting {
                set_code: "M21".to_string(),
                collector_number: "1".to_string(),
                automatic_art_catalog_version: None,
                finish: None,
            },
        };
        s.deck_list.opponent.printings = vec![printing; 10_000];
    });
    let SettingsProblem::NotACommanderDeck { reason } = &too_many else {
        panic!("a list of printings has its limit: {too_many:?}");
    };
    assert!(reason.starts_with("Opponent 1: printings"), "{reason}");
    let foreign = problem(|s| s.deck_list.opponent = lands(60));
    let SettingsProblem::NotACommanderDeck { reason } = &foreign else {
        panic!("an opponent without a commander is refused: {foreign:?}");
    };
    assert!(reason.contains("Opponent 1"), "{reason}");
}
