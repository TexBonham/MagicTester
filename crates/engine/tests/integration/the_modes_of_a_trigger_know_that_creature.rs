//! CR 603.3c + CR 608.2c: a modal trigger goes on the stack before its mode is chosen. The mode
//! still means the creature that the trigger is about when it says "that creature", and every
//! chosen mode does.

use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;

const ONE: &str = "Whenever another creature you control enters, choose one \u{2014}\n\
\u{2022} Tap that creature.\n\
\u{2022} You gain 2 life.";

const BOTH: &str = "Whenever another creature you control enters, choose one or both \u{2014}\n\
\u{2022} Put a +1/+1 counter on that creature.\n\
\u{2022} Tap that creature.";

/// Casts a creature beside a watcher with `oracle`, chooses `modes`, lets everything resolve.
fn enter(oracle: &str, modes: &[usize]) -> (GameRunner, ObjectId, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let watcher = scenario
        .add_creature_from_oracle(P0, "Gate Warden", 1, 3, oracle)
        .id();
    let bears = scenario
        .add_creature_to_hand(P0, "Grizzly Bears", 2, 2)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    let card_id = runner.state().objects[&bears].card_id;
    runner
        .act(GameAction::CastSpell {
            object_id: bears,
            card_id,
            targets: vec![],
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("the creature is cast");
    let mut chosen = false;
    for _ in 0..12 {
        match &runner.state().waiting_for {
            WaitingFor::AbilityModeChoice { .. } => {
                chosen = true;
                runner
                    .act(GameAction::SelectModes {
                        indices: modes.to_vec(),
                    })
                    .expect("the modes are legal");
            }
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => break,
            _ => {
                runner.act(GameAction::PassPriority).expect("pass");
            }
        }
    }
    assert!(chosen, "the trigger asked for its mode");
    assert!(runner.state().stack.is_empty());
    (runner, watcher, bears)
}

#[test]
fn tap_that_creature_taps_the_one_that_entered() {
    let (runner, watcher, bears) = enter(ONE, &[0]);
    assert!(runner.state().objects[&bears].tapped);
    assert!(!runner.state().objects[&watcher].tapped);
    assert_eq!(runner.life(P0), 20);
}

#[test]
fn the_other_mode_leaves_it_alone() {
    let (runner, _, bears) = enter(ONE, &[1]);
    assert!(!runner.state().objects[&bears].tapped);
    assert_eq!(runner.life(P0), 22);
}

#[test]
fn both_modes_mean_the_creature_that_entered() {
    let (runner, watcher, bears) = enter(BOTH, &[0, 1]);
    let state = runner.state();
    assert!(state.objects[&bears].tapped);
    assert_eq!(
        state.objects[&bears]
            .counters
            .get(&CounterType::Plus1Plus1)
            .copied(),
        Some(1)
    );
    assert!(!state.objects[&watcher].tapped);
    assert!(state.objects[&watcher].counters.is_empty());
}
