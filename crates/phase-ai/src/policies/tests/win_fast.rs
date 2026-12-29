//! A bot that tests its own deck plays like someone who wants to win fast.
//!
//! The boards are made up and parse printed Oracle texts. Every test asks the scored path
//! that the chooser samples from, with the settings of the tested deck. The opponent has a
//! few lands and does nothing, as in those games, unless the test says otherwise.

use engine::ai_support::candidate_actions;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::GameState;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard};
use engine::types::phase::Phase;

use crate::config::{create_config, AiConfig, AiDifficulty, Platform};
use crate::search::score_candidates;

/// More than this and the bot does it in practically every game.
const NEARLY_ALWAYS: f64 = 0.95;
const NEARLY_NEVER: f64 = 0.05;

/// How the tested deck is played.
fn seat() -> AiConfig {
    create_config(AiDifficulty::Easy, Platform::Native)
        .into_measurement(1)
        .winning_fast()
}

/// How likely the bot picks an action that `is_it` accepts.
fn chance(state: &GameState, is_it: impl Fn(&GameAction) -> bool) -> f64 {
    let config = seat();
    let scored = score_candidates(state, P0, &config);
    let best = scored
        .iter()
        .map(|(_, score)| *score)
        .fold(f64::NEG_INFINITY, f64::max);
    let weight = |score: f64| ((score - best) / config.temperature).exp();
    let total: f64 = scored.iter().map(|(_, score)| weight(*score)).sum();
    scored
        .iter()
        .filter(|(action, _)| is_it(action))
        .map(|(_, score)| weight(*score) / total)
        .sum()
}

fn offers(state: &GameState, is_it: impl Fn(&GameAction) -> bool) -> bool {
    candidate_actions(state)
        .iter()
        .any(|candidate| is_it(&candidate.action))
}

fn casts(spell: ObjectId) -> impl Fn(&GameAction) -> bool {
    move |action| matches!(action, GameAction::CastSpell { object_id, .. } if *object_id == spell)
}

fn activates(source: ObjectId) -> impl Fn(&GameAction) -> bool {
    move |action| matches!(action, GameAction::ActivateAbility { source_id, .. } if *source_id == source)
}

fn green(generic: u32) -> ManaCost {
    ManaCost::Cost {
        generic,
        shards: vec![ManaCostShard::Green],
    }
}

/// The bot's third turn, in `phase`, with that many Forests and a full library.
fn board(phase: Phase, forests: usize) -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(phase);
    for _ in 0..forests {
        scenario.add_basic_land(P0, ManaColor::Green);
    }
    for player in [P0, P1] {
        for _ in 0..30 {
            scenario.add_card_to_library_top(player, "Unknown Card");
        }
    }
    for _ in 0..3 {
        scenario.add_basic_land(P1, ManaColor::White);
    }
    scenario
}

fn begin(scenario: GameScenario, own_turn: u32) -> GameRunner {
    let mut runner = scenario.build();
    let state = runner.state_mut();
    state.players[usize::from(P0.0)].turns_taken = own_turn;
    state.turn_number = 2 * own_turn - 1;
    runner
}

fn creature(scenario: &mut GameScenario, name: &str, generic: u32) -> ObjectId {
    let size = generic as i32 + 1;
    scenario
        .add_creature_to_hand(P0, name, size, size)
        .with_mana_cost(green(generic))
        .id()
}

fn spell(scenario: &mut GameScenario, name: &str, oracle: &str, generic: u32) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, name, true, oracle)
        .with_mana_cost(green(generic))
        .id()
}

// ---- Cards before abilities ----

const TOKEN_LAND: &str = "{3}, {T}: Create a 1/1 green Saproling creature token.";

#[test]
fn a_spell_in_hand_gets_the_mana_before_an_ability_does() {
    let mut scenario = board(Phase::PreCombatMain, 5);
    let land = scenario
        .add_land_from_oracle(P0, "Token Land", TOKEN_LAND)
        .id();
    let bear = creature(&mut scenario, "Big Bear", 3);
    let runner = begin(scenario, 6);
    assert!(offers(runner.state(), activates(land)), "reach guard");
    let chance = chance(runner.state(), casts(bear));
    assert!(chance > NEARLY_ALWAYS, "{chance}");
}

#[test]
fn mana_is_not_spent_before_the_main_phase_while_a_card_could_use_it() {
    for phase in [Phase::Upkeep, Phase::Draw] {
        let mut scenario = board(phase, 5);
        let land = scenario
            .add_land_from_oracle(P0, "Token Land", TOKEN_LAND)
            .id();
        creature(&mut scenario, "Big Bear", 3);
        let draw = spell(&mut scenario, "Quick Study", "Draw two cards.", 2);
        let runner = begin(scenario, 6);
        assert!(offers(runner.state(), activates(land)), "reach guard");
        assert!(offers(runner.state(), casts(draw)), "reach guard");
        let chance = chance(runner.state(), |action| {
            activates(land)(action) || casts(draw)(action)
        });
        assert!(chance < NEARLY_NEVER, "{phase:?}: {chance}");
    }
}

/// With nothing in hand the mana still waits for the card of the turn.
#[test]
fn mana_waits_for_the_card_that_is_yet_to_be_drawn() {
    let mut scenario = board(Phase::Upkeep, 5);
    let land = scenario
        .add_land_from_oracle(P0, "Token Land", TOKEN_LAND)
        .id();
    let runner = begin(scenario, 6);
    assert!(offers(runner.state(), activates(land)), "reach guard");
    let chance = chance(runner.state(), activates(land));
    assert!(chance < NEARLY_NEVER, "{chance}");
}

/// Its own spell is on the stack: what the ability brings can wait until that resolves, and
/// then another spell may need the mana.
#[test]
fn mana_is_not_spent_while_an_own_spell_has_yet_to_resolve() {
    let mut scenario = board(Phase::PreCombatMain, 8);
    let land = scenario
        .add_land_from_oracle(P0, "Token Land", TOKEN_LAND)
        .id();
    let bear = creature(&mut scenario, "Bear", 2);
    creature(&mut scenario, "Big Bear", 3);
    let mut runner = begin(scenario, 6);
    runner.cast(bear).commit();
    let state = runner.state();
    assert!(
        !state.stack.is_empty() && offers(state, activates(land)),
        "reach guard"
    );
    let chance = chance(state, activates(land));
    assert!(chance < NEARLY_NEVER, "{chance}");
}

#[test]
fn an_x_spell_takes_what_the_others_leave() {
    let mut scenario = board(Phase::PreCombatMain, 5);
    let hydra = scenario
        .add_creature_to_hand_from_oracle(
            P0,
            "Made-up Hydra",
            0,
            0,
            "This creature enters with X +1/+1 counters on it.",
        )
        .with_mana_cost(ManaCost::Cost {
            generic: 0,
            shards: vec![ManaCostShard::X, ManaCostShard::Green],
        })
        .id();
    let bear = creature(&mut scenario, "Big Bear", 3);
    let runner = begin(scenario, 6);
    assert!(offers(runner.state(), casts(hydra)), "reach guard");
    let bear = chance(runner.state(), casts(bear));
    assert!(bear > NEARLY_ALWAYS, "{bear}");
}

#[test]
fn the_spells_that_use_more_of_the_mana_come_first() {
    // Two and three use all five; four leaves one that nothing can use.
    let mut scenario = board(Phase::PreCombatMain, 5);
    creature(&mut scenario, "Small Bear", 1);
    creature(&mut scenario, "Bear", 2);
    let four = creature(&mut scenario, "Big Bear", 3);
    let runner = begin(scenario, 6);
    assert!(offers(runner.state(), casts(four)), "reach guard");
    let four = chance(runner.state(), casts(four));
    assert!(four < NEARLY_NEVER, "{four}");

    // Of one spell for all the mana and one for a part of it, the first.
    let mut scenario = board(Phase::PreCombatMain, 5);
    creature(&mut scenario, "Bear", 2);
    let five = creature(&mut scenario, "Great Bear", 4);
    let runner = begin(scenario, 6);
    let five = chance(runner.state(), casts(five));
    assert!(five > NEARLY_ALWAYS, "{five}");
}

#[test]
fn mana_makers_and_extra_land_drops_come_first_in_the_first_turns() {
    type MakesMana = fn(&mut GameScenario) -> ObjectId;
    let makers: [(&str, MakesMana); 4] = [
        ("a rock", |scenario| {
            scenario
                .add_artifact_to_hand_from_oracle(P0, "Rock", "{T}: Add {G}.")
                .with_mana_cost(green(1))
                .id()
        }),
        ("a creature", |scenario| {
            scenario
                .add_creature_to_hand_from_oracle(P0, "Elf", 1, 1, "{T}: Add {G}.")
                .with_mana_cost(green(0))
                .id()
        }),
        ("a land search", |scenario| {
            spell(
                scenario,
                "Growth",
                "Search your library for a basic land card, put that card onto the battlefield tapped, then shuffle.",
                1,
            )
        }),
        ("a land drop", |scenario| {
            scenario
                .add_enchantment_to_hand_from_oracle(
                    P0,
                    "Explorer",
                    "You may play an additional land on each of your turns.",
                )
                .with_mana_cost(green(0))
                .id()
        }),
    ];
    for (what, maker) in makers {
        let mut scenario = board(Phase::PreCombatMain, 3);
        let maker = maker(&mut scenario);
        creature(&mut scenario, "Bear", 2);
        let runner = begin(scenario, 3);
        let early = chance(runner.state(), casts(maker));
        assert!(early > NEARLY_ALWAYS, "{what}: {early}");
    }
}

#[test]
fn nothing_is_held_back_for_an_opponent_who_does_nothing() {
    let score = |instant: Option<(&str, &str)>, own_creatures: usize| {
        let mut scenario = board(Phase::PreCombatMain, 4);
        for _ in 0..own_creatures {
            scenario.add_vanilla(P0, 2, 2);
        }
        // Six lands and seven cards: enough for a board wipe, as far as anyone can tell.
        for _ in 0..3 {
            scenario.add_basic_land(P1, ManaColor::White);
        }
        for _ in 0..7 {
            scenario.add_card_to_hand(P1, "Unknown Card");
        }
        let bear = creature(&mut scenario, "Big Bear", 3);
        if let Some((name, oracle)) = instant {
            spell(&mut scenario, name, oracle, 1);
        }
        let runner = begin(scenario, 6);
        let of = |action: &dyn Fn(&GameAction) -> bool| {
            score_candidates(runner.state(), P0, &seat())
                .into_iter()
                .find(|(candidate, _)| action(candidate))
                .map(|(_, score)| score)
                .expect("the move is offered")
        };
        of(&casts(bear)) - of(&|action| *action == GameAction::PassPriority)
    };
    let alone = score(None, 0);
    for instant in [
        SHELTER,
        ("Murder", "Destroy target creature."),
        ("Cancel", "Counter target spell."),
    ] {
        assert_eq!(score(Some(instant), 0), alone, "{}", instant.0);
    }
    assert!(score(None, 4) >= alone, "a wide board is no reason to wait");
}

#[test]
fn the_land_comes_before_the_spells_that_its_mana_could_pay() {
    let mut scenario = board(Phase::PreCombatMain, 3);
    // Two lands, so that the choice between them is open.
    scenario.add_land_to_hand(P0, "Forest").as_basic();
    scenario.add_land_to_hand(P0, "Plains").as_basic();
    creature(&mut scenario, "Bear", 2);
    let four = creature(&mut scenario, "Big Bear", 3);
    let runner = begin(scenario, 4);
    assert!(!offers(runner.state(), casts(four)), "reach guard");
    let land = chance(runner.state(), |action| {
        matches!(action, GameAction::PlayLand { .. })
    });
    assert!(land > NEARLY_ALWAYS, "{land}");
}

// ---- Fetch lands ----

#[test]
fn a_land_that_fetches_a_tapped_one_is_used_at_once_but_after_the_spells() {
    for (what, oracle) in [
        ("for the tap", "{T}, Sacrifice this land: Search your library for a basic land card, put it onto the battlefield tapped, then shuffle."),
        ("for mana", "{2}, {T}, Sacrifice this land: Search your library for up to two basic land cards, put them onto the battlefield tapped, then shuffle."),
    ] {
        let mut scenario = board(Phase::PreCombatMain, 4);
        let fetch = scenario.add_land_from_oracle(P0, "Wilds", oracle).id();
        scenario.add_land_to_library_top(P0, "Forest").as_basic();
        let runner = begin(scenario, 6);
        assert!(offers(runner.state(), activates(fetch)), "reach guard: {what}");
        let at_once = chance(runner.state(), activates(fetch));
        assert!(at_once > NEARLY_ALWAYS, "{what}: {at_once}");
    }
}

// ---- Answers and protection wait for a reason ----

const SHELTER: (&str, &str) = (
    "Made-up Shelter",
    "Creatures you control gain hexproof and indestructible until end of turn.",
);
