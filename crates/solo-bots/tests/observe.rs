//! What is recorded of a game: turns, damage, the fate of each card and the card that
//! decided it.
//!
//! Whole games of the bot where the numbers follow from the deck, and otherwise a turn
//! driven by hand, watched by the same observer.

// As in phase-ai: the proof that a `GameState` is `Send` exceeds the default of 128.
#![recursion_limit = "512"]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::AtomicBool;
use std::sync::OnceLock;

use common::{deck, lands, settings, Cards};
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::events::{GameEvent, LossReason};
use engine::types::game_state::{CastPaymentMode, GameState, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::replay::RecordedActionKind;
use engine::types::zones::Zone;
use phase_ai::auto_play::AiActionResult;
use solo_bots::observe::GameObserver;
use solo_bots::play::ACTION_CAP;
use solo_bots::report::{
    CardFate, CardKind, Ending, Fate, GameRecord, LandDrop, RunSettings, StuckReason, TurnRecord,
    TURN_LIMIT,
};

const CARDS: [&str; 20] = [
    "Plains",
    "Island",
    "Branchloft Pathway",
    "Boulderloft Pathway",
    "Savannah Lions",
    "Grizzly Bears",
    "Raise the Alarm",
    "Counterspell",
    "Swords to Plowshares",
    "Day of Judgment",
    "Pacifism",
    "Cloudshift",
    "Lightning Bolt",
    "Cryptic Command",
    "Maze's End",
    "Sol Ring",
    "Azorius Guildgate",
    "Boros Guildgate",
    "Selesnya Guildgate",
    "Colossal Dreadmaw",
];

fn cards() -> &'static Cards {
    static TABLE: OnceLock<Cards> = OnceLock::new();
    TABLE.get_or_init(|| Cards::named(&CARDS))
}

/// The record of a whole game, and each state it went through.
fn play(settings: &RunSettings, number: u32) -> (GameRecord, Vec<GameState>) {
    let mut states = Vec::new();
    let record = cards()
        .table
        .play_observed(
            settings,
            number,
            ACTION_CAP,
            &AtomicBool::new(false),
            &mut |done| states.push(done.state.clone()),
        )
        .expect("nobody cancels it");
    (record, states)
}

fn fates<'a>(record: &'a GameRecord, card: &str) -> Vec<&'a CardFate> {
    record
        .cards
        .iter()
        .filter(|fate| fate.card == card)
        .collect()
}

/// A turn of P0 driven by hand, from the first main phase on.
struct Turn {
    runner: GameRunner,
    observer: GameObserver,
}

impl Turn {
    /// P0 has the given basic lands and cards; both players have cards to draw.
    fn with(
        lands: &[ManaColor],
        hand: &[&str],
        battlefield: &[(PlayerId, &str)],
    ) -> (Self, Vec<ObjectId>) {
        let database = &cards().database;
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        for player in [P0, P1] {
            scenario.with_library_top(player, &["A card"; 5]);
        }
        for &color in lands {
            scenario.add_basic_land(P0, color);
        }
        for &(player, name) in battlefield {
            scenario.add_real_card(player, name, Zone::Battlefield, database);
        }
        let hand = hand
            .iter()
            .map(|name| scenario.add_real_card(P0, name, Zone::Hand, database))
            .collect();
        (Self::of(scenario), hand)
    }

    fn of(scenario: GameScenario) -> Self {
        let mut runner = scenario.build();
        let state = runner.state_mut();
        state.players[0].turns_taken = 1;
        // Some lands were set up tapped, as they would enter.
        for (_, object) in state.objects.iter_mut() {
            object.tapped = false;
        }
        let observer = GameObserver::new(runner.state());
        Self { runner, observer }
    }

    fn act(&mut self, action: GameAction) {
        let actor = self.runner.state().waiting_for.acting_player();
        let result = self.runner.act(action.clone()).expect("a legal action");
        self.note(actor.expect("someone acts"), action, result.events);
    }

    /// The events as if `action` had caused them.
    fn note(&mut self, actor: PlayerId, action: GameAction, events: Vec<GameEvent>) {
        self.observer.note(AiActionResult {
            actor,
            action,
            kind: RecordedActionKind::Submitted,
            state: self.runner.state().clone(),
            events,
            log_entries: Vec::new(),
        });
    }

    /// Does nothing more until `done`.
    fn idle_until(&mut self, done: impl Fn(&GameState) -> bool) {
        for _ in 0..60 {
            if done(self.runner.state()) {
                return;
            }
            let idle = match &self.runner.state().waiting_for {
                WaitingFor::Priority { .. } => GameAction::PassPriority,
                WaitingFor::DeclareAttackers { .. } => GameAction::DeclareAttackers {
                    attacks: Vec::new(),
                    bands: Vec::new(),
                },
                WaitingFor::DeclareBlockers { .. } => GameAction::DeclareBlockers {
                    assignments: Vec::new(),
                },
                waiting => panic!("nothing to choose here: {waiting:?}"),
            };
            self.act(idle);
        }
        panic!("it never comes to that");
    }

    /// The record if the game ended in the opponent's next turn.
    fn over(mut self) -> GameRecord {
        self.idle_until(|state| state.active_player == P1);
        self.observer.finish(1, Ending::TurnLimit)
    }
}

/// Why `card` stayed in P0's hand for one turn.
fn why_kept(lands: &[ManaColor], card: &str, battlefield: &[(PlayerId, &str)]) -> StuckReason {
    let (turn, _) = Turn::with(lands, &[card], battlefield);
    let record = turn.over();
    match record.cards.as_slice() {
        [CardFate {
            fate: Fate::Stuck { why, turns: 1 },
            seen_on: 0,
            ..
        }] => *why,
        cards => panic!("{card} stays in hand for one turn: {cards:?}"),
    }
}

#[test]
fn the_opening_hand_counts_as_seen() {
    let keeps = settings(deck(&[(26, "Plains"), (34, "Savannah Lions")]), [lands(99)]);
    let (record, _) = play(&keeps, 3);
    let opening = record.cards.iter().filter(|card| card.seen_on == 0).count();
    assert_eq!(opening, 7);

    // A hand of lands only goes back, as often as the bot likes.
    let mulligans = settings(lands(60), [lands(60)]);
    let (record, states) = play(&mulligans, 1);
    let first_hand = states
        .iter()
        .find(|state| state.phase != Phase::Untap)
        .map(|state| {
            state.players[0]
                .hand
                .iter()
                .copied()
                .collect::<BTreeSet<_>>()
        })
        .expect("the game begins");
    let ever: BTreeSet<ObjectId> = states
        .iter()
        .filter(|state| state.turn_number > 1 || state.phase != Phase::Untap)
        .flat_map(|state| state.players[0].hand.iter().copied())
        .collect();
    assert_eq!(record.cards.len(), ever.len(), "one entry for each copy");
    let drawn = first_hand.len() - record.cards.iter().filter(|card| card.seen_on == 0).count();
    // Whoever begins a game of two doesn't draw in the first turn.
    assert_eq!(drawn, 0);
    assert!(
        first_hand.len() < 7,
        "the bot takes a mulligan: {first_hand:?}"
    );
}

/// The lions need white mana, which is on the back of the card.
#[test]
fn a_two_faced_card_is_one_card() {
    let settings = settings(
        deck(&[(26, "Branchloft Pathway"), (34, "Savannah Lions")]),
        [lands(99)],
    );
    let (record, states) = play(&settings, 1);
    let end = states.last().expect("a game");
    assert!(
        end.battlefield
            .iter()
            .any(|id| end.objects[id].name == "Boulderloft Pathway"),
        "the bot turns one over"
    );
    assert!(fates(&record, "Boulderloft Pathway").is_empty());
    let pathways = fates(&record, "Branchloft Pathway");
    assert!(pathways.iter().all(|card| card.kind == CardKind::Land));
    assert!(pathways
        .iter()
        .any(|card| matches!(card.fate, Fate::Played { .. })));
}

#[test]
fn a_counterspell_without_a_spell_to_answer() {
    let islands = [ManaColor::Blue; 2];
    let white = [ManaColor::White; 4];
    let mine = [(P0, "Grizzly Bears")];
    for (lands, card, battlefield) in [
        (&islands[..], "Counterspell", &[][..]),
        // Without the mana for it, too: it had nothing to do in either case.
        (&[], "Counterspell", &[]),
        (&white, "Swords to Plowshares", &[]),
        (&white, "Swords to Plowshares", &mine),
        (&white, "Day of Judgment", &mine),
        (&white, "Pacifism", &mine),
    ] {
        assert_eq!(
            why_kept(lands, card, battlefield),
            StuckReason::NothingToAnswer,
            "{card} with {battlefield:?}"
        );
    }
}

/// The bot against someone who only plays lands, over a whole game.
#[test]
fn answers_wait_for_something_to_answer() {
    let settings = settings(
        deck(&[
            (16, "Plains"),
            (14, "Island"),
            (10, "Counterspell"),
            (10, "Swords to Plowshares"),
            (10, "Savannah Lions"),
        ]),
        [lands(99)],
    );
    let (record, _) = play(&settings, 2);
    let mut stuck = 0;
    for name in ["Counterspell", "Swords to Plowshares"] {
        for card in fates(&record, name) {
            assert_eq!(card.kind, CardKind::Spell);
            match card.fate {
                Fate::Stuck { why, .. } => {
                    assert_eq!(why, StuckReason::NothingToAnswer, "{card:?}");
                    stuck += 1;
                }
                Fate::Other => {}
                Fate::Played { .. } => panic!("there is nothing to answer: {card:?}"),
            }
        }
    }
    assert!(stuck >= 2, "{record:?}");
}

#[test]
fn a_spell_that_was_never_affordable() {
    let green = [ManaColor::Green; 5];
    let white = [ManaColor::White; 8];
    for (lands, card) in [
        (&green[..1], "Grizzly Bears"),
        (&green[..], "Colossal Dreadmaw"),
        // Enough mana, but none of it green.
        (&white[..], "Colossal Dreadmaw"),
    ] {
        assert_eq!(
            why_kept(lands, card, &[]),
            StuckReason::TooExpensive,
            "{card}"
        );
    }
}

#[test]
fn a_castable_card_the_bot_kept() {
    use ManaColor::{Blue, Green, Red, White};
    let theirs = [(P1, "Grizzly Bears")];
    let mine = [(P0, "Grizzly Bears")];
    for (lands, card, battlefield) in [
        (&[Green, Green][..], "Grizzly Bears", &[][..]),
        // The opponent is a target for this one.
        (&[Red], "Lightning Bolt", &[]),
        (&[White], "Swords to Plowshares", &theirs),
        (&[White; 4], "Day of Judgment", &theirs),
        (&[White; 2], "Pacifism", &theirs),
        // It is meant for the player's own creature.
        (&[White], "Cloudshift", &mine),
        // One of its modes draws a card.
        (&[Blue; 4], "Cryptic Command", &[]),
    ] {
        assert_eq!(
            why_kept(lands, card, battlefield),
            StuckReason::HeldByBot,
            "{card} with {battlefield:?}"
        );
    }
}

#[test]
fn a_card_that_lacks_something_else() {
    // No creature to save.
    assert_eq!(
        why_kept(&[ManaColor::White], "Cloudshift", &[]),
        StuckReason::NotPlayable
    );

    let (mut turn, hand) = Turn::with(&[], &["Plains", "Island"], &[]);
    let card_id = turn.runner.state().objects[&hand[0]].card_id;
    turn.act(GameAction::PlayLand {
        object_id: hand[0],
        card_id,
    });
    let record = turn.over();
    assert_eq!(fates(&record, "Plains")[0].fate, Fate::Played { turn: 1 });
    assert_eq!(
        fates(&record, "Island")[0].fate,
        Fate::Stuck {
            why: StuckReason::NotPlayable,
            turns: 1
        },
        "a second land in the turn is not too expensive"
    );
}

#[test]
fn a_card_drawn_in_the_last_turn_is_not_stuck() {
    let (mut turn, _) = Turn::with(&[ManaColor::Green], &["Grizzly Bears"], &[]);
    turn.idle_until(|state| state.active_player == P1);
    turn.idle_until(|state| state.active_player == P0 && state.phase == Phase::PostCombatMain);
    let record = turn.over();
    assert_eq!(record.own_turns, 2);
    assert_eq!(
        fates(&record, "Grizzly Bears")[0].fate,
        Fate::Stuck {
            why: StuckReason::TooExpensive,
            turns: 2
        }
    );
    let [drawn] = fates(&record, "A card")[..] else {
        panic!("one card is drawn in the second turn: {record:?}");
    };
    assert_eq!((drawn.seen_on, &drawn.fate), (2, &Fate::Other));
}

/// Its last turn is over with the action that begins one more, which is no longer
/// looked at. That can be the very next turn, if it has an extra one.
#[test]
fn the_last_turn_counts_when_the_limit_ends_the_game() {
    let (turn, _) = Turn::with(&[ManaColor::Green], &["Grizzly Bears"], &[]);
    let record = turn.observer.finish(1, Ending::TurnLimit);
    assert_eq!(record.turns.len(), 1);
    let (turn, _) = Turn::with(&[ManaColor::Green], &["Grizzly Bears"], &[]);
    let won = Ending::Won {
        turn: 1,
        reasons: BTreeSet::from([LossReason::LifeTotal]),
        card: None,
    };
    assert!(turn.observer.finish(1, won).turns.is_empty());
}

#[test]
fn a_land_drop() {
    let drop = |record: &GameRecord| match record.turns.as_slice() {
        [turn] => turn.land,
        turns => panic!("one own turn: {turns:?}"),
    };
    let (mut turn, hand) = Turn::with(&[], &["Plains", "Island"], &[]);
    let card_id = turn.runner.state().objects[&hand[1]].card_id;
    turn.act(GameAction::PlayLand {
        object_id: hand[1],
        card_id,
    });
    assert_eq!(drop(&turn.over()), LandDrop::Played);

    let (turn, _) = Turn::with(&[], &["Grizzly Bears"], &[]);
    assert_eq!(drop(&turn.over()), LandDrop::NoLandInHand);

    let (turn, _) = Turn::with(&[], &["Grizzly Bears", "Branchloft Pathway"], &[]);
    assert_eq!(drop(&turn.over()), LandDrop::LandKept);
}

#[test]
fn unused_mana_is_what_the_untapped_sources_could_make() {
    let (mut turn, _) = Turn::with(
        &[ManaColor::White; 3],
        &[],
        &[(P0, "Sol Ring"), (P1, "Sol Ring")],
    );
    let state = turn.runner.state_mut();
    let land = *state
        .battlefield
        .iter()
        .find(|id| state.objects[id].name == "Plains")
        .expect("a land");
    state.objects.get_mut(&land).expect("a land").tapped = true;
    assert_eq!(
        turn.over().turns,
        [TurnRecord {
            land: LandDrop::NoLandInHand,
            mana_unused: 4
        }]
    );

    // Once for each own turn: all of a land deck's lands stay untapped.
    let (record, _) = play(&settings(lands(60), [lands(60)]), 1);
    assert_eq!(record.turns.len(), TURN_LIMIT as usize);
    let mut in_play = 0;
    for turn in &record.turns {
        in_play += u32::from(turn.land == LandDrop::Played);
        assert_eq!(turn.mana_unused, in_play);
    }
}

/// The turn in which the game is won doesn't come to its end.
#[test]
fn only_whole_turns_are_recorded() {
    let settings = settings(deck(&[(26, "Plains"), (34, "Savannah Lions")]), [lands(99)]);
    let (record, states) = play(&settings, 1);
    let Ending::Won {
        turn, card: None, ..
    } = record.ending
    else {
        panic!("the lions win by attacking: {record:?}");
    };
    assert_eq!(states.last().expect("a game").active_player, P0);
    assert_eq!(record.turns.len() as u32, turn - 1);
}

#[test]
fn damage_is_counted_by_card_and_only_to_opponents() {
    let settings = settings(
        deck(&[
            (26, "Plains"),
            (17, "Savannah Lions"),
            (17, "Raise the Alarm"),
        ]),
        [lands(99)],
    );
    let (record, states) = play(&settings, 1);
    let life = states.last().expect("a game").players[1].life;
    assert_eq!(
        record.damage.values().sum::<u32>() as i32,
        40 - life,
        "{:?}",
        record.damage
    );
    // The tokens go by their own name.
    assert_eq!(
        record.damage.keys().collect::<Vec<_>>(),
        ["Savannah Lions", "Soldier"]
    );

    let (mut turn, _) = Turn::with(&[], &[], &[(P0, "Grizzly Bears"), (P1, "Savannah Lions")]);
    let state = turn.runner.state();
    let named = |name: &str| {
        *state
            .battlefield
            .iter()
            .find(|id| state.objects[id].name == name)
            .expect("it is there")
    };
    let (mine, theirs) = (named("Grizzly Bears"), named("Savannah Lions"));
    let damage = |source_id, target, amount| GameEvent::DamageDealt {
        source_id,
        target,
        amount,
        is_combat: false,
        excess: 0,
        source_incarnation: None,
        target_incarnation: None,
    };
    turn.note(
        P0,
        GameAction::PassPriority,
        vec![
            damage(mine, TargetRef::Player(P1), 2),
            damage(mine, TargetRef::Player(P1), 3),
            damage(mine, TargetRef::Player(P0), 7),
            damage(mine, TargetRef::Object(theirs), 7),
            damage(theirs, TargetRef::Player(P0), 7),
            damage(theirs, TargetRef::Player(P1), 7),
        ],
    );
    assert_eq!(
        turn.over().damage,
        BTreeMap::from([("Grizzly Bears".to_string(), 5)])
    );
}

#[test]
fn mazes_end_is_named_as_the_deciding_card() {
    let database = &cards().database;
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for _ in 0..3 {
        scenario.add_basic_land(P0, ManaColor::Blue);
    }
    let maze = scenario.add_real_card(P0, "Maze's End", Zone::Battlefield, database);
    for gate in ["Azorius Guildgate", "Boros Guildgate"] {
        scenario.add_real_card(P0, gate, Zone::Battlefield, database);
    }
    for gate in ["1st", "2nd", "3rd", "4th", "5th", "6th", "7th"] {
        scenario
            .add_land(P0, &format!("{gate} Gate"))
            .with_subtypes(vec!["Gate"]);
    }
    let tenth = scenario.add_real_card(P0, "Selesnya Guildgate", Zone::Library, database);
    let mut turn = Turn::of(scenario);
    turn.act(GameAction::ActivateAbility {
        source_id: maze,
        ability_index: 1,
        payment_mode: CastPaymentMode::Auto,
    });
    // Its own return to the hand is a part of the cost.
    turn.act(GameAction::SelectCards { cards: vec![maze] });
    turn.idle_until(|state| matches!(state.waiting_for, WaitingFor::SearchChoice { .. }));
    turn.act(GameAction::SelectCards { cards: vec![tenth] });
    assert_eq!(
        turn.observer.ending(),
        Some(Ending::Won {
            turn: 1,
            reasons: BTreeSet::from([LossReason::OpponentWon]),
            card: Some("Maze's End".to_string()),
        })
    );
}
