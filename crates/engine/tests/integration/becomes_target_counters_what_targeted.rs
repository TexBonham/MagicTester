//! CR 701.6a: "Whenever this creature becomes the target of a spell or ability …, counter that
//! spell or ability" counters what targeted it (Shimmering Glasskite, Frost Titan, Diffusion
//! Sliver).

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const SHIMMERING_GLASSKITE: &str = "Flying\nWhenever this creature becomes the target of a spell or ability for the first time each turn, counter that spell or ability.";
const FROST_TITAN: &str = "Whenever this creature becomes the target of a spell or ability an opponent controls, counter that spell or ability unless its controller pays {2}.\nWhenever this creature enters or attacks, tap target permanent. It doesn't untap during its controller's next untap step.";
const DIFFUSION_SLIVER: &str = "Whenever a Sliver creature you control becomes the target of a spell or ability an opponent controls, counter that spell or ability unless its controller pays {2}.";
const SHOCK: &str = "Shock deals 2 damage to any target.";
const PRODIGAL_SORCERER: &str = "{T}: This creature deals 1 damage to any target.";

fn board() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario
}

fn shock(scenario: &mut GameScenario) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P1, "Shock", true, SHOCK)
        .with_mana_cost(ManaCost::generic(0))
        .id()
}

fn damage(runner: &GameRunner, id: ObjectId) -> u32 {
    runner.state().objects[&id].damage_marked(Reader::Outside)
}

fn give_priority_to_p1(runner: &mut GameRunner) {
    if matches!(runner.state().waiting_for, WaitingFor::Priority { player } if player == P0) {
        runner
            .act(GameAction::PassPriority)
            .expect("P0 passes to P1");
    }
}

#[test]
fn glasskite_counters_the_first_spell_each_turn() {
    let mut scenario = board();
    let glasskite = scenario
        .add_creature_from_oracle(P0, "Shimmering Glasskite", 2, 3, SHIMMERING_GLASSKITE)
        .id();
    let first = shock(&mut scenario);
    let second = shock(&mut scenario);
    let mut runner = scenario.build();

    give_priority_to_p1(&mut runner);
    runner.cast(first).target_object(glasskite).commit();
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().objects[&first].zone, Zone::Graveyard);
    assert_eq!(damage(&runner, glasskite), 0, "Shock was countered");

    give_priority_to_p1(&mut runner);
    runner.cast(second).target_object(glasskite).commit();
    runner.advance_until_stack_empty();
    assert_eq!(damage(&runner, glasskite), 2, "the second one isn't");
}

#[test]
fn glasskite_counters_an_ability() {
    let mut scenario = board();
    let glasskite = scenario
        .add_creature_from_oracle(P0, "Shimmering Glasskite", 2, 3, SHIMMERING_GLASSKITE)
        .id();
    let sorcerer = scenario
        .add_creature_from_oracle(P1, "Prodigal Sorcerer", 1, 1, PRODIGAL_SORCERER)
        .id();
    let mut runner = scenario.build();
    give_priority_to_p1(&mut runner);
    runner
        .activate(sorcerer, 0)
        .target_object(glasskite)
        .resolve();
    runner.advance_until_stack_empty();
    assert!(runner.state().objects[&sorcerer].tapped, "the cost is paid");
    assert_eq!(damage(&runner, glasskite), 0, "the ability was countered");
}

/// "Unless its controller pays {2}": P1 is asked, and the answer decides.
#[test]
fn frost_titan_and_diffusion_sliver_counter_a_spell_that_isnt_paid_for() {
    for (name, text) in [
        ("Frost Titan", FROST_TITAN),
        ("Diffusion Sliver", DIFFUSION_SLIVER),
    ] {
        for pays in [false, true] {
            let mut scenario = board();
            let creature = scenario
                .add_creature_from_oracle(P0, name, 6, 6, text)
                .with_subtypes(vec!["Sliver"])
                .id();
            let shock = shock(&mut scenario);
            let mana = (0..2)
                .map(|_| ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]))
                .collect();
            scenario.with_mana_pool(P1, mana);
            let mut runner = scenario.build();
            give_priority_to_p1(&mut runner);
            runner.cast(shock).target_object(creature).commit();
            runner.advance_until_stack_empty();
            assert!(
                matches!(
                    runner.state().waiting_for,
                    WaitingFor::UnlessPayment { player: P1, .. }
                ),
                "{name}: P1 may pay: {:?}",
                runner.state().waiting_for
            );
            runner
                .act(GameAction::PayUnlessCost { pay: pays })
                .expect("P1 answers");
            runner.advance_until_stack_empty();
            let expected = if pays { 2 } else { 0 };
            assert_eq!(damage(&runner, creature), expected, "{name}, paid: {pays}");
        }
    }
}
