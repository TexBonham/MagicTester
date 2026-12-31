//! "Choose an opponent. If that player has more cards in hand than you, draw cards equal to the
//! difference": the number and the comparison read the hand of the player who was chosen.

use engine::game::scenario::{GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

const P2: PlayerId = PlayerId(2);
const SANDSTONE_ORACLE: &str = "Flying\nWhen this creature enters, choose an opponent. If that player has more cards in hand than you, draw cards equal to the difference.";
const SLITHERMUSE: &str = "When this creature leaves the battlefield, choose an opponent. If that player has more cards in hand than you, draw cards equal to the difference.\nEvoke {3}{U} (You may cast this spell for its evoke cost. If you do, it's sacrificed when it enters.)";
const MURDER: &str = "Destroy target creature.";

/// My hand after the trigger of `text` has resolved with `chosen` as the opponent. The spells that
/// cause it are gone from my hand then, and `mine` other cards are left.
fn hand_after(name: &str, text: &str, leaves: bool, hands: [usize; 3], chosen: PlayerId) -> usize {
    let mut scenario = GameScenario::new_n_player(3, 7);
    scenario.at_phase(Phase::PreCombatMain);
    for (player, cards) in [P0, P1, P2].into_iter().zip(hands) {
        for _ in 0..cards {
            scenario.add_card_to_hand(player, "Plains");
        }
    }
    scenario.with_library_top(P0, &["Plains"; 8]);
    let spell = if leaves {
        let creature = scenario.add_creature_from_oracle(P0, name, 3, 3, text).id();
        let murder = scenario
            .add_spell_to_hand_from_oracle(P0, "Murder", true, MURDER)
            .id();
        (murder, Some(creature))
    } else {
        let creature = scenario
            .add_creature_to_hand_from_oracle(P0, name, 4, 4, text)
            .with_mana_cost(ManaCost::zero())
            .id();
        (creature, None)
    };
    let mut runner = scenario.build();
    match spell {
        (murder, Some(creature)) => drop(runner.cast(murder).target_object(creature).commit()),
        (creature, None) => drop(runner.cast(creature).commit()),
    }
    for _ in 0..40 {
        match runner.state().waiting_for.clone() {
            WaitingFor::NamedChoice { options, .. } => {
                assert_eq!(options.len(), 2, "one of two opponents: {options:?}");
                runner
                    .act(GameAction::ChooseOption {
                        choice: chosen.0.to_string(),
                    })
                    .unwrap();
            }
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => {
                return runner.state().players[0].hand.len();
            }
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            other => panic!("unexpected {other:?}"),
        }
    }
    panic!("the stack doesn't empty");
}

#[test]
fn sandstone_oracle_draws_the_difference_to_the_chosen_hand() {
    let hand =
        |hands, chosen| hand_after("Sandstone Oracle", SANDSTONE_ORACLE, false, hands, chosen);
    assert_eq!(hand([2, 5, 3], P1), 5);
    assert_eq!(
        hand([2, 5, 3], P2),
        3,
        "the chosen hand counts, not the biggest"
    );
    assert_eq!(hand([3, 6, 1], P2), 3, "a smaller hand draws nothing");
}

#[test]
fn slithermuse_does_it_as_it_leaves() {
    let hand = |hands, chosen| hand_after("Slithermuse", SLITHERMUSE, true, hands, chosen);
    assert_eq!(hand([1, 4, 2], P1), 4);
    assert_eq!(hand([1, 4, 2], P2), 2);
}
