//! "Target creature you control fights up to one target creature …": only the creature it fights
//! may be left out. Ruling on Smell Fear: "You must choose at least one creature you control as a
//! target to cast this spell. If you don't choose a creature you don't control as a target, no
//! fight will occur."

use engine::ai_support::legal_actions;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const SMELL_FEAR: &str = "Proliferate. (Choose any number of permanents and/or players, then give each another counter of each kind already there.)\nTarget creature you control fights up to one target creature you don't control.";
const YOSHIMARU: &str = "When Yoshimaru enters, another target creature you control fights up to one target creature an opponent controls. (Each deals damage equal to its power to the other.)\n{6}: Put a +1/+1 counter on target nonlegendary creature.";
const GUT: &str = "When Gut enters, up to one target creature you control fights target creature you don't control. If the creature you don't control would die this turn, exile it instead.";

fn choose(runner: &mut GameRunner, target: Option<ObjectId>) {
    runner
        .act(GameAction::ChooseTarget {
            target: target.map(TargetRef::Object),
        })
        .unwrap();
}

/// Whether each slot that is asked for may stay empty.
fn may_stay_empty(runner: &GameRunner) -> Vec<bool> {
    match &runner.state().waiting_for {
        WaitingFor::TargetSelection { target_slots, .. }
        | WaitingFor::TriggerTargetSelection { target_slots, .. } => {
            target_slots.iter().map(|slot| slot.optional).collect()
        }
        other => panic!("targets are asked for: {other:?}"),
    }
}

fn cast(runner: &mut GameRunner, card: ObjectId) {
    let cast = legal_actions(runner.state())
        .into_iter()
        .find(|action| matches!(action, GameAction::CastSpell { object_id, .. } if *object_id == card))
        .expect("the card can be cast");
    runner.act(cast).unwrap();
}

/// Passes until the stack is empty; `proliferated` gets another counter on the way.
fn resolve(runner: &mut GameRunner, proliferated: ObjectId) {
    for _ in 0..20 {
        let action = match runner.state().waiting_for {
            WaitingFor::ProliferateChoice { .. } => GameAction::SelectTargets {
                targets: vec![TargetRef::Object(proliferated)],
            },
            _ if runner.state().stack.is_empty() => return,
            _ => GameAction::PassPriority,
        };
        runner.act(action).unwrap();
    }
    panic!("the stack never empties");
}

#[test]
fn without_a_creature_of_mine_the_spell_cant_be_cast() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_creature(P1, "Raging Goblin", 1, 1);
    let smell_fear = scenario
        .add_spell_to_hand_from_oracle(P0, "Smell Fear", false, SMELL_FEAR)
        .id();
    let runner = scenario.build();
    assert!(!legal_actions(runner.state()).iter().any(
        |action| matches!(action, GameAction::CastSpell { object_id, .. } if *object_id == smell_fear)
    ));
}

#[test]
fn with_my_creature_alone_there_is_no_fight() {
    for fought in [false, true] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let bear = scenario
            .add_creature(P0, "Grizzly Bears", 2, 2)
            .with_plus_counters(1)
            .id();
        scenario.add_creature(P0, "Runeclaw Bear", 2, 2);
        let goblin = scenario.add_creature(P1, "Raging Goblin", 1, 1).id();
        let smell_fear = scenario
            .add_spell_to_hand_from_oracle(P0, "Smell Fear", false, SMELL_FEAR)
            .id();
        let mut runner = scenario.build();
        cast(&mut runner, smell_fear);
        assert_eq!(may_stay_empty(&runner), [false, true]);
        choose(&mut runner, Some(bear));
        choose(&mut runner, fought.then_some(goblin));
        resolve(&mut runner, bear);
        let state = runner.state();
        assert_eq!(
            state.objects[&bear].counters(Reader::Outside)[&CounterType::Plus1Plus1],
            2
        );
        let zone = if fought {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        };
        assert_eq!(state.objects[&goblin].zone, zone);
        assert_eq!(state.objects[&smell_fear].zone, Zone::Graveyard);
    }
}

#[test]
fn a_trigger_needs_my_other_creature_too() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_creature(P0, "Grizzly Bears", 2, 2);
    scenario.add_creature(P0, "Runeclaw Bear", 2, 2);
    scenario.add_creature(P1, "Raging Goblin", 1, 1);
    let yoshimaru = scenario
        .add_creature_to_hand_from_oracle(P0, "Yoshimaru, Scrappy Stray", 1, 1, YOSHIMARU)
        .id();
    let mut runner = scenario.build();
    cast(&mut runner, yoshimaru);
    runner.pass_both_players();
    assert_eq!(may_stay_empty(&runner), [false, true]);
}

/// The other way round: "up to one target creature you control fights target creature …".
#[test]
fn the_number_can_stand_with_the_creature_that_fights() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_creature(P0, "Grizzly Bears", 2, 2);
    let goblin = scenario.add_creature(P1, "Raging Goblin", 1, 1).id();
    scenario.add_creature(P1, "Goblin Piker", 2, 1);
    let gut = scenario
        .add_creature_to_hand_from_oracle(P0, "Gut, Fanatical Priestess", 4, 3, GUT)
        .id();
    let mut runner = scenario.build();
    cast(&mut runner, gut);
    runner.pass_both_players();
    assert_eq!(may_stay_empty(&runner), [true, false]);
    choose(&mut runner, None);
    choose(&mut runner, Some(goblin));
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().objects[&goblin].zone, Zone::Battlefield);
}
