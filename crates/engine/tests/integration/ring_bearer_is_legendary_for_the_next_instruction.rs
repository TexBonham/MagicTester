//! "The Ring tempts you. Search your library for a card that shares a color with a legendary
//! creature you control": the Ring-bearer chosen a moment ago is legendary already.

use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::actions::GameAction;
use engine::types::card_type::CoreType;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;

const RINGSIGHT: &str = "The Ring tempts you. Search your library for a card that shares a color with a legendary creature you control, reveal it, put it into your hand, then shuffle.";
const RING_GOES_SOUTH: &str = "The Ring tempts you. Then reveal cards from the top of your library until you reveal X land cards, where X is the number of legendary creatures you control. Put those land cards onto the battlefield tapped and the rest on the bottom of your library in a random order.";

/// Casts the spell with `bears` green creatures on the table; the first becomes the bearer.
fn tempted(spell_text: &str, bears: usize) -> (GameRunner, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let bearers: Vec<_> = (0..bears)
        .map(|_| {
            scenario
                .add_creature(P0, "Centaur Courser", 3, 3)
                .with_color(vec![ManaColor::Green])
                .id()
        })
        .collect();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Ring Spell", false, spell_text)
        .id();
    let warrior = scenario
        .add_creature_to_library_top(P0, "Elvish Warrior", 2, 3)
        .with_color(vec![ManaColor::Green])
        .id();
    scenario.add_land_to_library_top(P0, "Forest");
    let mut runner = scenario.build();
    runner.cast(spell).commit();
    for _ in 0..6 {
        match runner.state().waiting_for {
            WaitingFor::ChooseRingBearer { .. } => {
                runner
                    .act(GameAction::ChooseRingBearer { target: bearers[0] })
                    .unwrap();
                break;
            }
            WaitingFor::Priority { .. } if !runner.state().stack.is_empty() => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            _ => break,
        }
    }
    (runner, warrior)
}

#[test]
fn a_card_of_the_new_ring_bearer_s_color_is_found() {
    for bears in [1, 2] {
        let (runner, warrior) = tempted(RINGSIGHT, bears);
        let WaitingFor::SearchChoice { cards, .. } = &runner.state().waiting_for else {
            panic!("{bears} creatures: {:?}", runner.state().waiting_for);
        };
        assert_eq!(cards, &[warrior], "{bears} creatures");
    }
}

#[test]
fn a_land_for_the_new_ring_bearer() {
    for bears in [1, 2] {
        let (mut runner, _) = tempted(RING_GOES_SOUTH, bears);
        runner.advance_until_stack_empty();
        let state = runner.state();
        let lands = state
            .battlefield
            .iter()
            .filter(|id| {
                state.objects[*id]
                    .card_types
                    .core_types
                    .contains(&CoreType::Land)
            })
            .count();
        assert_eq!(lands, 1, "{bears} creatures");
    }
}
