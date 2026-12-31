//! "Draw a card for each tapped creature target opponent controls": one player is asked for, that
//! player is the only target, and their creatures count.

use engine::game::ability_utils::declared_targets_in_chain;
use engine::game::scenario::{GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

const P2: PlayerId = PlayerId(2);
const THEFT_OF_DREAMS: &str = "Draw a card for each tapped creature target opponent controls.";
/// Tamiyo, the Moon Sage's −2 on a sorcery.
const TAMIYO: &str = "Draw a card for each tapped creature target player controls.";

#[test]
fn one_question_one_target_and_the_creatures_of_that_player() {
    for (text, offered) in [(THEFT_OF_DREAMS, vec![P1, P2]), (TAMIYO, vec![P0, P1, P2])] {
        let mut scenario = GameScenario::new_n_player(3, 7);
        scenario.at_phase(Phase::PreCombatMain);
        let mut creatures = vec![];
        for (player, tapped) in [(P0, 1), (P1, 4), (P2, 2)] {
            for _ in 0..tapped {
                creatures.push(scenario.add_creature(player, "Grizzly Bears", 2, 2).id());
            }
            scenario.add_creature(player, "Untapped Bear", 2, 2);
        }
        let spell = scenario
            .add_spell_to_hand_from_oracle(P0, "Theft of Dreams", false, text)
            .id();
        scenario.with_library_top(P0, &["Plains"; 8]);
        let mut runner = scenario.build();
        for id in creatures {
            runner.state_mut().objects.get_mut(&id).unwrap().tapped = true;
        }
        let card_id = runner.state().objects[&spell].card_id;
        runner
            .act(GameAction::CastSpell {
                object_id: spell,
                card_id,
                targets: vec![],
                payment_mode: CastPaymentMode::Auto,
            })
            .unwrap();
        let WaitingFor::TargetSelection { target_slots, .. } = &runner.state().waiting_for else {
            panic!("a player is asked for: {:?}", runner.state().waiting_for);
        };
        assert_eq!(target_slots.len(), 1, "{text}");
        assert_eq!(
            target_slots[0].legal_targets,
            offered
                .into_iter()
                .map(TargetRef::Player)
                .collect::<Vec<_>>()
        );
        runner
            .act(GameAction::ChooseTarget {
                target: Some(TargetRef::Player(P2)),
            })
            .unwrap();
        let entry = runner.state().stack.last().expect("the spell is cast");
        assert_eq!(
            declared_targets_in_chain(entry.ability().unwrap()),
            [TargetRef::Player(P2)]
        );
        runner.advance_until_stack_empty();
        assert_eq!(runner.state().players[0].hand.len(), 2, "{text}");
    }
}
