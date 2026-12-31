//! CR 508.1a + CR 603.2c: "whenever you attack with creatures with total power N or greater" adds
//! up the power of the creatures you attack with, once, as they are declared (ruling of Desert
//! Were-Worm).

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const MASTERY: &str = "Whenever you cast a colorless creature spell, manifest the top card of your library. (Put it onto the battlefield face down as a 2/2 creature. Turn it face up any time for its mana cost if it's a creature card.)\nWhenever you attack with creatures with total power 6 or greater, you may turn a face-down creature you control face up.";
const WORM: &str = "This creature gets +2/+0 for each Mountain you control.\nWhenever you attack with creatures with total power 12 or greater for the first time each turn, untap all attacking creatures. After this phase, there is an additional combat phase.";
const MURDER: &str = "Destroy target creature.";

/// P0 has Ugin's Mastery, a face-down creature and two attackers with this power.
fn mastery(power: [i32; 2]) -> (GameRunner, [ObjectId; 2], ObjectId, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_enchantment_from_oracle(P0, "Ugin's Mastery", MASTERY);
    let attackers = power.map(|power| scenario.add_creature(P0, "Test Attacker", power, 3).id());
    let hidden = scenario
        .add_creature_to_hand(P0, "Grizzly Bears", 2, 2)
        .id();
    let murder = scenario
        .add_spell_to_hand_from_oracle(P0, "Murder", true, MURDER)
        .id();
    let mut runner = scenario.build();
    engine::game::morph::play_face_down(runner.state_mut(), P0, hidden, &mut Vec::new())
        .expect("a face-down creature");
    assert!(runner.state().objects[&hidden].face_down);
    runner.advance_to_combat();
    runner
        .declare_attackers(&attackers.map(|id| (id, AttackTarget::Player(P1))))
        .expect("the attack");
    (runner, attackers, hidden, murder)
}

/// Resolves the stack and takes every offer.
fn accept(runner: &mut GameRunner) {
    for _ in 0..40 {
        match runner.state().waiting_for.clone() {
            WaitingFor::OptionalEffectChoice { .. } => {
                runner
                    .act(GameAction::DecideOptionalEffect { accept: true })
                    .expect("the answer");
            }
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return,
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).expect("pass");
            }
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    panic!("the stack never emptied");
}

#[test]
fn ugins_mastery_adds_up_the_power_of_the_attackers() {
    for (power, triggered) in [([3, 2], 0), ([3, 3], 1), ([1, 5], 1)] {
        let (mut runner, _, hidden, _) = mastery(power);
        assert_eq!(runner.state().stack.len(), triggered, "{power:?}");
        accept(&mut runner);
        assert_eq!(runner.state().objects[&hidden].face_down, triggered == 0);
    }
}

/// The power is no "if": an attacker that dies before the ability resolves doesn't stop it.
#[test]
fn ugins_mastery_doesnt_count_again_as_it_resolves() {
    let (mut runner, attackers, hidden, murder) = mastery([3, 3]);
    assert_eq!(runner.state().stack.len(), 1);
    runner.cast(murder).target_object(attackers[0]).commit();
    accept(&mut runner);
    assert_eq!(runner.state().objects[&attackers[0]].zone, Zone::Graveyard);
    assert!(!runner.state().objects[&hidden].face_down);
}

/// P0 attacks with Desert Were-Worm (two for each of three Mountains) and one more creature; then
/// once more in the additional combat phase.
#[test]
fn desert_were_worm_gives_one_more_combat() {
    for (other, triggered) in [(5, 0), (6, 1)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let worm = scenario
            .add_creature_from_oracle(P0, "Desert Were-Worm", 0, 5, WORM)
            .id();
        let helper = scenario.add_creature(P0, "Test Helper", other, 6).id();
        for _ in 0..3 {
            scenario.add_basic_land(P0, ManaColor::Red);
        }
        scenario.with_life(P1, 60);
        let mut runner = scenario.build();
        let attacks = [worm, helper].map(|id| (id, AttackTarget::Player(P1)));

        runner.advance_to_combat();
        runner.declare_attackers(&attacks).expect("the attack");
        assert_eq!(runner.state().stack.len(), triggered, "a {other}/6 helper");
        runner.advance_until_stack_empty();
        for id in [worm, helper] {
            assert_eq!(runner.state().objects[&id].tapped, triggered == 0);
        }
        assert_eq!(runner.state().extra_phases.len(), triggered);
        if triggered == 0 {
            continue;
        }

        for _ in 0..40 {
            match runner.state().waiting_for {
                WaitingFor::DeclareAttackers { .. } => break,
                WaitingFor::DeclareBlockers { .. } => {
                    runner.declare_blockers(&[]).expect("no blocks");
                }
                WaitingFor::Priority { .. } => {
                    runner.act(GameAction::PassPriority).expect("pass");
                }
                ref other => panic!("unexpected prompt {other:?}"),
            }
        }
        assert_eq!(runner.life(P1), 48);
        runner.declare_attackers(&attacks).expect("once more");
        assert!(
            runner.state().stack.is_empty(),
            "only the first time each turn"
        );
        assert!(runner.state().objects[&worm].tapped);
    }
}
