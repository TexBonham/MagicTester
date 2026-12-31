//! CR 402.2 + CR 109.5: "You have no maximum hand size for the rest of the game" is about the
//! player who got the effect. Every other player still discards down to seven.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

const WISDOM_OF_AGES: &str = "Return all instant and sorcery cards from your graveyard to your hand. You have no maximum hand size for the rest of the game.\nExile Wisdom of Ages.";
const PRAETORS_COUNSEL: &str = "Return all cards from your graveyard to your hand. Exile Praetor's Counsel. You have no maximum hand size for the rest of the game.";
const SPELLBOOK: &str = "You have no maximum hand size.";

/// Passes through the rest of this turn and the whole next one. Returns who had to discard down to
/// the maximum hand size, and how many cards.
fn discards_of_two_turns(runner: &mut GameRunner) -> Vec<(PlayerId, usize)> {
    let last = runner.state().turn_number + 1;
    let mut discards = Vec::new();
    for _ in 0..200 {
        if runner.state().turn_number > last {
            return discards;
        }
        match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            WaitingFor::DiscardToHandSize {
                player,
                count,
                cards,
            } => {
                discards.push((player, count));
                runner
                    .act(GameAction::SelectCards {
                        cards: cards[..count].to_vec(),
                    })
                    .unwrap();
            }
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    panic!("the turns never ended");
}

fn table(hand: usize) -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario
        .at_phase(Phase::PreCombatMain)
        .with_library_top(P0, &["Forest"; 20])
        .with_library_top(P1, &["Island"; 5])
        .with_cards_in_hand(P0, &vec!["Held"; hand])
        .with_cards_in_hand(P1, &["Held"; 8]);
    scenario
}

#[test]
fn the_other_player_still_discards() {
    for (name, text, hand, after) in [
        ("Wisdom of Ages", WISDOM_OF_AGES, 4, 9),
        ("Praetor's Counsel", PRAETORS_COUNSEL, 4, 9),
    ] {
        let mut scenario = table(hand);
        for _ in 0..5 {
            scenario.add_spell_to_graveyard(P0, "Old", false);
        }
        let spell = scenario
            .add_spell_to_hand_from_oracle(P0, name, false, text)
            .id();
        let mut runner = scenario.build();
        runner.cast(spell).commit();
        runner.advance_until_stack_empty();
        assert_eq!(runner.state().players[0].hand.len(), after, "{name}");
        assert_eq!(
            discards_of_two_turns(&mut runner),
            [(P1, 2)],
            "{name}: P0 keeps nine cards, P1 draws a ninth one and discards two"
        );
        assert_eq!(runner.state().players[0].hand.len(), after, "{name}");
        assert_eq!(runner.state().players[1].hand.len(), 7, "{name}");
    }
}

/// A game saved before the effect named its player.
#[test]
fn an_older_saved_effect_is_its_controllers() {
    let mut scenario = table(4);
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Wisdom of Ages", false, WISDOM_OF_AGES)
        .id();
    let mut runner = scenario.build();
    runner.cast(spell).commit();
    runner.advance_until_stack_empty();
    let carrier = *runner
        .state()
        .command_zone
        .iter()
        .find(|id| runner.state().objects[id].is_emblem)
        .expect("the effect is in the command zone");
    let carrier = runner.state_mut().objects.get_mut(&carrier).unwrap();
    carrier.static_definitions.get_mut(0).unwrap().affected = None;
    assert_eq!(discards_of_two_turns(&mut runner), [(P1, 2)]);
}

#[test]
fn a_permanent_that_says_so_is_unchanged() {
    let mut scenario = table(9);
    scenario.add_artifact_from_oracle(P0, "Spellbook", SPELLBOOK);
    let mut runner = scenario.build();
    assert_eq!(discards_of_two_turns(&mut runner), [(P1, 2)]);
    assert_eq!(runner.state().players[0].hand.len(), 9);
}
