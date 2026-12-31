//! "Whenever a creature is dealt excess noncombat damage, ~ deals damage equal to the excess":
//! the excess is that of the damage that triggered, not the whole amount.

use engine::game::combat::AttackTarget;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::{CombatDamageAssignmentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const TORALF: &str = "Trample\nWhenever a creature or planeswalker an opponent controls is dealt excess noncombat damage, Toralf deals damage equal to the excess to any target other than that permanent.";
const CAIR_ANDROS: &str = "Whenever a creature an opponent controls is dealt excess noncombat damage, amass Orcs X, where X is that excess damage. (Put X +1/+1 counters on an Army you control. It's also an Orc. If you don't control an Army, create a 0/0 black Orc Army creature token first.)\n{7}{R}: This enchantment deals 7 damage to target creature.";
const ELECTROMANCER: &str = "At the beginning of combat on your turn, you may pay {E}{E}{E}. If you do, put a +1/+1 counter on this creature.\nWhenever this creature attacks, double its power until end of turn.\nWhenever this creature deals combat damage to a creature, if that creature was dealt excess damage this turn, you get X {E}, where X is that excess damage.";

fn burn(scenario: &mut GameScenario, name: &str, damage: u32) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(
            P0,
            name,
            true,
            &format!("{name} deals {damage} damage to any target."),
        )
        .with_mana_cost(ManaCost::generic(0))
        .id()
}

/// Passes priority until a trigger asks for its target or the stack is empty; the targets offered.
fn offered(runner: &mut GameRunner) -> Option<Vec<TargetRef>> {
    for _ in 0..30 {
        match &runner.state().waiting_for {
            WaitingFor::TriggerTargetSelection {
                target_slots,
                selection,
                ..
            } => return Some(target_slots[selection.current_slot].legal_targets.clone()),
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return None,
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            other => panic!("an unexpected question: {other:?}"),
        }
    }
    panic!("the stack never emptied");
}

fn aim(runner: &mut GameRunner, target: TargetRef) {
    runner
        .act(GameAction::ChooseTarget {
            target: Some(target),
        })
        .expect("a legal target");
}

#[test]
fn toralf_deals_the_excess_and_again_the_excess_of_that() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_creature_from_oracle(P0, "Toralf", 5, 4, TORALF);
    let myr = scenario
        .add_creature(P1, "Darksteel Myr", 0, 1)
        .indestructible()
        .id();
    let squire = scenario.add_creature(P1, "Squire", 1, 1).id();
    let bolt = burn(&mut scenario, "Lightning Bolt", 3);
    let mut runner = scenario.build();
    drop(runner.cast(bolt).target_object(myr).commit());
    let targets = offered(&mut runner).expect("2 of the 3 are excess");
    assert!(
        !targets.contains(&TargetRef::Object(myr)),
        "other than that permanent"
    );
    assert!(targets.contains(&TargetRef::Player(P1)));
    aim(&mut runner, TargetRef::Object(squire));
    offered(&mut runner).expect("2 damage on a 1/1: 1 is excess");
    aim(&mut runner, TargetRef::Player(P1));
    assert_eq!(offered(&mut runner), None);
    assert_eq!(runner.state().objects[&squire].zone, Zone::Graveyard);
    assert_eq!(runner.life(P1), 19);
}

#[test]
fn toralf_reads_a_planeswalkers_loyalty_and_ignores_exact_damage() {
    for (damage, excess) in [(5, 3), (2, 0)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        scenario.add_creature_from_oracle(P0, "Toralf", 5, 4, TORALF);
        let jace = scenario
            .add_planeswalker_from_oracle(
                P1,
                "Jace Beleren",
                "Jace",
                2,
                "[+2]: Each player draws a card.",
            )
            .id();
        let burn = burn(&mut scenario, "Lava Axe", damage);
        let mut runner = scenario.build();
        drop(runner.cast(burn).target_object(jace).commit());
        let asked = offered(&mut runner).is_some();
        assert_eq!(asked, excess > 0, "{damage} damage to two loyalty");
        if asked {
            aim(&mut runner, TargetRef::Player(P1));
            offered(&mut runner);
        }
        assert_eq!(runner.life(P1), 20 - excess);
    }
}

#[test]
fn toralf_ignores_combat_damage() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let toralf = scenario
        .add_creature_from_oracle(P0, "Toralf", 5, 4, TORALF)
        .id();
    let squire = scenario.add_creature(P1, "Squire", 1, 1).id();
    let mut runner = scenario.build();
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(toralf, AttackTarget::Player(P1))])
        .unwrap();
    runner.pass_both_players();
    runner.declare_blockers(&[(squire, toralf)]).unwrap();
    runner.combat_damage();
    runner
        .act(GameAction::AssignCombatDamage {
            mode: CombatDamageAssignmentMode::Normal,
            assignments: vec![(squire, 5)],
            trample_damage: 0,
            controller_damage: 0,
        })
        .expect("all five on the Squire");
    assert_eq!(runner.state().objects[&squire].zone, Zone::Graveyard);
    assert_eq!(offered(&mut runner), None, "4 too many, but in combat");
}

#[test]
fn fall_of_cair_andros_amasses_the_excess() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_enchantment_from_oracle(P0, "Fall of Cair Andros", CAIR_ANDROS);
    let squire = scenario.add_creature(P1, "Squire", 1, 1).id();
    let bolt = burn(&mut scenario, "Lightning Bolt", 3);
    let mut runner = scenario.build();
    runner.cast(bolt).target_object(squire).resolve();
    runner.advance_until_stack_empty();
    let state = runner.state();
    let armies: Vec<_> = state
        .battlefield
        .iter()
        .map(|id| &state.objects[id])
        .filter(|object| object.card_types.subtypes.iter().any(|s| s == "Army"))
        .collect();
    assert_eq!(armies.len(), 1);
    let counters = armies[0].counters(Reader::Outside);
    assert_eq!(counters.get(&CounterType::Plus1Plus1), Some(&2));
}

#[test]
fn overclocked_electromancer_gets_the_excess_it_dealt() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let electromancer = scenario
        .add_creature_from_oracle(P0, "Overclocked Electromancer", 2, 2, ELECTROMANCER)
        .id();
    let squire = scenario.add_creature(P1, "Squire", 1, 1).id();
    let mut runner = scenario.build();
    runner.advance_to_combat();
    for _ in 0..10 {
        let action = match runner.state().waiting_for {
            WaitingFor::DeclareAttackers { .. } => break,
            // "You may pay {E}{E}{E}": there is none yet.
            WaitingFor::OptionalEffectChoice { .. } => {
                GameAction::DecideOptionalEffect { accept: false }
            }
            _ => GameAction::PassPriority,
        };
        runner.act(action).unwrap();
    }
    runner
        .declare_attackers(&[(electromancer, AttackTarget::Player(P1))])
        .unwrap();
    runner.advance_until_stack_empty();
    runner.pass_both_players();
    runner.declare_blockers(&[(squire, electromancer)]).unwrap();
    runner.combat_damage();
    runner.advance_until_stack_empty();
    assert_eq!(
        runner.state().players[0].energy,
        3,
        "4 damage on a 1/1 are 3 too many"
    );
}
