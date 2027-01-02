//! CR 608.2c + CR 109.5: "each opponent sacrifices a creature … If you have the city's blessing,
//! instead each opponent sacrifices half the creatures they control": the second sentence replaces
//! the first or does nothing, and "you" stays the caster while an opponent sacrifices.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

const HUNGER: &str = "Ascend (If you control ten or more permanents, you get the city's blessing for the rest of the game.)\nEach opponent sacrifices a creature of their choice. If you have the city's blessing, instead each opponent sacrifices half the creatures they control of their choice, rounded up.";

/// P1 has five creatures when P0 casts Vona's Hunger: how many are left.
fn creatures_left(blessed: Option<PlayerId>) -> usize {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for _ in 0..5 {
        scenario.add_creature(P1, "Test Creature", 2, 2);
    }
    let hunger = scenario
        .add_spell_to_hand(P0, "Vona's Hunger", true)
        .from_oracle_text_with_keywords(&["Ascend"], HUNGER)
        .id();
    let mut runner = scenario.build();
    if let Some(player) = blessed {
        runner.state_mut().city_blessing.insert(player);
    }
    runner.cast(hunger).commit();
    settle(&mut runner);
    runner.battlefield_count(P1)
}

fn settle(runner: &mut GameRunner) {
    for _ in 0..40 {
        let action = match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return,
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::EffectZoneChoice { cards, count, .. } => GameAction::SelectCards {
                cards: cards.into_iter().take(count).collect(),
            },
            other => panic!("unexpected prompt {other:?}"),
        };
        runner.act(action).expect("a legal answer");
    }
    panic!("the spell never resolved");
}

#[test]
fn vonas_hunger_asks_for_the_casters_blessing() {
    for (blessed, left) in [(None, 4), (Some(P0), 2), (Some(P1), 4)] {
        assert_eq!(creatures_left(blessed), left, "{blessed:?} is blessed");
    }
}
