//! A bot that tests its own deck plays like someone who wants to win fast.
//!
//! The boards are made up and parse printed Oracle texts. Every test asks the scored path
//! that the chooser samples from, with the settings of the tested deck. The opponent has a
//! few lands and does nothing, as in those games, unless the test says otherwise.

use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;

use engine::ai_support::candidate_actions;
use engine::game::engine::apply_as_current;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::format::FormatConfig;
use engine::types::game_state::{GameState, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use rand::rngs::StdRng;
use rand::SeedableRng;

use crate::auto_play::run_ai_action;
use crate::config::{create_config, AiConfig, AiDifficulty, Platform};
use crate::search::score_candidates;
use crate::session::AiSession;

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

fn x_and_green() -> ManaCost {
    ManaCost::Cost {
        generic: 0,
        shards: vec![ManaCostShard::X, ManaCostShard::Green],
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
fn an_ability_gets_the_mana_that_no_spell_in_hand_can_use() {
    // Nothing in hand, a spell that costs too much, and one that finds nothing to do.
    for hand in [None, Some(("Huge Bear", 8)), Some(("Murder", 0))] {
        let mut scenario = board(Phase::PreCombatMain, 5);
        let land = scenario
            .add_land_from_oracle(P0, "Token Land", TOKEN_LAND)
            .id();
        match hand {
            Some((name, 0)) => {
                spell(&mut scenario, name, "Destroy target creature.", 1);
            }
            Some((name, cost)) => {
                creature(&mut scenario, name, cost);
            }
            None => {}
        }
        let runner = begin(scenario, 6);
        let chance = chance(runner.state(), activates(land));
        assert!(chance > NEARLY_ALWAYS, "{hand:?}: {chance}");
    }
}

/// What X can be isn't known before the cost is paid, so the ability must not read as empty.
#[test]
fn mana_that_nothing_else_uses_goes_into_an_ability_with_x() {
    for token_land in [false, true] {
        let mut scenario = board(Phase::PreCombatMain, 5);
        let engine = scenario
            .add_enchantment_from_oracle(
                P0,
                "Charge Engine",
                "{X}: Put X charge counters on this enchantment.",
            )
            .id();
        let land = token_land.then(|| {
            scenario
                .add_land_from_oracle(P0, "Token Land", TOKEN_LAND)
                .id()
        });
        let runner = begin(scenario, 6);
        assert!(offers(runner.state(), activates(engine)), "reach guard");
        // An ability with a price of its own comes first, X takes the rest.
        let first = land.unwrap_or(engine);
        let chance = chance(runner.state(), activates(first));
        assert!(chance > NEARLY_ALWAYS, "{token_land}: {chance}");
    }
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

#[test]
fn an_ability_that_brings_a_card_comes_before_one_that_finds_nothing() {
    for (useful, expected) in [(true, 1.0), (false, 0.0)] {
        let mut scenario = board(Phase::PreCombatMain, 3);
        let pointless = scenario
            .add_artifact_from_oracle(
                P0,
                "Ward Breaker",
                "{2}: Permanents your opponents control lose hexproof until end of turn.",
            )
            .id();
        let useful = useful.then(|| {
            scenario
                .add_artifact_from_oracle(
                    P0,
                    "Old Atlas",
                    "{2}, {T}, Sacrifice this artifact: Search your library for a land card, \
                     put it into your hand, then shuffle.",
                )
                .id()
        });
        let runner = begin(scenario, 6);
        assert!(offers(runner.state(), activates(pointless)), "reach guard");
        let pointless = chance(runner.state(), activates(pointless));
        assert!(pointless < NEARLY_NEVER, "{pointless}");
        let useful = useful.map_or(0.0, |useful| chance(runner.state(), activates(useful)));
        assert!((useful - expected).abs() < NEARLY_NEVER, "{useful}");
    }
}

/// Three more power this turn is worth more than a creature that attacks in the next.
#[test]
fn a_strong_weapon_is_picked_up_before_the_next_spell() {
    for (bonus, armed) in [(3, true), (1, false)] {
        let mut scenario = board(Phase::PreCombatMain, 3);
        scenario.add_creature(P0, "Made-up Recruit", 2, 2);
        let sword = scenario
            .add_artifact_from_oracle(
                P0,
                "Long Sword",
                &format!("Equipped creature gets +{bonus}/+{bonus}.\nEquip {{2}}"),
            )
            .with_subtypes(vec!["Equipment"])
            .id();
        let bear = creature(&mut scenario, "Bear", 2);
        let runner = begin(scenario, 6);
        assert!(offers(runner.state(), activates(sword)), "reach guard");
        let first = chance(runner.state(), |action| {
            if armed {
                activates(sword)(action)
            } else {
                casts(bear)(action)
            }
        });
        assert!(first > NEARLY_ALWAYS, "+{bonus}: {first}");
    }
}

/// The only creature that attacks can't be aimed at, so the wall would get the sword.
#[test]
fn a_weapon_that_no_attacker_can_get_does_not_come_before_a_spell() {
    for (keyword, armed) in [("Shroud", false), ("Vigilance", true)] {
        let mut scenario = board(Phase::PreCombatMain, 3);
        scenario.add_creature_from_oracle(P0, "Made-up Recruit", 2, 2, keyword);
        scenario.add_creature_from_oracle(P0, "Great Wall", 0, 20, "Defender");
        let sword = scenario
            .add_artifact_from_oracle(P0, "Long Sword", "Equipped creature gets +3/+3.\nEquip {2}")
            .with_subtypes(vec!["Equipment"])
            .id();
        let bear = creature(&mut scenario, "Bear", 2);
        let runner = begin(scenario, 6);
        assert!(offers(runner.state(), activates(sword)), "reach guard");
        let first = if armed {
            chance(runner.state(), activates(sword))
        } else {
            chance(runner.state(), casts(bear))
        };
        assert!(first > NEARLY_ALWAYS, "{keyword}: {first}");
    }
}

const TOKEN_ROCK: &str = "{2}, {T}: Create a 1/1 green Saproling creature token.";

/// The bonus is one for each Cave, only the creatures that attack this turn have any use
/// for it, and only before they do.
#[test]
fn a_bonus_that_nobody_gets_is_not_paid_for() {
    let hymn = "{3}: Other creatures you control get +X/+X until end of turn, where X is the \
                number of Caves you control.";
    for (caves, attackers, phase, expected) in [
        (2, 1, Phase::PreCombatMain, true),
        (0, 1, Phase::PreCombatMain, false),
        (2, 0, Phase::PreCombatMain, false),
        (2, 1, Phase::PostCombatMain, false),
        (2, 1, Phase::End, false),
    ] {
        let mut scenario = board(phase, 4);
        for _ in 0..caves {
            scenario
                .add_land(P0, "Deep Hole")
                .with_subtypes(vec!["Cave"]);
        }
        let bard = scenario
            .add_creature_from_oracle(P0, "Made-up Bard", 1, 1, hymn)
            .id();
        for _ in 0..attackers {
            scenario.add_creature(P0, "Own Ogre", 3, 3);
        }
        let runner = begin(scenario, 6);
        assert!(offers(runner.state(), activates(bard)), "reach guard");
        let chance = chance(runner.state(), activates(bard));
        let case = format!("{caves} caves, {attackers} attackers, {phase:?}: {chance}");
        assert_eq!(chance > 0.5, expected, "{case}");
        assert_eq!(chance < NEARLY_NEVER, !expected, "{case}");
    }
}

/// One mana in the pool is spent on what costs one, and doesn't open all the lands.
#[test]
fn floating_mana_in_the_upkeep_only_pays_for_what_it_covers_alone() {
    for (cost, expected) in [(1, true), (3, false)] {
        let mut scenario = board(Phase::Upkeep, 5);
        let text = format!("{{{cost}}}, {{T}}: Create a 1/1 green Saproling creature token.");
        let rock = scenario
            .add_artifact_from_oracle(P0, "Token Rock", &text)
            .id();
        let mut runner = begin(scenario, 6);
        runner.state_mut().players[usize::from(P0.0)]
            .mana_pool
            .add(ManaUnit::new(
                ManaType::Colorless,
                ObjectId(0),
                false,
                Vec::new(),
            ));
        assert!(offers(runner.state(), activates(rock)), "reach guard");
        let chance = chance(runner.state(), activates(rock));
        assert_eq!(chance > NEARLY_NEVER, expected, "{cost}: {chance}");
    }
}

/// It comes back to the hand and can be played again, so nothing is given up.
#[test]
fn a_land_that_goes_back_to_the_hand_for_another_brings_a_card() {
    let mut scenario = board(Phase::PreCombatMain, 3);
    let gate = scenario
        .add_land_from_oracle(
            P0,
            "Winding Path",
            "{2}, {T}, Return this land to its owner's hand: Search your library for a Cave card, \
             put it onto the battlefield, then shuffle.",
        )
        .id();
    let rock = scenario
        .add_artifact_from_oracle(P0, "Token Rock", TOKEN_ROCK)
        .id();
    let runner = begin(scenario, 6);
    assert!(offers(runner.state(), activates(rock)), "reach guard");
    let chance = chance(runner.state(), activates(gate));
    assert!(chance > NEARLY_ALWAYS, "{chance}");
}

/// "You may put an artifact card from your hand onto the battlefield."
#[test]
fn a_free_ability_is_not_used_while_it_finds_nothing() {
    for artifacts in [0, 1] {
        let mut scenario = board(Phase::PreCombatMain, 1);
        let smith = scenario
            .add_creature_from_oracle(
                P0,
                "Made-up Smith",
                1,
                1,
                "{T}: You may put an artifact card from your hand onto the battlefield.",
            )
            .id();
        scenario.add_card_to_hand(P0, "Unknown Card");
        for _ in 0..artifacts {
            scenario
                .add_artifact_to_hand_from_oracle(P0, "Great Engine", "{T}: Draw a card.")
                .with_mana_cost(green(7));
        }
        let runner = begin(scenario, 6);
        assert!(offers(runner.state(), activates(smith)), "reach guard");
        let chance = chance(runner.state(), activates(smith));
        assert_eq!(
            chance > NEARLY_ALWAYS,
            artifacts == 1,
            "{artifacts}: {chance}"
        );
        assert_eq!(
            chance < NEARLY_NEVER,
            artifacts == 0,
            "{artifacts}: {chance}"
        );
    }
}

/// Its creature grows with each red mana that stays, so an ability with X must not take it.
#[test]
fn an_ability_with_x_does_not_take_the_mana_that_a_creature_grows_with() {
    let keeps = "You don't lose unspent red mana as steps and phases end.";
    let grows = "Made-up Hoarder gets +1/+1 for each unspent red mana you have.";
    for (text, phase, expected) in [
        (format!("{keeps}\n{grows}"), Phase::PreCombatMain, false),
        (format!("{keeps}\n{grows}"), Phase::PostCombatMain, false),
        (format!("{keeps}\n{grows}"), Phase::End, false),
        // Without a creature that grows the counters are the better use.
        (keeps.to_string(), Phase::PreCombatMain, true),
        ("Vigilance".to_string(), Phase::PreCombatMain, true),
    ] {
        let mut scenario = board(phase, 0);
        for _ in 0..5 {
            scenario.add_basic_land(P0, ManaColor::Red);
        }
        scenario.add_creature_from_oracle(P0, "Made-up Hoarder", 1, 1, &text);
        let engine = scenario
            .add_enchantment_from_oracle(
                P0,
                "Charge Engine",
                "{X}: Put X charge counters on this enchantment.",
            )
            .id();
        let runner = begin(scenario, 6);
        assert!(offers(runner.state(), activates(engine)), "reach guard");
        let chance = chance(runner.state(), activates(engine));
        assert_eq!(
            chance > NEARLY_ALWAYS,
            expected,
            "{text} {phase:?}: {chance}"
        );
        assert_eq!(
            chance < NEARLY_NEVER,
            !expected,
            "{text} {phase:?}: {chance}"
        );
    }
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
        .with_mana_cost(x_and_green())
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
        for has_a_spell in [true, false] {
            let mut scenario = board(Phase::PreCombatMain, 4);
            let fetch = scenario.add_land_from_oracle(P0, "Wilds", oracle).id();
            scenario.add_land_to_library_top(P0, "Forest").as_basic();
            let bear = has_a_spell.then(|| creature(&mut scenario, "Big Bear", 3));
            let runner = begin(scenario, 6);
            assert!(offers(runner.state(), activates(fetch)), "reach guard: {what}");
            let first = match bear {
                Some(bear) => chance(runner.state(), casts(bear)),
                None => chance(runner.state(), activates(fetch)),
            };
            assert!(first > NEARLY_ALWAYS, "{what}, a spell: {has_a_spell}: {first}");
        }
    }
}

#[test]
fn a_fetch_land_and_a_free_draw_come_before_the_spells() {
    type Helps = fn(&mut GameScenario) -> ObjectId;
    let helps: [(&str, Helps); 2] = [
        ("a fetch land", |scenario| {
            scenario
                .add_land_from_oracle(P0, "Strand", "{T}, Pay 1 life, Sacrifice this land: Search your library for a basic land card, put it onto the battlefield, then shuffle.")
                .id()
        }),
        ("a draw", |scenario| {
            scenario
                .add_artifact_from_oracle(P0, "Machine", "{T}: Draw a card.")
                .id()
        }),
    ];
    for (what, helper) in helps {
        let mut scenario = board(Phase::PreCombatMain, 3);
        let helper = helper(&mut scenario);
        scenario.add_land_to_library_top(P0, "Forest").as_basic();
        // A mana maker in an early turn: nothing else in hand is wanted more.
        scenario
            .add_artifact_to_hand_from_oracle(P0, "Rock", "{T}: Add {G}.")
            .with_mana_cost(green(1));
        let runner = begin(scenario, 3);
        let first = chance(runner.state(), activates(helper));
        assert!(first > NEARLY_ALWAYS, "{what}: {first}");
    }
}

#[test]
fn a_big_creature_attacks_before_it_is_tapped_for_its_ability() {
    for (phase, expected) in [(Phase::PreCombatMain, false), (Phase::PostCombatMain, true)] {
        let mut scenario = board(phase, 3);
        let giant = scenario
            .add_creature_from_oracle(P0, "Giant", 5, 5, "{T}: Draw a card.")
            .id();
        let runner = begin(scenario, 6);
        assert!(offers(runner.state(), activates(giant)), "reach guard");
        let used = chance(runner.state(), activates(giant));
        assert_eq!(used > 0.5, expected, "{phase:?}: {used}");
    }
}

// ---- Answers and protection wait for a reason ----

const SHELTER: (&str, &str) = (
    "Made-up Shelter",
    "Creatures you control gain hexproof and indestructible until end of turn.",
);
const RESOLVE: (&str, &str) = (
    "Made-up Resolve",
    "Draw a card if an opponent has cast a blue spell this turn. Spells you control can't be countered this turn. You and creatures you control gain hexproof from blue until end of turn.",
);

#[test]
fn an_answer_waits_until_an_opponent_has_something_to_answer() {
    for (name, oracle) in [
        (
            "Made-up Uprooting",
            "Destroy target permanent. Its controller creates a 2/2 green Bear creature token.",
        ),
        (
            "Made-up Tide",
            "Return target nonland permanent you don't control to its owner's hand.",
        ),
        ("Naturalize", "Destroy target artifact or enchantment."),
        ("Bolt", "Bolt deals 3 damage to target creature."),
    ] {
        let mut scenario = board(Phase::PreCombatMain, 5);
        // Something of its own that the spell could hit.
        scenario.add_creature(P0, "Own Ogre", 3, 3);
        scenario.add_artifact_from_oracle(P0, "Own Rock", "{T}: Add {C}.");
        let answer = spell(&mut scenario, name, oracle, 1);
        let state = begin(scenario, 6);
        let chance = chance(state.state(), casts(answer));
        assert_eq!(chance, 0.0, "{name}");
    }
}

/// The attack of a bot whose opponent has no creature: nothing threatens the attackers.
fn harmless_attack(name: &str, oracle: &str) -> (GameRunner, ObjectId) {
    let mut scenario = board(Phase::PreCombatMain, 5);
    let ogre = scenario.add_creature(P0, "Own Ogre", 3, 3).id();
    let shield = spell(&mut scenario, name, oracle, 1);
    let mut runner = begin(scenario, 6);
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(ogre, engine::game::combat::AttackTarget::Player(P1))])
        .expect("the ogre attacks");
    (runner, shield)
}

#[test]
fn protection_waits_until_something_threatens_what_it_protects() {
    for (name, oracle) in [
        SHELTER,
        RESOLVE,
        (
            "Fog",
            "Prevent all combat damage that would be dealt this turn.",
        ),
    ] {
        let (runner, shield) = harmless_attack(name, oracle);
        assert!(
            offers(runner.state(), casts(shield)),
            "reach guard: {name} at {:?}",
            runner.state().phase
        );
        assert_eq!(chance(runner.state(), casts(shield)), 0.0, "{name}, attack");
        let mut scenario = board(Phase::PreCombatMain, 5);
        scenario.add_creature(P0, "Own Ogre", 3, 3);
        let shield = spell(&mut scenario, name, oracle, 1);
        let runner = begin(scenario, 6);
        assert!(offers(runner.state(), casts(shield)), "reach guard: {name}");
        let chance = chance(runner.state(), casts(shield));
        assert!(chance < NEARLY_NEVER, "{name}, main phase: {chance}");
    }
}

/// The opponent casts `theirs` with the bot's `shield` in hand; the bot has priority over it.
fn under_fire(
    theirs: (&str, &str),
    shield: (&str, &str),
    own_spell: Option<&str>,
) -> (GameRunner, ObjectId) {
    let mut scenario = board(Phase::PreCombatMain, 8);
    for _ in 0..4 {
        scenario.add_basic_land(P1, ManaColor::Blue);
    }
    scenario.add_creature(P0, "Own Ogre", 3, 3);
    scenario.add_creature(P0, "Second Ogre", 3, 3);
    let theirs = scenario
        .add_spell_to_hand_from_oracle(P1, theirs.0, true, theirs.1)
        .with_mana_cost(ManaCost::Cost {
            generic: 1,
            shards: vec![ManaCostShard::Blue],
        })
        .id();
    let shield = spell(&mut scenario, shield.0, shield.1, 1);
    let own = own_spell.map(|name| creature(&mut scenario, name, 4));
    let mut runner = begin(scenario, 6);
    if let Some(own) = own {
        runner.cast(own).commit();
    }
    runner.act(GameAction::PassPriority).expect("the bot waits");
    let mut answer = runner.cast(theirs);
    if let Some(own) = own {
        answer = answer.target_object(own);
    }
    answer.commit();
    if matches!(runner.state().waiting_for, WaitingFor::Priority { player } if player == P1) {
        runner
            .act(GameAction::PassPriority)
            .expect("the opponent waits");
    }
    assert!(
        matches!(runner.state().waiting_for, WaitingFor::Priority { player } if player == P0)
            && offers(runner.state(), casts(shield)),
        "reach guard: {:?}",
        runner.state().waiting_for
    );
    (runner, shield)
}

#[test]
fn a_board_wipe_is_answered_with_the_protection_that_waited() {
    let wipe = ("Rout", "Destroy all creatures. They can't be regenerated.");
    let (runner, shield) = under_fire(wipe, SHELTER, None);
    let chance = chance(runner.state(), casts(shield));
    assert!(chance > NEARLY_ALWAYS, "{chance}");
}

#[test]
fn a_counterspell_is_answered_with_the_protection_that_waited() {
    let counter = ("Cancel", "Counter target spell.");
    let (runner, shield) = under_fire(counter, RESOLVE, Some("Great Bear"));
    let chance = chance(runner.state(), casts(shield));
    assert!(chance > NEARLY_ALWAYS, "{chance}");
}

/// What the harmful part of a spell doesn't find can be left out, if there is another part.
#[test]
fn a_spell_is_cast_although_its_harmful_part_finds_nothing() {
    let saprolings = "Create X 1/1 green Saproling creature tokens.";
    let up_to_x = format!("Destroy up to X target artifacts. {saprolings}");
    let charge = "Target creature you control gets +X/+0 until end of turn. Then it fights up to \
                  one target creature you don't control.";
    let fixed_charge = charge.replace("+X/+0", "+3/+1");
    let feast = "Each opponent sacrifices a creature of their choice. You draw two cards.";
    let storm = "Destroy all artifacts. Create a 2/2 green Bear creature token.";
    for (text, cost, own_artifact, expected) in [
        (up_to_x.as_str(), x_and_green(), false, true),
        // Its own one is left alone.
        (up_to_x.as_str(), x_and_green(), true, true),
        (charge, x_and_green(), false, true),
        (fixed_charge.as_str(), green(2), false, true),
        (feast, green(2), false, true),
        (storm, green(2), false, true),
        // That would cost its own artifact.
        (storm, green(2), true, false),
        // The token is for whoever had the creature, and there is none.
        (
            "Destroy up to one target creature. Its controller creates a 3/3 green Beast \
             creature token.",
            green(2),
            false,
            false,
        ),
        // Nothing can be left out here: its own creature would be the target.
        (
            "Destroy target creature. You draw a card.",
            green(2),
            false,
            false,
        ),
        // One card for each of none.
        (
            "Destroy all artifacts. Draw a card for each artifact destroyed this way.",
            green(2),
            false,
            false,
        ),
    ] {
        let mut scenario = board(Phase::PreCombatMain, 5);
        scenario.add_creature(P0, "Own Ogre", 3, 3);
        if own_artifact {
            scenario.add_artifact_from_oracle(P0, "Own Stone", "{T}: Add {C}.");
        }
        let card = scenario
            .add_spell_to_hand_from_oracle(P0, "Two Parts", false, text)
            .with_mana_cost(cost)
            .id();
        let runner = begin(scenario, 6);
        let chance = chance(runner.state(), casts(card));
        assert_eq!(chance > NEARLY_ALWAYS, expected, "{text}: {chance}");
        assert_eq!(chance < NEARLY_NEVER, !expected, "{text}: {chance}");
    }
}

/// The spell above with its own artifact as the only target there is.
#[test]
fn an_own_artifact_is_not_destroyed_for_want_of_another() {
    let mut scenario = board(Phase::PreCombatMain, 5);
    let stone = scenario
        .add_artifact_from_oracle(P0, "Own Stone", "{T}: Add {C}.")
        .id();
    let card = scenario
        .add_spell_to_hand_from_oracle(
            P0,
            "Two Parts",
            false,
            "Destroy up to one target artifact. Create a 2/2 green Bear creature token.",
        )
        .with_mana_cost(green(1))
        .id();
    let mut runner = begin(scenario, 6);
    runner
        .act(GameAction::CastSpell {
            object_id: card,
            card_id: runner.state().objects[&card].card_id,
            targets: vec![],
            payment_mode: Default::default(),
        })
        .expect("it can be cast");
    let its_own = |action: &GameAction| matches!(action, GameAction::ChooseTarget { target: Some(TargetRef::Object(id)) } if *id == stone);
    assert!(offers(runner.state(), its_own), "reach guard");
    let chance = chance(runner.state(), its_own);
    assert!(chance < NEARLY_NEVER, "{chance}");
}

/// The power of a target isn't known before there is one, so the draw must not read as
/// empty, neither for its worth nor for the library.
#[test]
fn cards_for_the_power_of_a_target_count_before_there_is_one() {
    for (library, expected) in [(30, true), (8, false)] {
        let mut scenario = small_library(library);
        scenario
            .add_creature(P0, "Own Ogre", 4, 4)
            .with_subtypes(vec!["Ogre"]);
        let study = scenario
            .add_spell_to_hand_from_oracle(
                P0,
                "Study of Strength",
                false,
                "Draw cards equal to the power of target Ogre you control.",
            )
            .with_mana_cost(green(3))
            .id();
        let runner = begin(scenario, 10);
        assert!(offers(runner.state(), casts(study)), "reach guard");
        let chance = chance(runner.state(), casts(study));
        assert_eq!(chance > NEARLY_ALWAYS, expected, "{library}: {chance}");
    }
}

/// What can only be paid for with a creature costs more than it says. A token is no exception:
/// once the spell is announced nothing makes sure that it is the token that goes.
#[test]
fn no_creature_is_given_up_for_the_mana_of_a_spell() {
    for (forests, is_token, expected) in [(2, false, false), (2, true, false), (4, false, true)] {
        let mut scenario = board(Phase::PreCombatMain, forests);
        scenario.add_artifact_from_oracle(P0, "Old Altar", "Sacrifice a creature: Add {G}{G}.");
        let given = scenario.add_creature(P0, "Own Ogre", 3, 3).id();
        let bear = creature(&mut scenario, "Big Bear", 3);
        let mut runner = begin(scenario, 6);
        if let Some(given) = runner.state_mut().objects.get_mut(&given) {
            given.is_token = is_token;
        }
        assert!(offers(runner.state(), casts(bear)), "reach guard");
        let chance = chance(runner.state(), casts(bear));
        assert_eq!(
            chance > NEARLY_ALWAYS,
            expected,
            "{forests} {is_token}: {chance}"
        );
        assert_eq!(
            chance < NEARLY_NEVER,
            !expected,
            "{forests} {is_token}: {chance}"
        );
    }
}

/// What the bot does until its first main phase is over. The opponent only passes.
fn play_the_main_phase(runner: &mut GameRunner) -> Vec<GameAction> {
    let passive = create_config(AiDifficulty::Passive, Platform::Native).into_measurement(1);
    let configs = HashMap::from([(P0, seat()), (P1, passive)]);
    let seats = HashSet::from([P0, P1]);
    let state = runner.state_mut();
    let session = AiSession::arc_from_game(state);
    let mut rng = StdRng::seed_from_u64(1);
    let mut done = Vec::new();
    while state.phase == Phase::PreCombatMain {
        let ControlFlow::Continue(result) =
            run_ai_action(state, &seats, &configs, &mut rng, &session)
        else {
            panic!("the bot stops at {:?}", state.waiting_for);
        };
        if result.actor == P0 {
            done.push(result.action);
        }
    }
    done
}

/// Two creatures and a token beside an altar, played out: whether the spell is paid for with
/// Forests or not cast at all, all three are still there.
#[test]
fn nothing_goes_to_the_altar_when_a_spell_is_cast() {
    for (forests, is_cast) in [(4, true), (2, false)] {
        let mut scenario = board(Phase::PreCombatMain, forests);
        scenario.add_artifact_from_oracle(P0, "Old Altar", "Sacrifice a creature: Add {G}{G}.");
        let own: Vec<ObjectId> = ["Own Ogre", "Second Ogre", "Saproling"]
            .into_iter()
            .map(|name| scenario.add_creature(P0, name, 3, 3).id())
            .collect();
        let bear = creature(&mut scenario, "Big Bear", 3);
        let mut runner = begin(scenario, 6);
        if let Some(token) = runner.state_mut().objects.get_mut(&own[2]) {
            token.is_token = true;
        }
        assert!(offers(runner.state(), casts(bear)), "reach guard");
        let done = play_the_main_phase(&mut runner);
        assert_eq!(done.iter().any(casts(bear)), is_cast, "{forests}: {done:?}");
        for id in own {
            let is_there = runner.state().battlefield.contains(&id);
            assert!(is_there, "{forests} Forests, {id:?} is gone: {done:?}");
        }
    }
}

/// Its loyalty grows, whatever else the ability finds.
#[test]
fn a_planeswalker_uses_an_ability_that_finds_nothing() {
    for ability in [
        "+1: Return up to one target Cave card from your graveyard to your hand.",
        "+1: Up to one target creature gets +2/+2 until end of turn.",
    ] {
        let mut scenario = board(Phase::PreCombatMain, 2);
        // It came this turn and can't attack.
        scenario
            .add_creature(P0, "Own Ogre", 3, 3)
            .with_summoning_sickness();
        let walker = scenario
            .add_planeswalker_from_oracle(P0, "Made-up Walker", "Jace", 4, ability)
            .id();
        let runner = begin(scenario, 6);
        assert!(offers(runner.state(), activates(walker)), "reach guard");
        let chance = chance(runner.state(), activates(walker));
        assert!(chance > NEARLY_NEVER, "{ability}: {chance}");
    }
}

/// "Mill three cards, then return a Cave card from your graveyard": it brings its own.
#[test]
fn an_ability_that_fills_the_graveyard_first_can_find_something_there() {
    let mut scenario = board(Phase::PreCombatMain, 3);
    let digger = scenario
        .add_artifact_from_oracle(
            P0,
            "Old Shovel",
            "{2}, {T}: Mill three cards, then return a Cave card from your graveyard to the \
             battlefield.",
        )
        .id();
    let runner = begin(scenario, 6);
    assert!(offers(runner.state(), activates(digger)), "reach guard");
    let chance = chance(runner.state(), activates(digger));
    assert!(chance > NEARLY_NEVER, "{chance}");
}

/// Nor for a greater X: ten Forests pay for nine.
#[test]
fn no_creature_is_given_up_for_a_greater_x() {
    let mut scenario = small_library(30);
    let text = "Create X 1/1 green Saproling creature tokens.";
    let spell = x_spell(&mut scenario, text);
    scenario.add_artifact_from_oracle(P0, "Old Altar", "Sacrifice a creature: Add {G}{G}.");
    for _ in 0..2 {
        scenario.add_creature(P0, "Own Ogre", 3, 3);
    }
    assert_eq!(chosen_x(scenario, spell), 9);
}

/// No mana is kept back for it, but when it happens to be there, two mana save the creatures.
#[test]
fn protection_that_costs_two_mana_answers_a_wipe_if_the_mana_is_left() {
    for left in [2, 1] {
        let mut scenario = board(Phase::PreCombatMain, left);
        for _ in 0..4 {
            scenario.add_basic_land(P1, ManaColor::White);
        }
        scenario.add_creature(P0, "Own Ogre", 3, 3);
        let wipe = scenario
            .add_spell_to_hand_from_oracle(P1, "Rout", true, "Destroy all creatures.")
            .with_mana_cost(ManaCost::Cost {
                generic: 3,
                shards: vec![ManaCostShard::White],
            })
            .id();
        let shelter = spell(&mut scenario, SHELTER.0, SHELTER.1, 1);
        let mut runner = begin(scenario, 6);
        runner.act(GameAction::PassPriority).expect("the bot waits");
        runner.cast(wipe).commit();
        if matches!(runner.state().waiting_for, WaitingFor::Priority { player } if player == P1) {
            runner
                .act(GameAction::PassPriority)
                .expect("the opponent waits");
        }
        assert!(!runner.state().stack.is_empty(), "reach guard");
        assert_eq!(offers(runner.state(), casts(shelter)), left == 2);
        let chance = chance(runner.state(), casts(shelter));
        assert_eq!(chance > NEARLY_ALWAYS, left == 2, "{left}: {chance}");
    }
}

/// A commander's tax counts before its X does.
#[test]
fn an_x_that_the_tax_eats_up_is_no_reason_to_cast_a_commander() {
    for (forests, expected) in [(3, false), (4, true)] {
        let mut scenario = GameScenario::new_with_format(FormatConfig::commander(), 2, 42);
        scenario.at_phase(Phase::PreCombatMain);
        for _ in 0..forests {
            scenario.add_basic_land(P0, ManaColor::Green);
        }
        for _ in 0..20 {
            scenario.add_card_to_library_top(P0, "Unknown Card");
            scenario.add_card_to_library_top(P1, "Unknown Card");
        }
        let hydra = scenario
            .add_creature_to_hand_from_oracle(
                P0,
                "Made-up Hydra",
                1,
                1,
                "This creature enters with X +1/+1 counters on it.",
            )
            .with_mana_cost(x_and_green())
            .id();
        scenario.with_commander(hydra);
        let mut runner = begin(scenario, 6);
        runner.state_mut().commander_cast_count.insert(hydra, 1);
        assert!(
            offers(runner.state(), casts(hydra)),
            "reach guard: {forests}"
        );
        let chance = chance(runner.state(), casts(hydra));
        assert_eq!(chance > NEARLY_ALWAYS, expected, "{forests}: {chance}");
        assert_eq!(chance < NEARLY_NEVER, !expected, "{forests}: {chance}");
    }
}

/// It is for an attack as well, so it need not wait for a threat.
#[test]
fn protection_that_makes_an_attack_stronger_is_a_trick() {
    for (text, is_trick) in [
        (
            "Creatures you control gain double strike and indestructible until end of turn.",
            true,
        ),
        (
            "Target creature you control gets +2/+2 and gains hexproof until end of turn.",
            true,
        ),
        (
            "Creatures you control gain vigilance and indestructible until end of turn.",
            false,
        ),
    ] {
        for has_an_attacker in [true, false] {
            let mut scenario = board(Phase::PreCombatMain, 3);
            let mut ogre = scenario.add_creature(P0, "Own Ogre", 4, 4);
            if !has_an_attacker {
                ogre.with_summoning_sickness();
            }
            let trick = spell(&mut scenario, "Made-up Trick", text, 1);
            let runner = begin(scenario, 6);
            assert!(offers(runner.state(), casts(trick)), "reach guard");
            let chance = chance(runner.state(), casts(trick));
            let expected = is_trick && has_an_attacker;
            assert_eq!(chance > NEARLY_ALWAYS, expected, "{text}: {chance}");
            assert_eq!(chance < NEARLY_NEVER, !expected, "{text}: {chance}");
        }
    }
}

/// Opponents who only play lands never have a target for the part that wants one.
#[test]
fn a_spell_is_cast_for_the_part_that_does_something() {
    let charm = "Choose one —\n\
                 • Destroy target creature an opponent controls.\n\
                 • Destroy target artifact.\n\
                 • Search your library for a land card, put it into your hand, then shuffle.";
    let hall = "When this enchantment enters, draw a card, then you may put a land card from \
                your hand onto the battlefield.";
    let mut scenario = board(Phase::PreCombatMain, 5);
    // The only artifact there is, so the second mode would only hit an own one.
    scenario.add_artifact_from_oracle(P0, "Own Stone", "{T}: Add {C}.");
    let charm = spell(&mut scenario, "Green Charm", charm, 2);
    let modal = begin(scenario, 6);
    let mut scenario = board(Phase::PreCombatMain, 5);
    let hall = scenario
        .add_enchantment_to_hand_from_oracle(P0, "Hall of Doors", hall)
        .with_mana_cost(green(2))
        .id();
    let entry = begin(scenario, 6);
    for (runner, spell) in [(modal, charm), (entry, hall)] {
        assert!(offers(runner.state(), casts(spell)), "reach guard");
        let chance = chance(runner.state(), casts(spell));
        assert!(chance > NEARLY_ALWAYS, "{spell:?}: {chance}");
    }
}

#[test]
fn a_creature_is_not_cast_only_to_be_sacrificed() {
    for (what, entering, expected) in [
        (
            "an answer",
            "When this creature enters, exile up to one target nonland permanent an opponent controls.",
            false,
        ),
        ("a draw", "When this creature enters, draw two cards.", true),
    ] {
        for (forests, normal) in [(3, false), (6, true)] {
            let mut scenario = board(Phase::PreCombatMain, forests);
            let spirit = scenario
                .add_creature_to_hand_from_oracle(
                    P0,
                    "Made-up Spirit",
                    4,
                    4,
                    &format!("{entering}\nEvoke {{1}}{{G}}"),
                )
                .with_mana_cost(green(4))
                .id();
            let runner = begin(scenario, 6);
            assert!(offers(runner.state(), casts(spirit)), "reach guard: {what}");
            let cast = chance(runner.state(), casts(spirit));
            assert_eq!(cast > 0.5, normal || expected, "{what}, {forests} lands: {cast}");
        }
    }
}

// ---- The library is not emptied ----

const FIVE: usize = 5;

/// A board whose library has `cards` cards, with ten Forests.
fn small_library(cards: usize) -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for _ in 0..10 {
        scenario.add_basic_land(P0, ManaColor::Green);
    }
    for _ in 0..cards {
        scenario.add_card_to_library_top(P0, "Unknown Card");
    }
    for _ in 0..30 {
        scenario.add_card_to_library_top(P1, "Unknown Card");
    }
    scenario
}

fn x_spell(scenario: &mut GameScenario, oracle: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, "Deep Study", false, oracle)
        .with_mana_cost(x_and_green())
        .id()
}

/// The X that the bot most likely chooses.
fn chosen_x(scenario: GameScenario, spell: ObjectId) -> u32 {
    let mut runner = begin(scenario, 10);
    let card_id = runner.state().objects[&spell].card_id;
    runner
        .act(GameAction::CastSpell {
            object_id: spell,
            card_id,
            targets: Vec::new(),
            payment_mode: Default::default(),
        })
        .expect("the spell can be cast");
    if matches!(
        runner.state().waiting_for,
        WaitingFor::TargetSelection { .. }
    ) {
        runner
            .act(GameAction::ChooseTarget {
                target: Some(TargetRef::Player(P0)),
            })
            .expect("the bot itself");
    }
    assert!(
        matches!(runner.state().waiting_for, WaitingFor::ChooseXValue { .. }),
        "reach guard: {:?}",
        runner.state().waiting_for
    );
    (0..=20)
        .max_by(|&one, &other| {
            let of = |x| {
                chance(
                    runner.state(),
                    |action| matches!(action, GameAction::ChooseX { value } if *value == x),
                )
            };
            of(one).total_cmp(&of(other))
        })
        .expect("there are values")
}

#[test]
fn an_x_that_draws_leaves_five_cards_in_the_library() {
    for (oracle, library, x) in [
        ("Draw X cards.", 30, 9),
        ("Draw X cards.", 9, 9 - FIVE as u32),
        ("Target player draws X cards.", 9, 9 - FIVE as u32),
        ("Mill X cards, then draw a card.", 9, 3),
        ("Exile the top X cards of your library.", 9, 4),
        ("Reveal the top X cards of your library. You may put any number of creature cards from among them onto the battlefield. Put the rest into your graveyard.", 9, 4),
        // It draws nothing.
        ("Create X 1/1 green Saproling creature tokens.", 9, 9),
    ] {
        let mut scenario = small_library(library);
        let spell = x_spell(&mut scenario, oracle);
        assert_eq!(chosen_x(scenario, spell), x, "{oracle} with {library}");
    }
}

/// Nor is an X spell cast that could only draw nothing, and "target player" is the bot.
#[test]
fn an_x_draw_waits_while_the_library_has_no_card_to_spare() {
    for text in ["Draw X cards.", "Target player draws X cards."] {
        for (library, expected) in [(5, false), (30, true)] {
            let mut scenario = small_library(library);
            let study = x_spell(&mut scenario, text);
            let runner = begin(scenario, 10);
            assert!(offers(runner.state(), casts(study)), "reach guard");
            let chance = chance(runner.state(), casts(study));
            assert_eq!(
                chance > NEARLY_ALWAYS,
                expected,
                "{text} {library}: {chance}"
            );
            assert_eq!(
                chance < NEARLY_NEVER,
                !expected,
                "{text} {library}: {chance}"
            );
        }
    }
}

#[test]
fn a_draw_for_each_thing_is_not_cast_into_an_empty_library() {
    for (library, expected) in [(30, true), (12, true), (10, false)] {
        let mut scenario = small_library(library);
        for _ in 0..6 {
            scenario.add_vanilla(P0, 1, 1);
        }
        let shout = spell(
            &mut scenario,
            "War Cry",
            "Draw a card for each creature you control.",
            2,
        );
        let runner = begin(scenario, 10);
        assert!(offers(runner.state(), casts(shout)), "reach guard");
        let chance = chance(runner.state(), casts(shout));
        assert_eq!(chance > 0.5, expected, "{library} cards: {chance}");
    }
}

/// What a land or a spell sets off counts as well, if the bot can't decline it. Without a
/// move that is safe it passes, and lives on for a few turns.
#[test]
fn a_move_that_sets_off_the_last_draws_is_not_made() {
    let reader = "Whenever a land you control enters, draw two cards.";
    let choosy = "Whenever a land you control enters, you may draw two cards.";
    let scholar = "Whenever you cast a creature spell, draw two cards.";
    let last_word = "When this creature enters, each opponent loses 40 life.";
    let quiet = "Vigilance";
    for (watcher, spell, library, expected) in [
        (reader, None, 6, false),
        (reader, None, 0, false),
        (reader, None, 30, true),
        (choosy, None, 6, true),
        (scholar, Some(quiet), 6, false),
        (scholar, Some(quiet), 30, true),
        // It takes nothing, so it doesn't matter that the library is short.
        (reader, Some(quiet), 3, true),
        // Two cards of three are drawn, and then the game is won.
        (scholar, Some(last_word), 3, true),
    ] {
        let mut scenario = small_library(library);
        scenario.add_enchantment_from_oracle(P0, "Old Reader", watcher);
        let creature = spell.map(|text| {
            scenario
                .add_creature_to_hand_from_oracle(P0, "Made-up Guest", 3, 3, text)
                .with_mana_cost(green(3))
                .id()
        });
        let land = spell
            .is_none()
            .then(|| scenario.add_land_to_hand(P0, "Forest").as_basic().id());
        let runner = begin(scenario, 10);
        let is_it = |action: &GameAction| match action {
            GameAction::PlayLand { object_id, .. } => Some(*object_id) == land,
            GameAction::CastSpell { object_id, .. } => Some(*object_id) == creature,
            _ => false,
        };
        assert!(offers(runner.state(), is_it), "reach guard: {watcher}");
        let chance = chance(runner.state(), is_it);
        let case = format!("{watcher} {spell:?}, {library} cards: {chance}");
        assert_eq!(chance > NEARLY_ALWAYS, expected, "{case}");
        assert_eq!(chance < NEARLY_NEVER, !expected, "{case}");
    }
}

/// A fetch land finds its land, and what may be put into play is, so both set off the draw.
#[test]
fn a_land_that_comes_by_the_way_sets_off_the_last_draws_as_well() {
    let reader = "Whenever a land you control enters, draw two cards.";
    for (library, expected) in [(6, false), (30, true)] {
        let mut scenario = small_library(library);
        scenario.add_enchantment_from_oracle(P0, "Old Reader", reader);
        scenario.add_land_to_library_top(P0, "Forest").as_basic();
        let fetch = scenario
            .add_land_from_oracle(
                P0,
                "Wilds",
                "{T}, Sacrifice this land: Search your library for a basic land card, put it \
                 onto the battlefield, then shuffle.",
            )
            .id();
        let runner = begin(scenario, 10);
        assert!(offers(runner.state(), activates(fetch)), "reach guard");
        let fetched = chance(runner.state(), activates(fetch));
        assert_eq!(fetched > NEARLY_ALWAYS, expected, "{library}: {fetched}");

        let mut scenario = small_library(library);
        scenario.add_enchantment_from_oracle(P0, "Old Reader", reader);
        scenario.add_enchantment_from_oracle(
            P0,
            "Open Doors",
            "Whenever you cast a creature spell, you may put a land card from your hand onto \
             the battlefield.",
        );
        scenario.add_land_to_hand(P0, "Forest").as_basic();
        let guest = creature(&mut scenario, "Made-up Guest", 3);
        let mut runner = begin(scenario, 10);
        // The land of the turn is played already.
        let state = runner.state_mut();
        state.lands_played_this_turn = state.max_lands_per_turn;
        assert!(offers(runner.state(), casts(guest)), "reach guard");
        let cast = chance(runner.state(), casts(guest));
        assert_eq!(cast > NEARLY_ALWAYS, expected, "{library}: {cast}");
    }
}

#[test]
fn an_optional_draw_is_declined_when_the_library_is_nearly_empty() {
    for (library, expected) in [(30, true), (FIVE, false)] {
        let mut scenario = small_library(library);
        scenario.add_creature_from_oracle(
            P0,
            "Greeter",
            1,
            1,
            "Whenever another creature enters the battlefield under your control, you may draw a card.",
        );
        let bear = creature(&mut scenario, "Bear", 1);
        let mut runner = begin(scenario, 10);
        runner.cast(bear).commit().stop_at_optional().resolve();
        assert!(
            matches!(
                runner.state().waiting_for,
                WaitingFor::OptionalEffectChoice { .. }
            ),
            "reach guard: {:?}",
            runner.state().waiting_for
        );
        let chance = chance(runner.state(), |action| {
            matches!(action, GameAction::DecideOptionalEffect { accept: true })
        });
        assert_eq!(chance > 0.5, expected, "{library} cards: {chance}");
    }
}

#[test]
fn of_two_tokens_the_one_that_is_mana_is_taken() {
    let mut scenario = board(Phase::PreCombatMain, 5);
    scenario.add_creature_from_oracle(
        P0,
        "Made-up Cook",
        1,
        1,
        "Whenever another creature enters the battlefield under your control, create a Food token or a Treasure token.",
    );
    let bear = creature(&mut scenario, "Bear", 1);
    let mut runner = begin(scenario, 10);
    runner.cast(bear).commit();
    let mut passes = 0;
    while !matches!(
        runner.state().waiting_for,
        WaitingFor::ChooseOneOfBranch { .. }
    ) {
        assert!(passes < 8, "reach guard: {:?}", runner.state().waiting_for);
        runner
            .act(GameAction::PassPriority)
            .expect("nobody answers");
        passes += 1;
    }
    let treasure = chance(runner.state(), |action| {
        matches!(action, GameAction::ChooseBranch { index: 1 })
    });
    assert!(treasure > NEARLY_ALWAYS, "{treasure}");
}

#[test]
fn up_to_three_cards_are_taken_back_and_not_none() {
    let mut scenario = board(Phase::PreCombatMain, 5);
    for name in ["Far Field", "Far Marsh", "Far Hill"] {
        scenario
            .add_land_to_graveyard(P0, name)
            .with_subtypes(vec!["Forest"]);
    }
    let recall = spell(
        &mut scenario,
        "Land Recall",
        "Return up to three target Forest cards from your graveyard to your hand.",
        1,
    );
    let mut runner = begin(scenario, 6);
    runner
        .act(GameAction::CastSpell {
            object_id: recall,
            card_id: runner.state().objects[&recall].card_id,
            targets: vec![],
            payment_mode: Default::default(),
        })
        .expect("it can be cast");
    let none = |action: &GameAction| matches!(action, GameAction::ChooseTarget { target: None });
    assert!(offers(runner.state(), none), "reach guard");
    let none = chance(runner.state(), none);
    assert!(none < NEARLY_NEVER, "{none}");
}

/// The chances of each choice when `runner` is asked what happens instead, with what the
/// game looks like after it.
fn instead(runner: &GameRunner) -> Vec<(f64, GameState)> {
    let state = runner.state();
    let WaitingFor::ReplacementChoice {
        candidate_count, ..
    } = state.waiting_for
    else {
        panic!("reach guard: {:?}", state.waiting_for);
    };
    (0..candidate_count)
        .map(|chosen| {
            let is_it = |action: &GameAction| matches!(action, GameAction::ChooseReplacement { index } if *index == chosen);
            let mut after = state.clone();
            apply_as_current(&mut after, GameAction::ChooseReplacement { index: chosen })
                .expect("it can be chosen");
            (chance(state, is_it), after)
        })
        .collect()
}

#[test]
fn a_land_enters_untapped_if_the_bot_can_have_it_so() {
    let pays = "As this land enters, you may pay 2 life. If you don't, it enters tapped.";
    let untaps = "Lands you control enter untapped.";
    for (rule, text, life, expected) in [
        (None, pays, 40, true),
        // It would lose the game by it.
        (None, pays, 2, false),
        (Some(untaps), "This land enters tapped.", 40, true),
    ] {
        let mut scenario = board(Phase::PreCombatMain, 1);
        scenario.with_life(P0, life);
        if let Some(rule) = rule {
            scenario.add_enchantment_from_oracle(P0, "Open Doors", rule);
        }
        let land = scenario
            .add_land_to_hand(P0, "Slow Land")
            .from_oracle_text(text)
            .id();
        let mut runner = begin(scenario, 6);
        runner
            .act(GameAction::PlayLand {
                object_id: land,
                card_id: runner.state().objects[&land].card_id,
            })
            .expect("a land drop");
        let untapped: f64 = instead(&runner)
            .into_iter()
            .filter(|(_, after)| !after.objects[&land].tapped)
            .map(|(chance, _)| chance)
            .sum();
        assert_eq!(
            untapped > NEARLY_ALWAYS,
            expected,
            "{text} {life}: {untapped}"
        );
    }
}

#[test]
fn a_new_card_is_drawn_rather_than_an_old_one() {
    let mut scenario = board(Phase::PreCombatMain, 5);
    for card in 0..10 {
        scenario.add_card_to_library_top(P0, &format!("Card {card}"));
    }
    let old = scenario
        .add_spell_to_graveyard(P0, "Old Card", false)
        .from_oracle_text_with_keywords(&["Dredge"], "Dredge 3")
        .id();
    let study = spell(&mut scenario, "Quick Study", "Draw a card.", 0);
    let mut runner = begin(scenario, 6);
    runner.cast(study).resolve();
    let returned: f64 = instead(&runner)
        .into_iter()
        .filter(|(_, after)| after.objects[&old].zone == Zone::Hand)
        .map(|(chance, _)| chance)
        .sum();
    assert!(returned < NEARLY_NEVER, "{returned}");
}

/// Passes until the bot is asked `is_it`.
fn pass_until(runner: &mut GameRunner, is_it: impl Fn(&WaitingFor) -> bool) {
    for _ in 0..12 {
        if is_it(&runner.state().waiting_for) {
            return;
        }
        runner
            .act(GameAction::PassPriority)
            .expect("nobody answers");
    }
    panic!("reach guard: {:?}", runner.state().waiting_for);
}

#[test]
fn a_land_is_paid_for_and_not_sacrificed() {
    let mut scenario = board(Phase::PreCombatMain, 2);
    let toll = scenario
        .add_land_to_hand(P0, "Toll Plaza")
        .from_oracle_text("When this land enters, sacrifice it unless you pay {1}.")
        .id();
    let mut runner = begin(scenario, 6);
    runner
        .act(GameAction::PlayLand {
            object_id: toll,
            card_id: runner.state().objects[&toll].card_id,
        })
        .expect("a land drop");
    pass_until(&mut runner, |asked| {
        matches!(asked, WaitingFor::UnlessPayment { .. })
    });
    let pays = chance(runner.state(), |action| {
        matches!(action, GameAction::PayUnlessCost { pay: true })
    });
    assert!(pays > NEARLY_ALWAYS, "{pays}");
}

#[test]
fn a_land_makes_the_color_that_lacks() {
    let mut scenario = board(Phase::PreCombatMain, 3);
    scenario
        .add_spell_to_hand_from_oracle(P0, "Red Study", true, "Draw a card.")
        .with_mana_cost(ManaCost::Cost {
            generic: 0,
            shards: vec![ManaCostShard::Red, ManaCostShard::Green],
        });
    let gate = scenario
        .add_land_to_hand(P0, "Prism Gate")
        .from_oracle_text(
            "As this land enters, choose a color.\n{T}: Add one mana of the chosen color.",
        )
        .id();
    let mut runner = begin(scenario, 6);
    runner
        .act(GameAction::PlayLand {
            object_id: gate,
            card_id: runner.state().objects[&gate].card_id,
        })
        .expect("a land drop");
    let red = |action: &GameAction| matches!(action, GameAction::ChooseOption { choice } if choice == "Red");
    assert!(offers(runner.state(), red), "reach guard");
    let red = chance(runner.state(), red);
    assert!(red > NEARLY_ALWAYS, "{red}");
}

#[test]
fn a_spell_for_nothing_is_cast() {
    let mut scenario = board(Phase::PreCombatMain, 5);
    creature(&mut scenario, "Big Bear", 3);
    let gift = spell(
        &mut scenario,
        "Made-up Gift",
        "Draw a card.\nYou may cast a spell with mana value 4 or less from your hand without \
         paying its mana cost.",
        2,
    );
    scenario.add_card_to_library_top(P0, "Next Card");
    let mut runner = begin(scenario, 6);
    runner.cast(gift).commit().stop_at_optional().resolve();
    assert!(
        matches!(
            runner.state().waiting_for,
            WaitingFor::OptionalEffectChoice { .. }
        ),
        "reach guard: {:?}",
        runner.state().waiting_for
    );
    let accepts = chance(runner.state(), |action| {
        matches!(action, GameAction::DecideOptionalEffect { accept: true })
    });
    assert!(accepts > NEARLY_ALWAYS, "{accepts}");
}

/// Three life for a card is a good price until the next two would take half of what is left.
#[test]
fn cards_are_paid_for_with_life_while_there_is_enough_of_it() {
    for (life, put_back) in [(40, 0), (6, 2)] {
        let mut scenario = board(Phase::Upkeep, 3);
        scenario.with_life(P0, life);
        scenario.add_enchantment_from_oracle(
            P0,
            "Old Shelves",
            "At the beginning of your draw step, you may draw two additional cards. If you do, \
             choose two cards in your hand drawn this turn. For each of those cards, pay 3 life \
             or put the card on top of your library.",
        );
        for card in 0..10 {
            scenario.add_card_to_library_top(P0, &format!("Card {card}"));
        }
        let mut runner = begin(scenario, 6);
        pass_until(&mut runner, |asked| {
            matches!(asked, WaitingFor::OptionalEffectChoice { .. })
        });
        runner
            .act(GameAction::DecideOptionalEffect { accept: true })
            .expect("two cards");
        assert!(
            matches!(
                runner.state().waiting_for,
                WaitingFor::DrawnThisTurnTopdeckChoice { .. }
            ),
            "reach guard: {:?}",
            runner.state().waiting_for
        );
        let chance = chance(
            runner.state(),
            |action| matches!(action, GameAction::SelectCards { cards } if cards.len() == put_back),
        );
        assert!(chance > NEARLY_ALWAYS, "{life} life: {chance}");
    }
}

// ---- Life as a price, and free abilities ----

const ENGINE: &str = "At the beginning of your upkeep, you lose 1 life for each debt counter on Made-up Engine.\n{T}: Put a debt counter on Made-up Engine, then draw a card for each debt counter on Made-up Engine.";

fn engine_with(debt: u32, life: i32) -> (GameRunner, ObjectId) {
    let mut scenario = board(Phase::PreCombatMain, 5);
    scenario.with_life(P0, life);
    let engine = scenario
        .add_artifact_from_oracle(P0, "Made-up Engine", ENGINE)
        .id();
    if debt > 0 {
        scenario.with_counter(engine, CounterType::Generic("debt".to_string()), debt);
    }
    let runner = begin(scenario, 6);
    assert!(offers(runner.state(), activates(engine)), "reach guard");
    (runner, engine)
}

#[test]
fn a_permanent_that_costs_more_life_each_turn_is_fed_until_it_costs_too_much() {
    for (debt, life, expected) in [
        (0, 40, true),
        (4, 30, true),
        // Six and seven are more than half of 25.
        (5, 25, false),
        (0, 5, false),
        (0, 7, true),
    ] {
        let (runner, engine) = engine_with(debt, life);
        let chance = chance(runner.state(), activates(engine));
        assert_eq!(chance > 0.5, expected, "{debt} at {life} life: {chance}");
    }
}

#[test]
fn an_ability_that_only_costs_the_tap_is_used_each_turn() {
    for (what, oracle) in [
        ("draws", "{T}: Draw a card."),
        (
            "makes a token",
            "{T}: Create a 1/1 green Saproling creature token.",
        ),
        (
            "adds a counter",
            "{T}: Put a +1/+1 counter on target creature you control.",
        ),
        ("proliferates", "{T}: Proliferate."),
        (
            "draws and discards",
            "{T}: Draw a card, then discard a card.",
        ),
    ] {
        let mut scenario = board(Phase::PreCombatMain, 5);
        scenario
            .add_creature(P0, "Own Ogre", 3, 3)
            .with_plus_counters(1);
        scenario.add_card_to_hand(P0, "Unknown Card");
        let machine = scenario
            .add_artifact_from_oracle(P0, "Machine", oracle)
            .id();
        let runner = begin(scenario, 6);
        assert!(
            offers(runner.state(), activates(machine)),
            "reach guard: {what}"
        );
        let chance = chance(runner.state(), activates(machine));
        assert!(chance > NEARLY_ALWAYS, "{what}: {chance}");
    }
}

/// The ordinary bots take the ability of a legendary permanent for a second copy of it.
#[test]
fn a_legendary_permanent_is_used_as_well() {
    let mut scenario = board(Phase::PreCombatMain, 5);
    let machine = scenario
        .add_artifact_from_oracle(P0, "Machine", "{T}: Draw a card.")
        .as_legendary()
        .id();
    let twin = scenario
        .add_artifact_to_hand_from_oracle(P0, "Machine", "{T}: Draw a card.")
        .as_legendary()
        .with_mana_cost(green(1))
        .id();
    let runner = begin(scenario, 6);
    let state = runner.state();
    let used = chance(state, activates(machine));
    assert!(used > NEARLY_ALWAYS, "{used}");
    assert!(offers(state, casts(twin)), "reach guard");
    let second = chance(state, casts(twin));
    assert!(second < NEARLY_NEVER, "{second}");
}

/// Whom an ability aims at is a later choice; the test above would pass with either.
#[test]
fn a_counter_goes_on_an_own_creature() {
    let mut scenario = board(Phase::PreCombatMain, 5);
    let ogre = scenario.add_creature(P0, "Own Ogre", 3, 3).id();
    scenario.add_creature(P1, "Their Ogre", 3, 3);
    let machine = scenario
        .add_artifact_from_oracle(
            P0,
            "Machine",
            "{T}: Put a +1/+1 counter on target creature.",
        )
        .id();
    let mut runner = begin(scenario, 6);
    runner
        .act(GameAction::ActivateAbility {
            source_id: machine,
            ability_index: 0,
            payment_mode: Default::default(),
        })
        .expect("the machine works");
    let chance = chance(
        runner.state(),
        |action| matches!(action, GameAction::ChooseTarget { target: Some(TargetRef::Object(id)) } if *id == ogre),
    );
    assert!(chance > NEARLY_ALWAYS, "{chance}");
}

// ---- The attack ----

/// The creatures could pay for it, and then nobody attacks.
#[test]
fn nothing_is_cast_between_the_bot_and_an_attack_that_wins() {
    for phase in [Phase::PreCombatMain, Phase::BeginCombat] {
        for (life, waits) in [(40, false), (6, true)] {
            let mut scenario = board(phase, 4);
            for name in ["First Bear", "Second Bear"] {
                scenario.add_creature(P0, name, 3, 3);
            }
            scenario.with_life(P1, life);
            let gathering = spell(
                &mut scenario,
                "Sudden Gathering",
                "Convoke\nCreate three 1/1 green Saproling creature tokens.",
                3,
            );
            let runner = begin(scenario, 6);
            assert!(offers(runner.state(), casts(gathering)), "reach guard");
            let chance = chance(runner.state(), casts(gathering));
            if waits {
                assert_eq!(chance, 0.0, "{phase:?}");
            } else {
                assert!(chance > NEARLY_NEVER, "{phase:?} at {life} life: {chance}");
            }
        }
    }
}
