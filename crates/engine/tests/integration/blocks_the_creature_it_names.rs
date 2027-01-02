//! "Target creature blocks it this turn if able": it has to block that creature, not just any
//! attacker (rulings on Grappling Hook and Hunt Down).

use engine::game::combat::AttackTarget;
use engine::game::effects::attach::attach_to;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost};
use engine::types::phase::Phase;

use crate::support::deck_play::{activate, cast, cast_until, Answers};

const GRAPPLING_HOOK: &str = "Equipped creature has double strike.\nWhenever equipped creature attacks, you may have target creature block it this turn if able.\nEquip {4}";
const IMPETUOUS_DEVILS: &str = "Trample, haste\nWhen this creature attacks, up to one target creature defending player controls blocks it this combat if able.\nAt the beginning of the end step, sacrifice this creature.";
const MONSTROUS_STEP: &str = "Target creature gets +7/+7 until end of turn. Up to one other target creature blocks it this turn if able.\nCycling {2} ({2}, Discard this card: Draw a card.)";
const HUNT_DOWN: &str = "Target creature blocks target creature this turn if able.";
const RIMEHORN_AUROCHS: &str = "Trample\nWhenever this creature attacks, it gets +1/+0 until end of turn for each other attacking Aurochs.\n{2}{S}: Target creature blocks target creature this turn if able. ({S} can be paid with one mana from a snow source.)";

fn table() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario
}

fn wanting(targets: &[ObjectId]) -> Answers {
    Answers {
        accept: true,
        ..Answers::targeting(targets)
    }
}

/// Attacks with these creatures, targets the blocker with what triggers, and goes to the blocks.
fn attack(runner: &mut GameRunner, attackers: &[ObjectId], blocker: Option<ObjectId>) {
    runner.advance_to_combat();
    let attacks: Vec<_> = attackers
        .iter()
        .map(|&id| (id, AttackTarget::Player(P1)))
        .collect();
    runner.declare_attackers(&attacks).expect("the attack");
    for _ in 0..40 {
        let action = match &runner.state().waiting_for {
            WaitingFor::DeclareBlockers { .. } => return,
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::TriggerTargetSelection { .. } => GameAction::ChooseTarget {
                target: blocker.map(TargetRef::Object),
            },
            WaitingFor::OptionalEffectChoice { .. } => {
                GameAction::DecideOptionalEffect { accept: true }
            }
            other => panic!("unexpected prompt {other:?}"),
        };
        runner.act(action).expect("the answer is accepted");
    }
    panic!("no blocks are declared");
}

/// Whether these blocks may be declared.
fn may_block(runner: &GameRunner, blocks: &[(ObjectId, ObjectId)]) -> bool {
    let mut trial = GameRunner::from_state(runner.state().clone());
    trial.declare_blockers(blocks).is_ok()
}

/// The blocker has to block the first attacker and nobody else.
fn assert_must_block(runner: &GameRunner, blocker: ObjectId, named: ObjectId, other: ObjectId) {
    assert!(may_block(runner, &[(blocker, named)]));
    assert!(!may_block(runner, &[(blocker, other)]));
    assert!(!may_block(runner, &[]));
}

/// Two attackers of P0 and a creature of P1 that can block them.
fn creatures(scenario: &mut GameScenario, flying: bool) -> (ObjectId, ObjectId, ObjectId) {
    let mut named = scenario.add_creature(P0, "Grizzly Bears", 2, 2);
    if flying {
        named.flying();
    }
    let named = named.id();
    let other = scenario.add_creature(P0, "Goblin Piker", 2, 1).id();
    let blocker = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    (named, other, blocker)
}

fn hooked(flying: bool) -> (GameRunner, ObjectId, ObjectId, ObjectId) {
    let mut scenario = table();
    let (named, other, blocker) = creatures(&mut scenario, flying);
    let hook = scenario
        .add_artifact_from_oracle(P0, "Grappling Hook", GRAPPLING_HOOK)
        .with_subtypes(vec!["Equipment"])
        .id();
    let mut runner = scenario.build();
    attach_to(runner.state_mut(), hook, named);
    attack(&mut runner, &[named, other], Some(blocker));
    (runner, named, other, blocker)
}

#[test]
fn grappling_hook_makes_it_block_the_equipped_creature() {
    let (runner, named, other, blocker) = hooked(false);
    assert_must_block(&runner, blocker, named, other);
}

#[test]
fn a_creature_that_can_not_block_the_equipped_one_is_free() {
    let (runner, named, other, blocker) = hooked(true);
    assert!(!may_block(&runner, &[(blocker, named)]));
    assert!(may_block(&runner, &[(blocker, other)]));
    assert!(may_block(&runner, &[]));
}

#[test]
fn impetuous_devils_are_blocked_themselves() {
    let mut scenario = table();
    let (_, other, blocker) = creatures(&mut scenario, false);
    let devils = scenario
        .add_creature_from_oracle(P0, "Impetuous Devils", 6, 1, IMPETUOUS_DEVILS)
        .id();
    let mut runner = scenario.build();
    attack(&mut runner, &[devils, other], Some(blocker));
    assert_must_block(&runner, blocker, devils, other);
}

#[test]
fn monstrous_step_and_hunt_down_name_their_other_target() {
    // The first target of Monstrous Step is the attacker, that of Hunt Down the blocker.
    for (name, text, blocker_first) in [
        ("Monstrous Step", MONSTROUS_STEP, false),
        ("Hunt Down", HUNT_DOWN, true),
    ] {
        let mut scenario = table();
        let (named, other, blocker) = creatures(&mut scenario, false);
        let spell = scenario
            .add_spell_to_hand_from_oracle(P0, name, false, text)
            .with_mana_cost(ManaCost::zero())
            .id();
        let mut runner = scenario.build();
        let targets = if blocker_first {
            [blocker, named]
        } else {
            [named, blocker]
        };
        cast(&mut runner, spell, &mut wanting(&targets));
        attack(&mut runner, &[named, other], None);
        assert_must_block(&runner, blocker, named, other);
    }
}

#[test]
fn hunt_down_does_nothing_when_the_attacker_is_gone() {
    let mut scenario = table();
    let (named, other, blocker) = creatures(&mut scenario, false);
    let hunt = scenario
        .add_spell_to_hand_from_oracle(P0, "Hunt Down", false, HUNT_DOWN)
        .with_mana_cost(ManaCost::zero())
        .id();
    let unsummon = scenario
        .add_spell_to_hand_from_oracle(
            P1,
            "Unsummon",
            true,
            "Return target creature to its owner's hand.",
        )
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    cast_until(
        &mut runner,
        hunt,
        "Priority",
        &mut wanting(&[blocker, named]),
    );
    runner.act(GameAction::PassPriority).expect("P1 may answer");
    cast(&mut runner, unsummon, &mut wanting(&[named]));
    attack(&mut runner, &[other], None);
    assert!(may_block(&runner, &[(blocker, other)]));
    assert!(may_block(&runner, &[]));
}

#[test]
fn rimehorn_aurochs_names_both_creatures() {
    let mut scenario = table();
    let (named, other, blocker) = creatures(&mut scenario, false);
    for _ in 0..3 {
        scenario.add_basic_land(P0, ManaColor::Red);
    }
    let aurochs = scenario
        .add_creature_from_oracle(
            P0,
            "Rimehorn Aurochs",
            3,
            3,
            &RIMEHORN_AUROCHS.replace("{2}{S}", "{3}"),
        )
        .id();
    let mut runner = scenario.build();
    activate(&mut runner, aurochs, 0, &mut wanting(&[blocker, named]));
    attack(&mut runner, &[named, other], None);
    assert_must_block(&runner, blocker, named, other);
}
