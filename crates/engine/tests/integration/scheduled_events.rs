//! Scheduled events: after a turn the player picked, an opponent is dealt a real card and
//! exactly its cost in mana (`engine::game::scheduled_events`). A practice tool, not a rule.

use std::borrow::Cow;

use engine::ai_support::ai_decision_state;
use engine::database::{CardDatabase, ComboTable};
use engine::game::deck_loading::{load_and_hydrate_decks, resolve_deck_list, DeckList};
use engine::game::derived_views::{
    derive_filtered_views, derive_views, EventStatus, ScheduledEventView, ScheduledEventsView,
};
use engine::game::filter_state_for_viewer;
use engine::game::game_object::{PhaseOutCause, PhaseStatus};
use engine::game::scenario::{CardBuilder, GameRunner, GameScenario};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::game::scheduled_events::{
    check_event_card, event_of, mode_reach, resolve_events, unplayable_event_cards, EventCardCheck,
    Reach,
};
use engine::types::ability::TargetRef;
use engine::types::actions::{AlternativeCastDecision, GameAction, ResolveAllScope};
use engine::types::format::FormatConfig;
use engine::types::game_state::{
    AutoPassRequest, CastPaymentMode, GameState, StackEntryKind, WaitingFor,
};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::scheduled_event::{
    EventAim, EventFace, EventStage, EventTiming, ScheduledEventRequest,
};
use engine::types::zones::Zone;

use super::support::{restore, save, shared_card_db};

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);

const NEVER_TRIED: EventStage = EventStage::Waiting {
    last_tried_turn: None,
};

fn db() -> &'static CardDatabase {
    shared_card_db().expect("the committed card fixture is present")
}

fn event(after_turn: u32, card: &str, aim: EventAim) -> ScheduledEventRequest {
    ScheduledEventRequest {
        after_turn,
        card: card.to_string(),
        aim,
        timing: EventTiming::OwnTurn,
    }
}

/// An event that answers a spell of the player's: their commander, or the next one.
fn answer(after_turn: u32, card: &str, aim: EventAim) -> ScheduledEventRequest {
    ScheduledEventRequest {
        timing: EventTiming::InResponse,
        ..event(after_turn, card, aim)
    }
}

/// `P0`'s first turn, in its main phase, with a library for the turns a test plays.
fn table(players: u8) -> GameScenario {
    let mut scenario = GameScenario::new_with_format(FormatConfig::commander(), players, 42);
    scenario.at_phase(Phase::PreCombatMain);
    for player in 0..players {
        scenario.with_library_top(PlayerId(player), &["Filler"; 12]);
    }
    scenario
}

fn start(scenario: GameScenario, events: &[ScheduledEventRequest]) -> GameRunner {
    let mut runner = scenario.build();
    let state = runner.state_mut();
    state.players[0].turns_taken = 1;
    state.scheduled_events = resolve_events(db(), events).into_iter().collect();
    assert_eq!(state.scheduled_events.len(), events.len());
    assert!(!state.debug_mode, "events don't need the debug mode");
    runner
}

/// Everyone passes and nobody attacks until `done`; a commander that dies goes home.
fn pass_until(runner: &mut GameRunner, done: impl Fn(&GameState) -> bool) {
    for _ in 0..400 {
        if done(runner.state()) {
            return;
        }
        let action = match &runner.state().waiting_for {
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::DeclareAttackers { .. } => GameAction::DeclareAttackers {
                attacks: Vec::new(),
                bands: Vec::new(),
            },
            WaitingFor::CommanderZoneChoice { .. } => {
                GameAction::DecideOptionalEffect { accept: true }
            }
            other => panic!("unexpected prompt {other:?}"),
        };
        runner.act(action).expect("the default answer is legal");
    }
    panic!("never got there: {:?}", runner.state().waiting_for);
}

/// Play on to the next time `player` can act in its own first main phase.
fn to_main_phase_of(runner: &mut GameRunner, player: PlayerId) {
    if runner.state().active_player == player {
        pass_until(runner, |state| state.active_player != player);
    }
    pass_until(runner, |state| {
        state.active_player == player
            && state.phase == Phase::PreCombatMain
            && state.waiting_for == WaitingFor::Priority { player }
    });
}

fn stage(runner: &GameRunner, index: usize) -> EventStage {
    runner.state().scheduled_events[index].stage.clone()
}

/// The dealt event at `index`: its caster, card and how to cast it.
fn dealt(runner: &GameRunner, index: usize) -> (PlayerId, ObjectId, AlternativeCastDecision, u32) {
    match stage(runner, index) {
        EventStage::Dealt {
            caster,
            card,
            cast,
            x,
            ..
        } => (caster, card, cast, x),
        other => panic!("event {index} is not dealt: {other:?}"),
    }
}

fn dealt_face(runner: &GameRunner, index: usize) -> EventFace {
    match stage(runner, index) {
        EventStage::Dealt { face, .. } => face,
        other => panic!("event {index} is not dealt: {other:?}"),
    }
}

fn tried_this_turn(runner: &GameRunner) -> EventStage {
    EventStage::Waiting {
        last_tried_turn: Some(runner.state().turn_number),
    }
}

fn holds(state: &GameState, player: PlayerId, card: &str) -> bool {
    state.players[player.0 as usize]
        .hand
        .iter()
        .any(|id| state.objects[id].name == card)
}

fn pool(state: &GameState, player: PlayerId) -> Vec<ManaType> {
    let mut colors: Vec<_> = state.players[player.0 as usize]
        .mana_pool
        .units()
        .map(|unit| unit.color)
        .collect();
    colors.sort_unstable();
    colors
}

/// `count` of each listed type, in the order `pool` reports.
fn mana(parts: &[(ManaType, usize)]) -> Vec<ManaType> {
    let mut colors: Vec<_> = parts
        .iter()
        .flat_map(|&(color, count)| std::iter::repeat_n(color, count))
        .collect();
    colors.sort_unstable();
    colors
}

fn add_mana(runner: &mut GameRunner, player: PlayerId, color: ManaType) {
    runner
        .state_mut()
        .add_mana_to_pool(player, ManaUnit::new(color, ObjectId(0), false, Vec::new()))
        .expect("the player is in the game");
}

fn announce(runner: &mut GameRunner, card: ObjectId) {
    let card_id = runner.state().objects[&card].card_id;
    runner
        .act(GameAction::CastSpell {
            object_id: card,
            card_id,
            targets: Vec::new(),
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("the dealt card can be cast with the dealt mana");
}

#[test]
fn after_turn_counts_the_players_own_turns() {
    let mut runner = start(table(2), &[event(2, "Wrath of God", EventAim::BestTarget)]);

    to_main_phase_of(&mut runner, P1);
    assert_eq!(runner.state().players[0].turns_taken, 1);
    assert_eq!(stage(&runner, 0), NEVER_TRIED);
    assert!(!holds(runner.state(), P1, "Wrath of God"));
    assert!(pool(runner.state(), P1).is_empty());

    to_main_phase_of(&mut runner, P0);
    assert_eq!(runner.state().players[0].turns_taken, 2);
    assert_eq!(stage(&runner, 0), NEVER_TRIED, "the turn is not over yet");

    to_main_phase_of(&mut runner, P1);
    let (caster, card, cast, _) = dealt(&runner, 0);
    assert_eq!(caster, P1);
    assert_eq!(cast, AlternativeCastDecision::Normal);
    let state = runner.state();
    assert_eq!(state.objects[&card].name, "Wrath of God");
    assert_eq!(state.objects[&card].owner, P1);
    assert!(state.players[1].hand.contains(&card));
    assert_eq!(
        pool(state, P1),
        mana(&[(ManaType::White, 2), (ManaType::Colorless, 2)])
    );
    assert_eq!(event_of(state, card), Some(&state.scheduled_events[0]));
}

#[test]
fn the_mana_follows_the_real_cost() {
    let deal = |card: &str, aim: EventAim| {
        let mut scenario = table(2);
        scenario.add_real_card(P0, "Thalia, Guardian of Thraben", Zone::Battlefield, db());
        scenario.add_creature(P0, "Captain", 2, 2).commander();
        let mut runner = start(scenario, &[event(1, card, aim)]);
        to_main_phase_of(&mut runner, P1);
        runner
    };

    let wrath = deal("Wrath of God", EventAim::BestTarget);
    assert_eq!(
        pool(wrath.state(), P1),
        mana(&[(ManaType::White, 2), (ManaType::Colorless, 3)])
    );

    let mut rift = deal("Cyclonic Rift", EventAim::BestTarget);
    let (_, card, cast, _) = dealt(&rift, 0);
    assert_eq!(cast, AlternativeCastDecision::Alternative);
    assert_eq!(
        pool(rift.state(), P1),
        mana(&[(ManaType::Blue, 1), (ManaType::Colorless, 7)])
    );
    let outcome = rift.cast(card).alternative_cast(cast).resolve();
    assert!(pool(outcome.state(), P1).is_empty(), "exactly the cost");
    assert!(holds(outcome.state(), P0, "Thalia, Guardian of Thraben"));

    let rift = deal("Cyclonic Rift", EventAim::Commander);
    assert_eq!(dealt(&rift, 0).2, AlternativeCastDecision::Normal);
    assert_eq!(
        pool(rift.state(), P1),
        mana(&[(ManaType::Blue, 1), (ManaType::Colorless, 2)])
    );
}

#[test]
fn x_grows_with_the_turn() {
    let deal = |card: &str, after_turn: u32| {
        let mut runner = start(table(2), &[event(after_turn, card, EventAim::BestTarget)]);
        runner.state_mut().players[0].turns_taken = after_turn;
        to_main_phase_of(&mut runner, P1);
        let x = dealt(&runner, 0).3;
        (x, pool(runner.state(), P1).len())
    };

    assert_eq!(
        deal("Blaze", 7),
        (6, 7),
        "seven mana, one of it for the red"
    );
    assert_eq!(deal("Blaze", 1), (1, 2), "never less than one");
    assert_eq!(deal("Toxic Deluge", 7), (7, 3), "X is not in the mana cost");
    // "Spend only black mana on X": the mana for X must be able to pay for it.
    let mut runner = start(
        table(2),
        &[event(7, "Consume Spirit", EventAim::BestTarget)],
    );
    runner.state_mut().players[0].turns_taken = 7;
    to_main_phase_of(&mut runner, P1);
    let (_, card, _, x) = dealt(&runner, 0);
    let outcome = runner.cast(card).x(x).target_player(P0).resolve();
    assert_eq!(outcome.life_delta(P0), -5);
    assert!(pool(outcome.state(), P1).is_empty());
}

#[test]
fn snow_costs_get_snow_mana() {
    let mut runner = start(table(2), &[event(1, "Icehide Golem", EventAim::BestTarget)]);
    to_main_phase_of(&mut runner, P1);
    let (_, card, _, _) = dealt(&runner, 0);
    let outcome = runner.cast(card).resolve();
    assert_eq!(outcome.zone_of(card), Zone::Battlefield);
    assert!(pool(outcome.state(), P1).is_empty());
}

#[test]
fn it_waits_for_the_commander() {
    let mut scenario = table(2);
    let commander = scenario.add_real_card(P0, "Isamaru, Hound of Konda", Zone::Hand, db());
    scenario.with_commander(commander);
    scenario.add_real_card(P0, "Grizzly Bears", Zone::Battlefield, db());
    let mut runner = start(
        scenario,
        &[event(1, "Swords to Plowshares", EventAim::Commander)],
    );

    to_main_phase_of(&mut runner, P1);
    assert_eq!(stage(&runner, 0), tried_this_turn(&runner));
    assert!(!holds(runner.state(), P1, "Swords to Plowshares"));
    assert!(pool(runner.state(), P1).is_empty());

    to_main_phase_of(&mut runner, P0);
    add_mana(&mut runner, P0, ManaType::White);
    runner.cast(commander).resolve();
    assert!(runner.state().battlefield.contains(&commander));

    to_main_phase_of(&mut runner, P1);
    dealt(&runner, 0);
    assert_eq!(pool(runner.state(), P1), mana(&[(ManaType::White, 1)]));
}

#[test]
fn it_waits_for_a_hexproof_commander() {
    let mut scenario = table(2);
    scenario
        .add_creature(P0, "Captain", 2, 2)
        .commander()
        .hexproof();
    scenario.add_real_card(P0, "Grizzly Bears", Zone::Battlefield, db());
    let mut runner = start(
        scenario,
        &[event(1, "Swords to Plowshares", EventAim::Commander)],
    );

    to_main_phase_of(&mut runner, P1);
    assert_eq!(stage(&runner, 0), tried_this_turn(&runner));
    assert!(!holds(runner.state(), P1, "Swords to Plowshares"));
    assert!(pool(runner.state(), P1).is_empty());
}

/// `card` aimed at the player's commander, which shares the table with another creature. The
/// opponent has seven Islands, enough to overload Cyclonic Rift as well.
fn aimed_at_the_commander(card: &str, prepare: impl FnOnce(&mut CardBuilder<'_>)) -> GameRunner {
    let mut scenario = table(2);
    prepare(scenario.add_creature(P0, "Captain", 2, 2).commander());
    scenario.add_real_card(P0, "Grizzly Bears", Zone::Battlefield, db());
    for _ in 0..7 {
        scenario.add_basic_land(P1, ManaColor::Blue);
    }
    let mut runner = start(scenario, &[event(1, card, EventAim::Commander)]);
    to_main_phase_of(&mut runner, P1);
    runner
}

/// Which of `cards` are in the opponent's hand once their event was tried.
fn dealt_cards<'a>(cards: &[&'a str], play: impl Fn(&'a str) -> GameRunner) -> Vec<&'a str> {
    cards
        .iter()
        .copied()
        .filter(|card| {
            let runner = play(card);
            let is_dealt = holds(runner.state(), P1, card);
            if !is_dealt {
                assert_eq!(stage(&runner, 0), tried_this_turn(&runner), "{card}");
            }
            is_dealt
        })
        .collect()
}

/// A mode, or the choice to overload, comes before the targets are chosen.
#[test]
fn it_waits_for_the_commander_when_another_choice_comes_first() {
    let cards = ["Heartless Act", "Izzet Charm", "Cyclonic Rift"];
    let against_hexproof = dealt_cards(&cards, |card| {
        aimed_at_the_commander(card, |captain| {
            captain.hexproof();
        })
    });
    assert_eq!(against_hexproof, [""; 0]);

    let against_a_target = dealt_cards(&cards, |card| {
        let runner = aimed_at_the_commander(card, |_| {});
        assert_eq!(dealt(&runner, 0).2, AlternativeCastDecision::Normal);
        runner
    });
    assert_eq!(against_a_target, cards);

    // The Islands do make overload a real choice.
    let mut runner = aimed_at_the_commander("Cyclonic Rift", |_| {});
    let rift = dealt(&runner, 0).1;
    announce(&mut runner, rift);
    assert!(matches!(
        runner.state().waiting_for,
        WaitingFor::AlternativeCastChoice { player: P1, .. }
    ));
}

/// The removal is on the other face: an Adventure, or the second half of a split card.
const REMOVAL_ON_THE_OTHER_FACE: [&str; 3] = ["Murderous Rider", "Bonecrusher Giant", "Spite"];

#[test]
fn it_waits_when_the_other_face_cannot_hit_the_commander() {
    let against_hexproof = dealt_cards(&REMOVAL_ON_THE_OTHER_FACE, |card| {
        aimed_at_the_commander(card, |captain| {
            captain.hexproof();
        })
    });
    assert_eq!(against_hexproof, [""; 0]);
}

#[test]
fn the_other_face_is_cast_at_the_commander() {
    let choices = REMOVAL_ON_THE_OTHER_FACE.map(|card| {
        let runner = aimed_at_the_commander(card, |_| {});
        (dealt_face(&runner, 0), pool(runner.state(), P1))
    });
    assert_eq!(
        choices,
        [
            // Swift End, {1}{B}{B}
            (
                EventFace::Other,
                mana(&[(ManaType::Black, 2), (ManaType::Colorless, 1)])
            ),
            // Stomp, {1}{R}; the Giant costs one more
            (
                EventFace::Other,
                mana(&[(ManaType::Red, 1), (ManaType::Colorless, 1)])
            ),
            // Malice, {3}{B}; Spite is blue
            (
                EventFace::Other,
                mana(&[(ManaType::Black, 1), (ManaType::Colorless, 3)])
            ),
        ]
    );

    // With exactly that mana, the face really removes the commander.
    let commander = |state: &GameState| {
        *state
            .battlefield
            .iter()
            .find(|id| state.objects[id].is_commander)
            .expect("the commander is on the battlefield")
    };
    let mut runner = aimed_at_the_commander("Bonecrusher Giant", |_| {});
    let (target, card) = (commander(runner.state()), dealt(&runner, 0).1);
    let stomp = runner
        .cast(card)
        .adventure_face(false)
        .target_object(target)
        .resolve();
    assert_ne!(stomp.zone_of(target), Zone::Battlefield);
    assert!(pool(stomp.state(), P1).is_empty());

    let mut runner = aimed_at_the_commander("Spite", |_| {});
    let (target, card) = (commander(runner.state()), dealt(&runner, 0).1);
    let malice = runner
        .cast(card)
        .modal_back_face(true)
        .target_object(target)
        .resolve();
    assert_ne!(malice.zone_of(target), Zone::Battlefield);
    assert!(pool(malice.state(), P1).is_empty());
}

#[test]
fn the_front_face_is_cast_otherwise() {
    let front = |card: &str, aim: EventAim| {
        let mut scenario = table(2);
        scenario.add_creature(P0, "Captain", 2, 2).commander();
        let mut runner = start(scenario, &[event(1, card, aim)]);
        to_main_phase_of(&mut runner, P1);
        (dealt_face(&runner, 0), pool(runner.state(), P1))
    };
    assert_eq!(
        front("Bonecrusher Giant", EventAim::BestTarget),
        (
            EventFace::Front,
            mana(&[(ManaType::Red, 1), (ManaType::Colorless, 2)])
        )
    );
    // Dead // Gone: both halves can hit the commander, so it stays with the first.
    assert_eq!(
        front("Dead", EventAim::Commander),
        (EventFace::Front, mana(&[(ManaType::Red, 1)]))
    );
}

/// A wipe asks for no target: hexproof doesn't stop it, but the commander has to be there.
#[test]
fn a_wipe_for_the_commander_needs_it_on_the_battlefield() {
    let runner = aimed_at_the_commander("Wrath of God", |captain| {
        captain.hexproof();
    });
    dealt(&runner, 0);

    let mut scenario = table(2);
    let captain = scenario.add_creature(P0, "Captain", 2, 2).commander().id();
    let mut runner = start(scenario, &[event(1, "Wrath of God", EventAim::Commander)]);
    let state = runner.state_mut();
    state
        .objects
        .get_mut(&captain)
        .expect("the commander exists")
        .phase_status = PhaseStatus::PhasedOut {
        cause: PhaseOutCause::Directly,
    };
    state.layers_dirty.mark_full();
    to_main_phase_of(&mut runner, P1);
    assert_eq!(stage(&runner, 0), tried_this_turn(&runner));
}

/// Castable, but with nothing of the player's to hit: Heartless Act could only hit the
/// opponent's own creature, Izzet Charm could only draw, Baral's Expertise takes "up to three".
#[test]
fn it_waits_when_only_a_wasted_cast_is_possible() {
    let cards = ["Heartless Act", "Izzet Charm", "Baral's Expertise"];
    let wasted = dealt_cards(&cards, |card| {
        let mut scenario = table(2);
        if card == "Heartless Act" {
            scenario.add_real_card(P1, "Grizzly Bears", Zone::Battlefield, db());
        }
        let mut runner = start(scenario, &[event(1, card, EventAim::BestTarget)]);
        to_main_phase_of(&mut runner, P1);
        runner
    });
    assert_eq!(wasted, [""; 0]);
}

/// These choose a target only while they resolve, by a "when you do", if at all. The event has
/// no reason to wait for one, unless nothing but the commander will do.
#[test]
fn it_does_not_wait_for_a_target_that_is_chosen_later() {
    let cards = [
        "Foray of Orcs",
        "Glacial Dragonhunt",
        "Hypothesizzle",
        "Calibrated Blast",
    ];
    let cast = dealt_cards(&cards, |card| {
        let mut scenario = table(2);
        scenario.add_real_card(P0, "Grizzly Bears", Zone::Battlefield, db());
        let mut runner = start(scenario, &[event(1, card, EventAim::BestTarget)]);
        to_main_phase_of(&mut runner, P1);
        runner
    });
    assert_eq!(cast, cards);

    let against_hexproof = dealt_cards(&cards, |card| {
        aimed_at_the_commander(card, |captain| {
            captain.hexproof();
        })
    });
    assert_eq!(against_hexproof, [""; 0]);
}

#[test]
fn the_modes_that_reach_the_commander_are_known() {
    let runner = aimed_at_the_commander("Izzet Charm", |_| {});
    let card = dealt(&runner, 0).1;
    assert_eq!(
        mode_reach(runner.state(), card),
        [Reach::Misses, Reach::Hits, Reach::Untargeted],
        "counter a spell; 2 damage to a creature; draw and discard"
    );

    let runner = aimed_at_the_commander("Swords to Plowshares", |_| {});
    let card = dealt(&runner, 0).1;
    assert_eq!(mode_reach(runner.state(), card), [], "it has no modes");
}

#[test]
fn it_waits_for_something_of_the_players() {
    let mut scenario = table(2);
    scenario.add_real_card(P1, "Grizzly Bears", Zone::Battlefield, db());
    let mut runner = start(
        scenario,
        &[event(1, "Swords to Plowshares", EventAim::BestTarget)],
    );

    to_main_phase_of(&mut runner, P1);
    assert_eq!(
        stage(&runner, 0),
        tried_this_turn(&runner),
        "the opponent's own creature is no reason to cast it"
    );
}

#[test]
fn an_uncast_card_goes_away() {
    let mut scenario = table(2);
    // The mana would otherwise leave by itself, with or without the engine's help.
    scenario.add_real_card(P0, "Upwelling", Zone::Battlefield, db());
    let mut runner = start(scenario, &[event(1, "Wrath of God", EventAim::BestTarget)]);
    to_main_phase_of(&mut runner, P1);
    let (_, card, _, _) = dealt(&runner, 0);
    add_mana(&mut runner, P1, ManaType::White);

    runner.act(GameAction::PassPriority).expect("P1 passes");
    assert_eq!(dealt(&runner, 0).1, card, "still the main phase");
    pass_until(&mut runner, |state| state.phase == Phase::BeginCombat);

    assert_eq!(stage(&runner, 0), tried_this_turn(&runner));
    let state = runner.state();
    assert!(!state.objects.contains_key(&card));
    assert!(!holds(state, P1, "Wrath of God"));
    assert_eq!(
        pool(state, P1),
        mana(&[(ManaType::White, 1)]),
        "only the opponent's own mana stays"
    );
    assert_eq!(event_of(state, card), None);

    to_main_phase_of(&mut runner, P1);
    assert_ne!(dealt(&runner, 0).1, card, "dealt again, as a new card");
}

/// Ending the turn does not leave the uncast card among the cards to discard from.
#[test]
fn an_uncast_card_is_gone_when_the_turn_is_ended() {
    let discards = |others: usize| {
        let mut scenario = table(2);
        let time_stop = scenario.add_real_card(P0, "Time Stop", Zone::Hand, db());
        for _ in 0..6 {
            scenario.add_basic_land(P0, ManaColor::Blue);
        }
        for _ in 0..others {
            scenario.add_card_to_hand(P1, "Card");
        }
        let mut runner = start(scenario, &[event(1, "Wrath of God", EventAim::BestTarget)]);
        to_main_phase_of(&mut runner, P1);
        let (_, card, _, _) = dealt(&runner, 0);
        assert_eq!(runner.state().players[1].hand.len(), others + 2);

        runner.act(GameAction::PassPriority).expect("P1 passes");
        runner.cast(time_stop).commit();
        pass_until(&mut runner, |state| {
            state.active_player == P0
                || matches!(state.waiting_for, WaitingFor::DiscardToHandSize { .. })
        });
        assert!(!runner.state().objects.contains_key(&card));
        match &runner.state().waiting_for {
            WaitingFor::DiscardToHandSize { cards, .. } => {
                assert!(!cards.contains(&card));
                cards.len() - 7
            }
            _ => 0,
        }
    };
    assert_eq!(discards(6), 0, "seven with the card it drew");
    assert_eq!(discards(7), 1);
}

#[test]
fn events_of_one_turn_come_in_order() {
    let mut scenario = table(2);
    let commander = scenario.add_real_card(P0, "Isamaru, Hound of Konda", Zone::Battlefield, db());
    let mut runner = start(
        scenario,
        &[
            event(1, "Wrath of God", EventAim::BestTarget),
            event(1, "Swords to Plowshares", EventAim::Commander),
        ],
    );
    runner
        .state_mut()
        .objects
        .get_mut(&commander)
        .expect("the commander exists")
        .is_commander = true;

    to_main_phase_of(&mut runner, P1);
    let (_, wrath, cast, x) = dealt(&runner, 0);
    assert_eq!(stage(&runner, 1), NEVER_TRIED);

    announce(&mut runner, wrath);
    assert_eq!(runner.state().stack.len(), 1);
    assert_eq!(
        stage(&runner, 0),
        EventStage::Played {
            caster: P1,
            card: wrath,
            face: EventFace::Front,
            cast,
            x,
            answers: None,
            turn: 1
        }
    );
    assert_eq!(
        event_of(runner.state(), wrath).map(|e| e.after_turn),
        Some(1)
    );
    assert!(pool(runner.state(), P1).is_empty());
    assert_eq!(stage(&runner, 1), NEVER_TRIED, "one at a time");
    assert!(!holds(runner.state(), P1, "Swords to Plowshares"));

    pass_until(&mut runner, |state| {
        state.stack.is_empty() && state.waiting_for == WaitingFor::Priority { player: P1 }
    });
    assert_eq!(runner.state().objects[&commander].zone, Zone::Command);
    assert_eq!(runner.state().phase, Phase::PreCombatMain);
    assert_eq!(stage(&runner, 1), tried_this_turn(&runner));

    to_main_phase_of(&mut runner, P1);
    assert!(
        matches!(stage(&runner, 0), EventStage::Played { turn: 1, .. }),
        "an event comes once"
    );
}

#[test]
fn a_waiting_event_does_not_hold_up_the_next() {
    let mut runner = start(
        table(2),
        &[
            event(1, "Swords to Plowshares", EventAim::Commander),
            event(1, "Wrath of God", EventAim::BestTarget),
        ],
    );
    to_main_phase_of(&mut runner, P1);
    assert_eq!(stage(&runner, 0), tried_this_turn(&runner));
    let (_, card, _, _) = dealt(&runner, 1);
    assert_eq!(runner.state().objects[&card].name, "Wrath of God");
}

/// The player's priority while the spell of an event is on top of the stack: whatever the
/// player ordered before, the spell does not resolve unseen.
mod the_players_window {
    use engine::ai_support::{
        auto_pass_recommended_for_viewer, flat_priority_actions, AiDecisionContract,
    };
    use engine::game::engine::{apply_verified_ai_priority_pass, select_priority_passing_mode};
    use engine::game::interaction::{bind_interaction_authority, derive_viewer_interaction};
    use engine::types::actions::ResolveAllScope;
    use engine::types::game_state::{
        AutoPassMode, AutoPassRequest, FirstPass, PriorityPassingMode, StackEntryKind,
        StackResolutionPolicy, TurnBoundary,
    };
    use engine::types::interaction::InteractionSessionId;

    use super::*;

    /// What the player could answer the spell with.
    #[derive(Debug, Clone, Copy)]
    enum Hand {
        Empty,
        LightningBolt,
    }

    const PASS_UNLESS_RESPONSE: Order = Order::Request(AutoPassRequest::UntilTurnBoundary {
        until: TurnBoundary::EndOfCurrentTurn,
        first_pass: FirstPass::UnlessResponse,
    });

    /// What the player ordered while the opponent's turn began.
    #[derive(Debug, Clone, Copy)]
    enum Order {
        Nothing,
        Request(AutoPassRequest),
        Mode(PriorityPassingMode),
    }

    impl Order {
        const ALL: [Self; 6] = [
            Self::Nothing,
            Self::Request(AutoPassRequest::UntilTurnBoundary {
                until: TurnBoundary::MyNextTurnStart,
                first_pass: FirstPass::Unconditional,
            }),
            Self::Request(AutoPassRequest::UntilTurnBoundary {
                until: TurnBoundary::EndOfCurrentTurn,
                first_pass: FirstPass::Unconditional,
            }),
            PASS_UNLESS_RESPONSE,
            Self::Mode(PriorityPassingMode::SkipLowUseWindows),
            Self::Mode(PriorityPassingMode::AutoPass),
        ];

        fn give(self, runner: &mut GameRunner) {
            match self {
                Self::Nothing => {}
                Self::Request(mode) => {
                    runner
                        .act(GameAction::SetAutoPass { mode })
                        .expect("the player holds priority");
                }
                Self::Mode(mode) => {
                    select_priority_passing_mode(runner.state_mut(), P0, mode)
                        .expect("a player can always set a mode");
                }
            }
        }
    }

    fn swords() -> ScheduledEventRequest {
        event(1, "Swords to Plowshares", EventAim::BestTarget)
    }

    /// The opponent has cast Swords to Plowshares at the player's only creature.
    struct Strike {
        runner: GameRunner,
        swords: ObjectId,
        bears: ObjectId,
    }

    /// One opponent if it is `P1` who casts, else three. An event dealt to an earlier one is not
    /// cast and comes to the next. Without an event for it, `caster` has its own copy of the card.
    fn strike(
        caster: PlayerId,
        events: &[ScheduledEventRequest],
        hand: Hand,
        order: Order,
    ) -> Strike {
        let mut scenario = table(if caster == P1 { 2 } else { 4 });
        let bears = scenario.add_real_card(P0, "Grizzly Bears", Zone::Battlefield, db());
        match hand {
            Hand::Empty => {}
            Hand::LightningBolt => {
                scenario.add_basic_land(P0, ManaColor::Red);
                scenario.add_real_card(P0, "Lightning Bolt", Zone::Hand, db());
            }
        }
        let own_copy = (!events.contains(&swords())).then(|| {
            scenario.add_basic_land(caster, ManaColor::White);
            scenario.add_real_card(caster, "Swords to Plowshares", Zone::Hand, db())
        });
        let mut runner = start(scenario, events);
        pass_until(&mut runner, |state| {
            state.active_player == caster
                && state.phase == Phase::Upkeep
                && state.waiting_for == WaitingFor::Priority { player: P0 }
        });
        order.give(&mut runner);
        pass_until(&mut runner, |state| {
            state.active_player == caster
                && state.phase == Phase::PreCombatMain
                && state.waiting_for == WaitingFor::Priority { player: caster }
        });
        let swords = own_copy.unwrap_or_else(|| dealt(&runner, 0).1);
        announce(&mut runner, swords);
        assert_eq!(runner.state().stack.len(), 1);
        Strike {
            runner,
            swords,
            bears,
        }
    }

    /// The opponent passes over the stack as the app's bots do.
    fn bot_passes(runner: &mut GameRunner, seat: PlayerId) {
        let contract = AiDecisionContract::issue(runner.state(), seat);
        apply_verified_ai_priority_pass(
            runner.state_mut(),
            seat,
            &contract,
            GameAction::PassPriority,
        )
        .expect("the bot passes");
    }

    /// Whether the app is told to pass `seat`'s window at once.
    fn passes_by_itself(state: &GameState, seat: PlayerId) -> bool {
        auto_pass_recommended_for_viewer(state, seat, &flat_priority_actions(state))
    }

    /// `spell` is on top of the stack, and the player has to pass by hand.
    fn is_held_over(state: &GameState, spell: ObjectId) -> bool {
        state.waiting_for == WaitingFor::Priority { player: P0 }
            && state.stack.back().map(|top| top.source_id) == Some(spell)
            && !passes_by_itself(state, P0)
    }

    #[test]
    fn it_is_held_until_the_player_passes_by_hand() {
        for hand in [Hand::Empty, Hand::LightningBolt] {
            for order in Order::ALL {
                let Strike {
                    mut runner,
                    swords,
                    bears,
                } = strike(P1, &[swords()], hand, order);
                bot_passes(&mut runner, P1);
                assert!(
                    is_held_over(runner.state(), swords),
                    "{hand:?}, {order:?}: {:?}",
                    runner.state().waiting_for
                );

                runner
                    .act(GameAction::PassPriority)
                    .expect("the player passes");
                assert_eq!(
                    runner.state().objects[&bears].zone,
                    Zone::Exile,
                    "{hand:?}, {order:?}: one pass is enough"
                );
            }
        }
    }

    /// The app then shows the player's priority instead of the running request.
    #[test]
    fn a_stopped_pass_turn_names_the_spell() {
        for hand in [Hand::Empty, Hand::LightningBolt] {
            let Strike {
                mut runner, swords, ..
            } = strike(P1, &[swords()], hand, PASS_UNLESS_RESPONSE);
            bot_passes(&mut runner, P1);
            assert!(
                runner.state().auto_pass.contains_key(&P0),
                "the request goes on after the spell"
            );
            let _ = bind_interaction_authority(
                runner.state_mut(),
                InteractionSessionId("scheduled-events".to_string()),
            );
            let state = runner.state();
            let view = derive_viewer_interaction(state, &filter_state_for_viewer(state, P0), P0);
            assert_eq!(view.pass_turn_response_to, Some(swords.0), "{hand:?}");
        }
    }

    #[test]
    fn an_ordinary_spell_is_passed_as_before() {
        let later = event(9, "Naturalize", EventAim::BestTarget);
        for events in [Vec::new(), vec![later]] {
            for order in Order::ALL {
                let Strike {
                    mut runner, bears, ..
                } = strike(P1, &events, Hand::Empty, order);
                bot_passes(&mut runner, P1);
                let state = runner.state();
                assert!(
                    state.objects[&bears].zone == Zone::Exile || passes_by_itself(state, P0),
                    "{order:?} with {} events",
                    events.len()
                );
            }
        }
    }

    /// "Resolve all" and "resolve this", given while the spell is there to be seen.
    #[test]
    fn an_order_given_over_the_spell_resolves_it() {
        for action in [
            GameAction::SetAutoPass {
                mode: AutoPassRequest::UntilStackEmpty,
            },
            GameAction::BeginResolveAll {
                max_resolutions: 1,
                scope: ResolveAllScope::Own,
            },
        ] {
            let Strike {
                mut runner,
                swords,
                bears,
            } = strike(P1, &[swords()], Hand::Empty, Order::Nothing);
            bot_passes(&mut runner, P1);
            assert!(is_held_over(runner.state(), swords));
            runner
                .act(action.clone())
                .expect("the player holds priority");
            assert_eq!(
                runner.state().objects[&bears].zone,
                Zone::Exile,
                "{action:?}"
            );
        }
    }

    /// The request was made over another stack that was just as high.
    #[test]
    fn a_request_older_than_the_spell_does_not_resolve_it() {
        let Strike {
            mut runner, swords, ..
        } = strike(P1, &[swords()], Hand::Empty, Order::Nothing);
        runner.state_mut().auto_pass.insert(
            P0,
            AutoPassMode::UntilStackEmpty {
                initial_stack_len: 1,
                policy: StackResolutionPolicy::Committed,
            },
        );
        runner.act(GameAction::PassPriority).expect("P1 passes");
        assert!(is_held_over(runner.state(), swords));
        assert!(!runner.state().auto_pass.contains_key(&P0), "it is over");
    }

    /// The second of three opponents casts, so the first passes after the player.
    #[test]
    fn the_opponents_pass_by_themselves() {
        let Strike {
            mut runner,
            swords,
            bears,
        } = strike(P2, &[swords()], Hand::Empty, Order::Nothing);
        let opponent_passes = |runner: &mut GameRunner, opponent: PlayerId| {
            let state = runner.state();
            assert_eq!(state.waiting_for, WaitingFor::Priority { player: opponent });
            assert!(passes_by_itself(state, opponent), "{opponent:?}");
            bot_passes(runner, opponent);
        };
        opponent_passes(&mut runner, P2);
        opponent_passes(&mut runner, P3);
        assert!(is_held_over(runner.state(), swords));

        runner
            .act(GameAction::PassPriority)
            .expect("the player passes");
        assert_eq!(runner.state().objects[&bears].zone, Zone::Battlefield);
        opponent_passes(&mut runner, P1);
        assert_eq!(runner.state().objects[&bears].zone, Zone::Exile);
    }

    /// Manic Vandal: "When this creature enters, destroy target artifact."
    #[test]
    fn a_trigger_of_its_permanent_is_passed_as_before() {
        let mut scenario = table(2);
        scenario.add_real_card(P0, "Skullclamp", Zone::Battlefield, db());
        let mut runner = start(scenario, &[event(1, "Manic Vandal", EventAim::BestTarget)]);
        to_main_phase_of(&mut runner, P1);
        let vandal = dealt(&runner, 0).1;
        announce(&mut runner, vandal);
        bot_passes(&mut runner, P1);
        assert!(is_held_over(runner.state(), vandal));

        runner
            .act(GameAction::PassPriority)
            .expect("the player passes");
        if matches!(
            runner.state().waiting_for,
            WaitingFor::TriggerTargetSelection { .. }
        ) {
            runner
                .choose_first_legal_target()
                .expect("the player has an artifact");
        }
        let top = runner.state().stack.back().expect("the trigger");
        assert!(matches!(top.kind, StackEntryKind::TriggeredAbility { .. }));
        assert_eq!(top.source_id, vandal);

        bot_passes(&mut runner, P1);
        let state = runner.state();
        assert_eq!(state.waiting_for, WaitingFor::Priority { player: P0 });
        assert!(passes_by_itself(state, P0));
    }

    /// A counterspell lands above the player's own spell, right after the player said "resolve
    /// all".
    #[test]
    fn an_answer_to_the_players_spell_is_held() {
        let answered = |events: &[ScheduledEventRequest]| {
            let mut scenario = table(2);
            let bears = scenario.add_real_card(P0, "Grizzly Bears", Zone::Hand, db());
            for _ in 0..2 {
                scenario.add_basic_land(P0, ManaColor::Green);
            }
            let own_copy = events.is_empty().then(|| {
                for _ in 0..2 {
                    scenario.add_basic_land(P1, ManaColor::Blue);
                }
                scenario.add_real_card(P1, "Counterspell", Zone::Hand, db())
            });
            let mut runner = start(scenario, events);
            announce(&mut runner, bears);
            runner
                .act(GameAction::SetAutoPass {
                    mode: AutoPassRequest::UntilStackEmpty,
                })
                .expect("the player holds priority");
            assert_eq!(
                runner.state().waiting_for,
                WaitingFor::Priority { player: P1 }
            );
            let counterspell = own_copy.unwrap_or_else(|| dealt(&runner, 0).1);
            announce(&mut runner, counterspell);
            runner.act(GameAction::PassPriority).expect("P1 passes");
            (runner, counterspell, bears)
        };

        let (runner, _, bears) = answered(&[]);
        let state = runner.state();
        assert_eq!(state.objects[&bears].zone, Zone::Stack);
        assert!(passes_by_itself(state, P0), "an ordinary Counterspell");

        let (mut runner, counterspell, bears) =
            answered(&[answer(0, "Counterspell", EventAim::BestTarget)]);
        assert!(is_held_over(runner.state(), counterspell));
        runner
            .act(GameAction::PassPriority)
            .expect("the player passes");
        assert_eq!(runner.state().objects[&bears].zone, Zone::Graveyard);
    }
}

#[test]
fn the_next_opponent_casts() {
    let mut runner = start(table(4), &[event(1, "Wrath of God", EventAim::BestTarget)]);
    to_main_phase_of(&mut runner, P1);
    assert_eq!(dealt(&runner, 0).0, P1);

    let mut scenario = table(4);
    let commander = scenario
        .add_creature(P0, "Captain", 2, 2)
        .commander()
        .hexproof()
        .id();
    let mut runner = start(
        scenario,
        &[event(1, "Swords to Plowshares", EventAim::Commander)],
    );
    to_main_phase_of(&mut runner, P1);
    assert_eq!(stage(&runner, 0), tried_this_turn(&runner));

    let state = runner.state_mut();
    let captain = state.objects.get_mut(&commander).expect("still there");
    captain.keywords.clear();
    captain.base_keywords = Default::default();
    state.layers_dirty.mark_full();
    pass_until(&mut runner, |state| state.phase == Phase::End);
    assert!(
        matches!(stage(&runner, 0), EventStage::Waiting { .. }),
        "one try a turn"
    );

    to_main_phase_of(&mut runner, P2);
    assert_eq!(dealt(&runner, 0).0, P2);
}

#[test]
fn an_event_outlives_its_caster() {
    let mut runner = start(table(4), &[event(1, "Wrath of God", EventAim::BestTarget)]);
    to_main_phase_of(&mut runner, P1);
    assert_eq!(dealt(&runner, 0).0, P1);

    runner
        .act(GameAction::Concede { player_id: P1 })
        .expect("a player can always concede");
    assert!(matches!(stage(&runner, 0), EventStage::Waiting { .. }));

    to_main_phase_of(&mut runner, P2);
    assert_eq!(dealt(&runner, 0).0, P2);
}

#[test]
fn events_survive_a_save() {
    let mut runner = start(table(2), &[event(1, "Wrath of God", EventAim::BestTarget)]);
    let mut restored = GameRunner::from_state(restore(&save(&runner)).expect("the save loads"));
    assert_eq!(
        restored.state().scheduled_events,
        runner.state().scheduled_events
    );

    to_main_phase_of(&mut restored, P1);
    let (_, card, _, _) = dealt(&restored, 0);
    assert_eq!(restored.state().objects[&card].name, "Wrath of God");

    // Saved with the card already dealt, it is not dealt a second time.
    to_main_phase_of(&mut runner, P1);
    let mut restored = GameRunner::from_state(restore(&save(&runner)).expect("the save loads"));
    assert_eq!(stage(&restored, 0), stage(&runner, 0));
    let card = dealt(&restored, 0).1;
    announce(&mut restored, card);
    assert!(matches!(stage(&restored, 0), EventStage::Played { .. }));
    assert!(!holds(restored.state(), P1, "Wrath of God"));
}

#[test]
fn only_the_view_reaches_the_app() {
    let mut runner = start(
        table(2),
        &[
            event(1, "Swords to Plowshares", EventAim::Commander),
            event(1, "Wrath of God", EventAim::BestTarget),
            event(5, "Naturalize", EventAim::BestTarget),
        ],
    );
    to_main_phase_of(&mut runner, P1);
    let wrath = dealt(&runner, 1).1;
    announce(&mut runner, wrath);
    let state = runner.state();

    for viewer in [P0, P1] {
        assert!(filter_state_for_viewer(state, viewer)
            .scheduled_events
            .is_empty());
    }

    let view = |after_turn, card: &str, aim, status| ScheduledEventView {
        after_turn,
        card_name: card.to_string(),
        aim,
        timing: EventTiming::OwnTurn,
        status,
    };
    let expected = ScheduledEventsView {
        own_turn: 1,
        events: vec![
            view(
                1,
                "Swords to Plowshares",
                EventAim::Commander,
                EventStatus::Retrying,
            ),
            view(
                1,
                "Wrath of God",
                EventAim::BestTarget,
                EventStatus::Played { turn: 1 },
            ),
            view(5, "Naturalize", EventAim::BestTarget, EventStatus::Waiting),
        ],
    };
    assert_eq!(
        derive_views(state, Some(P0)).scheduled_events.as_ref(),
        Some(&expected)
    );
    assert_eq!(derive_views(state, Some(P1)).scheduled_events, None);
    assert_eq!(derive_views(state, None).scheduled_events, None);
    // The app gets the view next to a state that no longer holds the events.
    let filtered = filter_state_for_viewer(state, P0);
    assert_eq!(
        derive_filtered_views(state, &filtered, Some(P0)).scheduled_events,
        Some(expected)
    );
}

#[test]
fn the_bot_does_not_see_waiting_events() {
    let mut runner = start(
        table(2),
        &[
            event(1, "Wrath of God", EventAim::BestTarget),
            event(1, "Blaze", EventAim::BestTarget),
            event(5, "Naturalize", EventAim::BestTarget),
        ],
    );
    assert!(ai_decision_state(runner.state(), P1)
        .scheduled_events
        .is_empty());

    to_main_phase_of(&mut runner, P1);
    let wrath = dealt(&runner, 0).1;
    announce(&mut runner, wrath);
    pass_until(&mut runner, |state| {
        state.stack.is_empty() && state.waiting_for == WaitingFor::Priority { player: P1 }
    });

    let state = runner.state();
    let seen = ai_decision_state(state, P1);
    assert_eq!(seen.scheduled_events.len(), 2);
    assert!(matches!(
        seen.scheduled_events[0].stage,
        EventStage::Played { .. }
    ));
    assert!(matches!(
        seen.scheduled_events[1].stage,
        EventStage::Dealt { .. }
    ));
    assert_eq!(state.scheduled_events.len(), 3, "the game keeps them all");
}

#[test]
fn a_game_without_events_saves_as_before() {
    let quiet = start(table(2), &[]);
    assert_eq!(save(&quiet)["state"].get("scheduled_events"), None);
    assert!(matches!(
        ai_decision_state(quiet.state(), P1),
        Cow::Borrowed(_)
    ));
    assert_eq!(derive_views(quiet.state(), Some(P0)).scheduled_events, None);

    let eventful = start(table(2), &[event(1, "Wrath of God", EventAim::BestTarget)]);
    assert!(save(&eventful)["state"].get("scheduled_events").is_some());
}

#[test]
fn events_come_with_the_deck_list() {
    let list = DeckList {
        scheduled_events: vec![
            event(3, "Wrath of God", EventAim::BestTarget),
            event(4, "Rath of God", EventAim::BestTarget),
            event(5, "Swords to Plowshares", EventAim::Commander),
        ],
        ..DeckList::default()
    };
    let payload = resolve_deck_list(db(), &ComboTable::default(), &list);
    let mut state = GameState::new(FormatConfig::commander(), 2, 42);
    load_and_hydrate_decks(&mut state, &payload, Some(db()));

    let loaded: Vec<_> = state
        .scheduled_events
        .iter()
        .map(|event| (event.after_turn, event.card.face.name.as_str(), event.aim))
        .collect();
    assert_eq!(
        loaded,
        [
            (3, "Wrath of God", EventAim::BestTarget),
            (5, "Swords to Plowshares", EventAim::Commander),
        ]
    );
    assert!(state
        .scheduled_events
        .iter()
        .all(|event| event.stage == NEVER_TRIED));
}

#[test]
fn event_cards_are_checked() {
    let check =
        |name: &str| check_event_card(db(), name, EventAim::BestTarget, EventTiming::OwnTurn);
    assert_eq!(check("Wrath of God"), EventCardCheck::Ready);
    assert_eq!(check("Swords to Plowshares"), EventCardCheck::Ready);
    assert_eq!(check("Naturalize"), EventCardCheck::Ready);
    assert_eq!(
        check("Black Lotus"),
        EventCardCheck::Ready,
        "free is a cost"
    );
    assert_eq!(check("Bojuka Bog"), EventCardCheck::CannotBeCast);
    assert_eq!(check("Living End"), EventCardCheck::CannotBeCast);
    assert_eq!(check("Rath of God"), EventCardCheck::Unknown);
    assert_eq!(check("Temporal Aperture"), EventCardCheck::MayPlayWrongly);
    for name in [
        "Counterspell",
        "Mana Leak",
        "Swan Song",
        "Twincast",
        // Its counter is not the first instruction the engine reads.
        "Geistlight Snare",
    ] {
        assert_eq!(check(name), EventCardCheck::OnlyAnswersSpells, "{name}");
    }
    assert_eq!(
        check("Izzet Charm"),
        EventCardCheck::Ready,
        "its other modes need no spell"
    );

    let requests = [
        "Wrath of God",
        "Rath of God",
        "Bojuka Bog",
        "Temporal Aperture",
        "Counterspell",
    ]
    .map(|name| event(3, name, EventAim::BestTarget));
    assert_eq!(
        unplayable_event_cards(db(), &requests),
        ["Rath of God", "Bojuka Bog", "Counterspell"]
    );
}

/// The player's seat never casts an event, whoever the turn belongs to.
#[test]
fn the_player_is_never_the_caster() {
    let mut runner = start(
        table(4),
        &[event(1, "Swords to Plowshares", EventAim::Commander)],
    );
    for player in [P1, P2, P3] {
        to_main_phase_of(&mut runner, player);
        assert_eq!(stage(&runner, 0), tried_this_turn(&runner));
    }
    let last_try = stage(&runner, 0);
    to_main_phase_of(&mut runner, P0);
    assert_eq!(stage(&runner, 0), last_try);
}

/// `P1` holds priority, and what is on top of the stack is not for the event to answer.
fn assert_draws_nothing(runner: &GameRunner, what: &str) {
    assert_eq!(
        runner.state().waiting_for,
        WaitingFor::Priority { player: P1 },
        "{what}"
    );
    assert!(!runner.state().stack.is_empty(), "{what}");
    assert_eq!(stage(runner, 0), NEVER_TRIED, "{what}");
}

fn pass(runner: &mut GameRunner) {
    runner
        .act(GameAction::PassPriority)
        .expect("whoever has priority can pass");
}

/// The player casts `spell`, which has no choices to make, and passes.
fn cast_and_pass(runner: &mut GameRunner, spell: ObjectId) {
    runner.cast(spell).commit();
    pass(runner);
}

fn until_resolved(runner: &mut GameRunner) {
    pass_until(runner, |state| {
        state.stack.is_empty() && matches!(state.waiting_for, WaitingFor::Priority { .. })
    });
}

/// The spell a dealt or played event answers.
fn answered(runner: &GameRunner, index: usize) -> Option<ObjectId> {
    match stage(runner, index) {
        EventStage::Dealt { answers, .. } | EventStage::Played { answers, .. } => answers,
        EventStage::Waiting { .. } => None,
    }
}

/// `P0`'s first turn, with its one-mana commander still to be cast and one Plains.
fn commander_to_cast(players: u8) -> (GameScenario, ObjectId) {
    let mut scenario = table(players);
    let commander = scenario.add_real_card(P0, "Isamaru, Hound of Konda", Zone::Hand, db());
    scenario.with_commander(commander);
    scenario.add_basic_land(P0, ManaColor::White);
    (scenario, commander)
}

#[test]
fn a_counterspell_waits_for_the_commander() {
    let (mut scenario, commander) = commander_to_cast(2);
    let memnite = scenario.add_real_card(P0, "Memnite", Zone::Hand, db());
    let mut runner = start(scenario, &[answer(1, "Counterspell", EventAim::Commander)]);

    to_main_phase_of(&mut runner, P1);
    assert_eq!(stage(&runner, 0), NEVER_TRIED, "not on its own turn");
    to_main_phase_of(&mut runner, P0);
    assert_eq!(runner.state().players[0].turns_taken, 2);
    cast_and_pass(&mut runner, memnite);
    assert_draws_nothing(&runner, "another spell");
    until_resolved(&mut runner);
    assert!(runner.state().battlefield.contains(&memnite));

    cast_and_pass(&mut runner, commander);
    let (caster, card, cast, _) = dealt(&runner, 0);
    assert_eq!((caster, cast), (P1, AlternativeCastDecision::Normal));
    assert_eq!(answered(&runner, 0), Some(commander));
    assert_eq!(runner.state().objects[&card].name, "Counterspell");
    assert_eq!(pool(runner.state(), P1), mana(&[(ManaType::Blue, 2)]));

    announce(&mut runner, card);
    assert_eq!(answered(&runner, 0), Some(commander));
    assert!(pool(runner.state(), P1).is_empty());
    let view = derive_views(runner.state(), Some(P0))
        .scheduled_events
        .expect("the player sees the events");
    assert_eq!(
        view.events,
        [ScheduledEventView {
            after_turn: 1,
            card_name: "Counterspell".to_string(),
            aim: EventAim::Commander,
            timing: EventTiming::InResponse,
            status: EventStatus::Played { turn: 2 },
        }]
    );
}

#[test]
fn it_is_not_early() {
    let on_turn_one = |after_turn| {
        let (scenario, commander) = commander_to_cast(2);
        let events = [answer(after_turn, "Counterspell", EventAim::Commander)];
        let mut runner = start(scenario, &events);
        cast_and_pass(&mut runner, commander);
        runner
    };
    assert_draws_nothing(&on_turn_one(1), "the turn is not over yet");
    dealt(&on_turn_one(0), 0);
}

#[test]
fn it_answers_the_next_spell() {
    let mut scenario = table(2);
    let land = scenario.add_land_to_hand(P0, "Plains").as_basic().id();
    let pyromancer = scenario.add_real_card(P0, "Prodigal Pyromancer", Zone::Battlefield, db());
    let spells =
        ["Memnite", "Ornithopter"].map(|card| scenario.add_real_card(P0, card, Zone::Hand, db()));
    let mut runner = start(scenario, &[answer(0, "Counterspell", EventAim::BestTarget)]);

    let card_id = runner.state().objects[&land].card_id;
    for action in [
        GameAction::PlayLand {
            object_id: land,
            card_id,
        },
        GameAction::ActivateAbility {
            source_id: pyromancer,
            ability_index: 0,
            payment_mode: CastPaymentMode::Auto,
        },
        GameAction::ChooseTarget {
            target: Some(TargetRef::Player(P1)),
        },
    ] {
        runner.act(action).expect("a land and an ability");
    }
    pass(&mut runner);
    assert_draws_nothing(&runner, "an ability");
    until_resolved(&mut runner);

    cast_and_pass(&mut runner, spells[0]);
    let card = dealt(&runner, 0).1;
    announce(&mut runner, card);
    until_resolved(&mut runner);
    assert_eq!(runner.state().objects[&spells[0]].zone, Zone::Graveyard);

    let played = stage(&runner, 0);
    cast_and_pass(&mut runner, spells[1]);
    assert_eq!(runner.state().stack.len(), 1);
    assert_eq!(stage(&runner, 0), played, "one spell only");
    assert!(!holds(runner.state(), P1, "Counterspell"));
}

/// A failed try does not hold back a later spell of the same turn.
#[test]
fn a_card_that_cannot_target_it_waits() {
    let (scenario, commander) = commander_to_cast(2);
    let mut runner = start(scenario, &[answer(0, "Negate", EventAim::Commander)]);
    cast_and_pass(&mut runner, commander);
    assert_eq!(stage(&runner, 0), tried_this_turn(&runner));
    assert!(!holds(runner.state(), P1, "Negate"));
    assert!(pool(runner.state(), P1).is_empty());

    let mut scenario = table(2);
    let memnite = scenario.add_real_card(P0, "Memnite", Zone::Hand, db());
    let ring = scenario.add_real_card(P0, "Sol Ring", Zone::Hand, db());
    scenario.add_basic_land(P0, ManaColor::White);
    let mut runner = start(scenario, &[answer(0, "Negate", EventAim::BestTarget)]);
    cast_and_pass(&mut runner, memnite);
    assert_eq!(stage(&runner, 0), tried_this_turn(&runner));
    until_resolved(&mut runner);
    cast_and_pass(&mut runner, ring);
    dealt(&runner, 0);
    assert_eq!(answered(&runner, 0), Some(ring));
}

/// Guttersnipe: "Whenever you cast an instant or sorcery spell, this creature deals 2 damage to
/// each opponent."
#[test]
fn triggers_go_first() {
    let mut scenario = table(2);
    scenario.add_real_card(P0, "Guttersnipe", Zone::Battlefield, db());
    let bolt = scenario.add_real_card(P0, "Lightning Bolt", Zone::Hand, db());
    scenario.add_basic_land(P0, ManaColor::Red);
    let mut runner = start(scenario, &[answer(0, "Counterspell", EventAim::BestTarget)]);
    runner.cast(bolt).target_player(P1).commit();
    pass(&mut runner);
    assert_eq!(runner.state().stack.len(), 2);
    assert_draws_nothing(&runner, "the trigger is above the spell");

    pass_until(&mut runner, |state| {
        state.stack.len() == 1 && state.waiting_for == WaitingFor::Priority { player: P1 }
    });
    dealt(&runner, 0);
    assert_eq!(answered(&runner, 0), Some(bolt));
}

/// Empty the Warrens has storm: its copy goes above it, and nobody cast that one.
#[test]
fn a_copy_of_a_spell_draws_nothing() {
    let mut scenario = table(2);
    let memnite = scenario.add_real_card(P0, "Memnite", Zone::Hand, db());
    let warrens = scenario.add_real_card(P0, "Empty the Warrens", Zone::Hand, db());
    for _ in 0..4 {
        scenario.add_basic_land(P0, ManaColor::Red);
    }
    let mut runner = start(scenario, &[]);
    runner.cast(memnite).resolve();
    let events = [answer(0, "Counterspell", EventAim::BestTarget)];
    runner.state_mut().scheduled_events = resolve_events(db(), &events).into_iter().collect();

    runner.cast(warrens).commit();
    pass_until(&mut runner, |state| {
        state.stack.len() == 2
            && state
                .stack
                .iter()
                .all(|entry| matches!(entry.kind, StackEntryKind::Spell { .. }))
            && state.waiting_for == WaitingFor::Priority { player: P1 }
    });
    assert_draws_nothing(&runner, "a copy");
    pass_until(&mut runner, |state| {
        state.stack.len() == 1 && state.waiting_for == WaitingFor::Priority { player: P1 }
    });
    dealt(&runner, 0);
    assert_eq!(answered(&runner, 0), Some(warrens));
}

/// Three opponents, and the player casts on the second one's turn: that one has priority before
/// the opponent whose turn comes after the player's.
#[test]
fn the_next_opponent_in_turn_order_answers() {
    let mut scenario = table(4);
    scenario.add_real_card(P0, "Guttersnipe", Zone::Battlefield, db());
    let bolt = scenario.add_real_card(P0, "Lightning Bolt", Zone::Hand, db());
    scenario.add_basic_land(P0, ManaColor::Red);
    let mut runner = start(scenario, &[answer(1, "Counterspell", EventAim::BestTarget)]);
    to_main_phase_of(&mut runner, P2);
    pass_until(&mut runner, |state| {
        state.waiting_for == WaitingFor::Priority { player: P0 }
    });
    runner.cast(bolt).target_player(P3).commit();
    for player in [P2, P3] {
        pass_until(&mut runner, |state| {
            state.stack.len() == 1 && state.waiting_for == WaitingFor::Priority { player }
        });
        assert_eq!(stage(&runner, 0), NEVER_TRIED);
    }
    pass_until(&mut runner, |state| {
        state.waiting_for == WaitingFor::Priority { player: P1 }
    });
    assert_eq!(dealt(&runner, 0).0, P1);
}

/// On the opponent's own turn it has priority again after the spell: the card is gone by then.
#[test]
fn an_uncast_answer_goes_away() {
    let mut scenario = table(2);
    scenario.add_real_card(P0, "Upwelling", Zone::Battlefield, db());
    let bolt = scenario.add_real_card(P0, "Lightning Bolt", Zone::Hand, db());
    scenario.add_basic_land(P0, ManaColor::Red);
    let mut runner = start(scenario, &[answer(1, "Counterspell", EventAim::BestTarget)]);
    to_main_phase_of(&mut runner, P1);
    pass(&mut runner);
    runner.cast(bolt).target_player(P1).commit();
    pass(&mut runner);
    let card = dealt(&runner, 0).1;

    pass(&mut runner);
    let state = runner.state();
    assert!(state.stack.is_empty());
    assert_eq!(state.waiting_for, WaitingFor::Priority { player: P1 });
    assert_eq!(stage(&runner, 0), tried_this_turn(&runner));
    assert!(!state.objects.contains_key(&card));
    assert!(pool(state, P1).is_empty());
}

/// "Resolve all" and "until the stack is empty".
const OVER_THE_WHOLE_STACK: [GameAction; 2] = [
    GameAction::BeginResolveAll {
        max_resolutions: 0,
        scope: ResolveAllScope::Own,
    },
    GameAction::SetAutoPass {
        mode: AutoPassRequest::UntilStackEmpty,
    },
];

/// They pass for an opponent that has nothing to do, which the one about to be dealt a card only
/// seems to be.
#[test]
fn passing_over_the_whole_stack_does_not_skip_it() {
    for everything in OVER_THE_WHOLE_STACK {
        let (scenario, commander) = commander_to_cast(4);
        let mut runner = start(scenario, &[answer(0, "Counterspell", EventAim::Commander)]);
        runner.cast(commander).commit();
        runner
            .act(everything.clone())
            .expect("the player can pass over the stack");
        assert_eq!(
            runner.state().waiting_for,
            WaitingFor::Priority { player: P1 },
            "{everything:?}"
        );
        let card = dealt(&runner, 0).1;
        announce(&mut runner, card);
        pass_until(&mut runner, |state| {
            state.waiting_for == WaitingFor::Priority { player: P0 }
        });
        assert_eq!(runner.state().stack.len(), 2, "the player can answer it");
    }
}

/// Negate can't be dealt against a creature. The opponent then passes once, and the rest goes by
/// itself, as without an event.
#[test]
fn passing_over_the_whole_stack_goes_on_when_no_card_is_dealt() {
    for everything in OVER_THE_WHOLE_STACK {
        let (scenario, commander) = commander_to_cast(4);
        let mut runner = start(scenario, &[answer(0, "Negate", EventAim::Commander)]);
        runner.cast(commander).commit();
        runner
            .act(everything.clone())
            .expect("the player can pass over the stack");
        assert_eq!(
            runner.state().waiting_for,
            WaitingFor::Priority { player: P1 },
            "{everything:?}"
        );
        assert_eq!(stage(&runner, 0), tried_this_turn(&runner));
        assert!(!holds(runner.state(), P1, "Negate"));

        pass(&mut runner);
        let state = runner.state();
        assert!(state.battlefield.contains(&commander), "{everything:?}");
        assert!(state.stack.is_empty());
        assert_eq!(state.waiting_for, WaitingFor::Priority { player: P0 });
        assert!(state.auto_pass.is_empty(), "{everything:?} is over");
        assert!(state.stack_resolution_session.is_none(), "{everything:?}");
    }
}

/// Trial // Error: only the second half counters a spell, and only a multicolored one.
#[test]
fn the_other_half_of_a_card_can_be_the_answer() {
    let against = |card: &str, colors: &[ManaColor]| {
        let mut scenario = table(2);
        let spell = scenario.add_real_card(P0, card, Zone::Hand, db());
        for color in colors {
            scenario.add_basic_land(P0, *color);
        }
        let mut runner = start(scenario, &[answer(0, "Trial", EventAim::BestTarget)]);
        runner.cast(spell).target_player(P1).commit();
        pass(&mut runner);
        runner
    };
    let runner = against("Lightning Bolt", &[ManaColor::Red]);
    assert_eq!(stage(&runner, 0), tried_this_turn(&runner));

    let runner = against("Lightning Helix", &[ManaColor::Red, ManaColor::White]);
    assert_eq!(dealt_face(&runner, 0), EventFace::Other);
    assert_eq!(
        pool(runner.state(), P1),
        mana(&[(ManaType::Blue, 1), (ManaType::Black, 1)])
    );
}

#[test]
fn cards_are_checked_for_their_timing() {
    use EventCardCheck::{CannotAnswerSpells, CannotBeCast, MayPlayWrongly, Ready, Unknown};
    let expected = [
        ("Counterspell", Ready),
        ("Mana Leak", Ready),
        ("Negate", Ready),
        // One of its modes counters a spell.
        ("Cryptic Command", Ready),
        // "Return target spell or creature to its owner's hand."
        ("Unsubstantiate", Ready),
        // It answers a spell, but the engine doesn't know all of its discounts.
        ("Geistlight Snare", MayPlayWrongly),
        ("Wrath of God", CannotAnswerSpells),
        ("Swords to Plowshares", CannotAnswerSpells),
        // It counters an ability.
        ("Stifle", CannotAnswerSpells),
        ("Rath of God", Unknown),
        ("Bojuka Bog", CannotBeCast),
    ];
    for aim in [EventAim::BestTarget, EventAim::Commander] {
        let checked = expected.map(|(name, _)| {
            (
                name,
                check_event_card(db(), name, aim, EventTiming::InResponse),
            )
        });
        assert_eq!(checked, expected, "{aim:?}");
    }

    let requests = ["Counterspell", "Wrath of God"].map(|card| {
        [
            event(3, card, EventAim::BestTarget),
            answer(3, card, EventAim::BestTarget),
        ]
    });
    assert_eq!(
        unplayable_event_cards(db(), requests.as_flattened()),
        ["Counterspell", "Wrath of God"],
        "each in one of its two rows"
    );
}

/// Whichever half the event would cast has to do the job. On its own turn that is the second one
/// only for the commander, and only if the first can't hit it.
#[test]
fn both_halves_of_a_card_are_checked() {
    use EventCardCheck::{CannotAnswerSpells, OnlyAnswersSpells, Ready};
    let expected = [
        // Counter target noncreature spell // Destroy target nonblack creature
        ("Spite", [OnlyAnswersSpells, Ready, Ready]),
        ("Malice", [Ready, Ready, Ready]),
        // Copy target instant or sorcery spell // X damage to any target
        ("Expansion", [OnlyAnswersSpells, Ready, Ready]),
        // Return creatures blocking or blocked by target creature // Counter a multicolored spell
        ("Trial", [Ready, Ready, Ready]),
        // A creature // 2 damage to any target
        ("Bonecrusher Giant", [Ready, Ready, CannotAnswerSpells]),
        // One half only, and it answers spells
        (
            "Counterspell",
            [OnlyAnswersSpells, OnlyAnswersSpells, Ready],
        ),
    ];
    let checked = expected.map(|(name, _)| {
        let check = |aim, timing| check_event_card(db(), name, aim, timing);
        (
            name,
            [
                check(EventAim::BestTarget, EventTiming::OwnTurn),
                check(EventAim::Commander, EventTiming::OwnTurn),
                check(EventAim::BestTarget, EventTiming::InResponse),
            ],
        )
    });
    assert_eq!(checked, expected);

    let requests = [EventAim::BestTarget, EventAim::Commander].map(|aim| event(3, "Spite", aim));
    assert_eq!(unplayable_event_cards(db(), &requests), ["Spite"]);
}

/// The timing and the answered spell are saved, and left out for an event on its own turn.
#[test]
fn the_timing_is_saved() {
    let own = event(3, "Wrath of God", EventAim::BestTarget);
    let json = serde_json::json!({ "after_turn": 3, "card": "Wrath of God", "aim": "BestTarget" });
    assert_eq!(serde_json::to_value(&own).unwrap(), json);
    assert_eq!(
        serde_json::from_value::<ScheduledEventRequest>(json).unwrap(),
        own
    );
    let counter = answer(0, "Counterspell", EventAim::Commander);
    let json = serde_json::json!({
        "after_turn": 0, "card": "Counterspell", "aim": "Commander", "timing": "InResponse"
    });
    assert_eq!(serde_json::to_value(&counter).unwrap(), json);
    assert_eq!(
        serde_json::from_value::<ScheduledEventRequest>(json).unwrap(),
        counter
    );

    let mut runner = start(table(2), &[event(1, "Wrath of God", EventAim::BestTarget)]);
    to_main_phase_of(&mut runner, P1);
    let saved = serde_json::to_value(&runner.state().scheduled_events[0]).unwrap();
    assert_eq!(saved["stage"]["type"], "Dealt");
    assert_eq!(saved.get("timing"), None);
    assert_eq!(saved["stage"].get("answers"), None);

    let (scenario, commander) = commander_to_cast(2);
    let mut runner = start(scenario, &[counter]);
    cast_and_pass(&mut runner, commander);
    let mut restored = GameRunner::from_state(restore(&save(&runner)).expect("the save loads"));
    assert_eq!(
        restored.state().scheduled_events,
        runner.state().scheduled_events
    );
    let card = dealt(&restored, 0).1;
    announce(&mut restored, card);
    assert!(matches!(stage(&restored, 0), EventStage::Played { .. }));
}
