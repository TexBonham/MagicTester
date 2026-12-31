//! CR 508.1a: "if you attacked with two or more creatures this turn" counts creatures. One creature
//! that attacked in two combats of the turn is one creature (ruling on Windbrisk Heights).

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard};
use engine::types::phase::Phase;

const RELENTLESS_ASSAULT: &str = "Untap all creatures that attacked this turn. After this main phase, there is an additional combat phase followed by an additional main phase.";
const MINAS_TIRITH: &str = "Minas Tirith enters tapped unless you control a legendary creature.\n{T}: Add {W}.\n{1}{W}, {T}: Draw a card. Activate only if you attacked with two or more creatures this turn.";
const SEARCH_PARTY_CAPTAIN: &str = "This spell costs {1} less to cast for each creature you attacked with this turn.\nWhen this creature enters, draw a card.";

/// Goes through the next combat with these attackers, to the main phase after it.
fn attack_with(runner: &mut GameRunner, attackers: &[ObjectId]) {
    let mut declared = false;
    for _ in 0..200 {
        let action = match runner.state().waiting_for {
            WaitingFor::DeclareAttackers { .. } => {
                declared = true;
                GameAction::DeclareAttackers {
                    attacks: attackers
                        .iter()
                        .map(|id| (*id, AttackTarget::Player(P1)))
                        .collect(),
                    bands: vec![],
                }
            }
            WaitingFor::DeclareBlockers { .. } => GameAction::DeclareBlockers {
                assignments: vec![],
            },
            _ if declared && runner.state().phase == Phase::PostCombatMain => return,
            _ => GameAction::PassPriority,
        };
        runner.act(action).expect("the turn goes on");
    }
    panic!("the main phase after combat is never reached");
}

/// Two attackers, Relentless Assault in hand, enough lands.
fn table(scenario: &mut GameScenario) -> [ObjectId; 3] {
    scenario.at_phase(Phase::PreCombatMain);
    for _ in 0..4 {
        scenario.add_basic_land(P0, ManaColor::White);
    }
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Plains", "Plains", "Plains"]);
    }
    [
        scenario.add_creature(P0, "Eager Cadet", 1, 1).id(),
        scenario.add_creature(P0, "Hill Giant", 3, 3).id(),
        scenario
            .add_spell_to_hand_from_oracle(P0, "Relentless Assault", false, RELENTLESS_ASSAULT)
            .id(),
    ]
}

fn draws_with(runner: &mut GameRunner, land: ObjectId) -> bool {
    let before = runner.state().players[0].hand.len();
    let activated = runner
        .act(GameAction::ActivateAbility {
            source_id: land,
            ability_index: 1,
            payment_mode: CastPaymentMode::Auto,
        })
        .is_ok();
    runner.advance_until_stack_empty();
    activated && runner.state().players[0].hand.len() == before + 1
}

#[test]
fn one_creature_in_two_combats_is_one_creature() {
    let mut scenario = GameScenario::new();
    let [cadet, _, assault] = table(&mut scenario);
    let minas_tirith = scenario
        .add_land_from_oracle(P0, "Minas Tirith", MINAS_TIRITH)
        .id();
    let mut runner = scenario.build();
    attack_with(&mut runner, &[cadet]);
    runner.cast(assault).resolve();
    attack_with(&mut runner, &[cadet]);
    assert_eq!(
        runner.life(P1),
        18,
        "the same creature attacked in both combats"
    );
    assert!(!draws_with(&mut runner, minas_tirith));
}

#[test]
fn two_creatures_in_two_combats_are_two_even_when_one_is_gone() {
    let mut scenario = GameScenario::new();
    let [cadet, giant, assault] = table(&mut scenario);
    let minas_tirith = scenario
        .add_land_from_oracle(P0, "Minas Tirith", MINAS_TIRITH)
        .id();
    let shock = scenario
        .add_spell_to_hand_from_oracle(P0, "Shock", true, "Shock deals 2 damage to any target.")
        .id();
    let mut runner = scenario.build();
    attack_with(&mut runner, &[cadet]);
    runner.cast(shock).target_object(cadet).resolve();
    assert!(!runner.state().battlefield.contains(&cadet));
    runner.cast(assault).resolve();
    attack_with(&mut runner, &[giant]);
    assert!(draws_with(&mut runner, minas_tirith));
}

#[test]
fn a_cost_reduction_for_each_creature_counts_it_once() {
    let mut scenario = GameScenario::new();
    let [cadet, _, assault] = table(&mut scenario);
    let captain = scenario
        .add_creature_to_hand_from_oracle(P0, "Search Party Captain", 2, 2, SEARCH_PARTY_CAPTAIN)
        .with_mana_cost(ManaCost::Cost {
            shards: vec![ManaCostShard::White],
            generic: 3,
        })
        .id();
    let mut runner = scenario.build();
    attack_with(&mut runner, &[cadet]);
    runner.cast(assault).resolve();
    attack_with(&mut runner, &[cadet]);
    // Three of the four lands pay the {2}{W} that is left of {3}{W}.
    runner.cast(captain).resolve();
    let untapped = runner
        .state()
        .battlefield
        .iter()
        .filter(|id| {
            let object = &runner.state().objects[id];
            object.name == "Plains" && !object.tapped
        })
        .count();
    assert_eq!(untapped, 1);
}
