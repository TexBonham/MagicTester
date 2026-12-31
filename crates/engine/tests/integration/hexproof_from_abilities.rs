//! "Hexproof from activated and triggered abilities" (Volatile Stormdrake): an opponent's spell
//! may target the creature, an opponent's ability may not.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

const VOLATILE_STORMDRAKE: &str = "Flying, hexproof from activated and triggered abilities\nWhen this creature enters, exchange control of this creature and target creature an opponent controls. If you do, you get {E}{E}{E}{E}, then sacrifice that creature unless you pay an amount of {E} equal to its mana value.";
const PRODIGAL_SORCERER: &str = "{T}: This creature deals 1 damage to any target.";
const FLAMETONGUE_KAVU: &str = "When this creature enters, it deals 4 damage to target creature.";
const SHOCK: &str = "Shock deals 2 damage to any target.";

fn may_target(runner: &GameRunner, target: ObjectId) -> bool {
    match &runner.state().waiting_for {
        WaitingFor::TargetSelection {
            target_slots,
            selection,
            ..
        }
        | WaitingFor::TriggerTargetSelection {
            target_slots,
            selection,
            ..
        } => target_slots[selection.current_slot]
            .legal_targets
            .contains(&TargetRef::Object(target)),
        other => panic!("nothing asks for a target: {other:?}"),
    }
}

/// `player` casts the card for nothing and passes until something asks for a target.
fn cast_until_target(runner: &mut GameRunner, player: PlayerId, card: ObjectId) {
    while runner.state().waiting_for.acting_player() != Some(player) {
        runner.act(GameAction::PassPriority).expect("a pass");
    }
    let card_id = runner.state().objects[&card].card_id;
    runner
        .act(GameAction::CastSpell {
            object_id: card,
            card_id,
            targets: vec![],
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("it is cast");
    while matches!(runner.state().waiting_for, WaitingFor::Priority { .. }) {
        assert!(
            !runner.state().stack.is_empty(),
            "nothing asked for a target"
        );
        runner.act(GameAction::PassPriority).expect("a pass");
    }
}

#[test]
fn an_opponents_ability_cant_target_the_stormdrake() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let drake = scenario
        .add_creature_from_oracle(P1, "Volatile Stormdrake", 3, 2, VOLATILE_STORMDRAKE)
        .id();
    let other = scenario.add_vanilla(P1, 2, 2);
    let mine = scenario
        .add_creature_from_oracle(P0, "Prodigal Sorcerer", 1, 1, PRODIGAL_SORCERER)
        .id();
    let theirs = scenario
        .add_creature_from_oracle(P1, "Prodigal Sorcerer", 1, 1, PRODIGAL_SORCERER)
        .id();
    let kavu = scenario
        .add_creature_to_hand_from_oracle(P0, "Flametongue Kavu", 4, 2, FLAMETONGUE_KAVU)
        .with_mana_cost(ManaCost::zero())
        .id();
    let shock = scenario
        .add_spell_to_hand_from_oracle(P0, "Shock", true, SHOCK)
        .with_mana_cost(ManaCost::zero())
        .id();
    let start = scenario.build();
    let from_start = || GameRunner::from_state(start.state().clone());

    let activation = |source| GameAction::ActivateAbility {
        source_id: source,
        ability_index: 0,
        payment_mode: CastPaymentMode::Auto,
    };
    let mut runner = from_start();
    runner.act(activation(mine)).expect("it has other targets");
    assert!(may_target(&runner, other));
    assert!(!may_target(&runner, drake), "an activated ability");

    let mut runner = from_start();
    cast_until_target(&mut runner, P0, kavu);
    assert!(may_target(&runner, other));
    assert!(!may_target(&runner, drake), "a triggered ability");

    let mut runner = from_start();
    cast_until_target(&mut runner, P0, shock);
    assert!(may_target(&runner, drake), "a spell");

    // CR 702.11d: only what opponents control.
    let mut runner = from_start();
    runner.act(GameAction::PassPriority).expect("a pass");
    runner
        .act(activation(theirs))
        .expect("its controller's own");
    assert!(may_target(&runner, drake));
}
