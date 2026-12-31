//! "When you cast this spell, gain control of all creatures target player controls." (Emrakul,
//! the World Anew): the trigger asks for the player. "That player" (Hellkite Tyrant) is no target.

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

use crate::support::deck_play::{cast, pass_until, settle, Answers};

const EMRAKUL: &str = "When you cast this spell, gain control of all creatures target player controls.\nFlying, protection from spells and from permanents that were cast this turn\nWhen Emrakul leaves the battlefield, sacrifice all creatures you control.\nMadness—Pay six {C}.";
const HELLKITE_TYRANT: &str = "Flying, trample\nWhenever this creature deals combat damage to a player, gain control of all artifacts that player controls.\nAt the beginning of your upkeep, if you control twenty or more artifacts, you win the game.";

#[test]
fn casting_emrakul_takes_the_creatures_of_the_chosen_player() {
    let mut scenario = GameScenario::new_n_player(3, 7);
    scenario.at_phase(Phase::PreCombatMain);
    let emrakul = scenario
        .add_creature_to_hand(P0, "Emrakul, the World Anew", 12, 12)
        .from_oracle_text_with_keywords(&["flying", "madness", "protection"], EMRAKUL)
        .with_mana_cost(ManaCost::generic(12))
        .id();
    let taken = [(); 2].map(|()| scenario.add_vanilla(P1, 2, 2));
    let left = scenario.add_vanilla(PlayerId(2), 2, 2);
    let artifact = scenario
        .add_artifact_from_oracle(P1, "Darksteel Ingot", "")
        .id();
    scenario.with_mana_pool(
        P0,
        vec![ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]); 12],
    );
    let mut runner = scenario.build();
    let mut answers = Answers {
        targets: vec![TargetRef::Player(P1)],
        ..Answers::default()
    };
    cast(&mut runner, emrakul, &mut answers);
    assert_eq!(answers.count("TriggerTargetSelection"), 1);
    let controller = |id: ObjectId| runner.state().objects[&id].controller;
    assert_eq!(taken.map(controller), [P0, P0]);
    assert_eq!((controller(left), controller(artifact)), (PlayerId(2), P1));
}

#[test]
fn hellkite_tyrant_takes_the_artifacts_of_the_damaged_player() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let tyrant = scenario
        .add_creature(P0, "Hellkite Tyrant", 6, 5)
        .from_oracle_text_with_keywords(&["flying", "trample"], HELLKITE_TYRANT)
        .id();
    let artifact = scenario
        .add_artifact_from_oracle(P1, "Darksteel Ingot", "")
        .id();
    let creature = scenario.add_vanilla(P1, 2, 2);
    let mut runner = scenario.build();
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(tyrant, AttackTarget::Player(P1))])
        .expect("the dragon attacks");
    let mut answers = Answers::default();
    pass_until(&mut runner, Phase::PostCombatMain, &mut answers);
    settle(&mut runner, &mut answers);
    let controller = |id: ObjectId| runner.state().objects[&id].controller;
    assert_eq!((controller(artifact), controller(creature)), (P0, P1));
    assert_eq!(answers.count("TriggerTargetSelection"), 0);
}
