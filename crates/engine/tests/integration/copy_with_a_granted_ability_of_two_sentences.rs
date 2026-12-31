//! CR 614.1c + CR 707.9a: "You may have this enchantment enter as a copy of …, except it has "…""
//! is a copy, however many sentences the quoted ability has (Estrid's Invocation).

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;

const ESTRIDS_INVOCATION: &str = "You may have this enchantment enter as a copy of an enchantment you control, except it has \"At the beginning of your upkeep, you may exile this enchantment. If you do, return it to the battlefield under its owner's control.\"";
const GLORIOUS_ANTHEM: &str = "Creatures you control get +1/+1.";
const OTHER_ENCHANTMENT: &str = "You have no maximum hand size.";

/// Answers the questions of a copy that enters: yes, and then `original`.
fn enter_as_a_copy_of(runner: &mut GameRunner, original: ObjectId) {
    for _ in 0..10 {
        let answer = match &runner.state().waiting_for {
            WaitingFor::ReplacementChoice { .. } => GameAction::ChooseReplacement { index: 0 },
            WaitingFor::CopyTargetChoice { valid_targets, .. } => {
                assert!(valid_targets.contains(&original));
                GameAction::ChooseTarget {
                    target: Some(TargetRef::Object(original)),
                }
            }
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return,
            _ => GameAction::PassPriority,
        };
        runner.act(answer).expect("the copy enters");
    }
    panic!("still waiting for {:?}", runner.state().waiting_for);
}

fn name(runner: &GameRunner, id: ObjectId) -> &str {
    &runner.state().objects[&id].name
}

#[test]
fn estrids_invocation_copies_an_enchantment_and_another_one_next_upkeep() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Plains", "Plains", "Plains", "Plains"]);
    }
    // A Wall doesn't attack, so no declaration stands between the two upkeeps.
    let wall = scenario
        .add_creature_from_oracle(P0, "Wall of Wood", 0, 3, "Defender")
        .id();
    let anthem = scenario
        .add_enchantment_from_oracle(P0, "Glorious Anthem", GLORIOUS_ANTHEM)
        .id();
    let other = scenario
        .add_enchantment_from_oracle(P0, "Other Enchantment", OTHER_ENCHANTMENT)
        .id();
    let invocation = scenario
        .add_enchantment_to_hand_from_oracle(P0, "Estrid's Invocation", ESTRIDS_INVOCATION)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    let toughness = |runner: &GameRunner| runner.state().objects[&wall].toughness(Reader::Outside);

    runner.cast(invocation).commit();
    enter_as_a_copy_of(&mut runner, anthem);
    assert_eq!(name(&runner, invocation), "Glorious Anthem");
    assert_eq!(toughness(&runner), Some(5), "two Anthems");

    runner.advance_to_upkeep();
    assert_eq!(runner.state().active_player, P1);
    assert!(runner.state().stack.is_empty(), "not P0's upkeep");
    runner.advance_to_phase(Phase::Draw);
    runner.advance_to_upkeep();
    assert_eq!(runner.state().active_player, P0);
    assert_eq!(runner.state().stack.len(), 1, "the granted ability");
    runner.advance_until_stack_empty();
    assert!(matches!(
        runner.state().waiting_for,
        WaitingFor::OptionalEffectChoice { player: P0, .. }
    ));
    runner
        .act(GameAction::DecideOptionalEffect { accept: true })
        .expect("P0 exiles the copy");
    enter_as_a_copy_of(&mut runner, other);
    assert_eq!(name(&runner, invocation), "Other Enchantment");
    assert_eq!(toughness(&runner), Some(4), "one Anthem");
}
