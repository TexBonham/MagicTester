//! CR 608.2c + CR 608.2e: "For each player who chose fame, gain control of a creature that player
//! controls until end of turn. Untap those creatures and they gain haste until end of turn." You
//! choose one creature for each such player, then you gain control of all of them together.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

const SEIZE_THE_SPOTLIGHT: &str = "Each opponent chooses fame or fortune. For each player who chose fame, gain control of a creature that player controls until end of turn. Untap those creatures and they gain haste until end of turn. For each player who chose fortune, you draw a card and create a Treasure token.";
const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);

/// Four players; each opponent has two tapped creatures. P0 cast the spell, the opponents gave
/// these answers, and P0 takes the second creature of everybody it is asked about.
fn spotlight(answers: [&str; 3]) -> (GameRunner, [[ObjectId; 2]; 3], usize) {
    let mut scenario = GameScenario::new_n_player(4, 7);
    scenario.at_phase(Phase::PostCombatMain);
    let creatures = [P1, P2, P3]
        .map(|player| ["Bear", "Elk"].map(|name| scenario.add_creature(player, name, 3, 3).id()));
    for player in [P0, P1, P2, P3] {
        scenario.with_library_top(player, &["Deck"; 5]);
    }
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Seize the Spotlight", false, SEIZE_THE_SPOTLIGHT)
        .id();
    let mut runner = scenario.build();
    for id in creatures.concat() {
        runner.state_mut().objects.get_mut(&id).unwrap().tapped = true;
    }
    runner.cast(spell).resolve();
    let mut asked = 0;
    for _ in 0..12 {
        let action = match runner.state().waiting_for.clone() {
            WaitingFor::VoteChoice { player, .. } => GameAction::ChooseOption {
                choice: answers[usize::from(player.0) - 1].to_string(),
            },
            WaitingFor::ChooseFromZoneOpponentChooser { candidates, .. } => {
                GameAction::ChooseZoneOpponentChooser {
                    opponent: candidates[0],
                }
            }
            WaitingFor::ChooseFromZoneChoice { player, cards, .. } => {
                assert_eq!(player, P0);
                let of = creatures
                    .iter()
                    .find(|both| both.iter().all(|id| cards.contains(id)))
                    .expect("the creatures of one player");
                assert_eq!(cards.len(), 2);
                assert_eq!(
                    controlled(&runner, creatures),
                    0,
                    "nothing changes hands before the last choice"
                );
                asked += 1;
                GameAction::SelectCards { cards: vec![of[1]] }
            }
            _ => break,
        };
        runner.act(action).unwrap();
    }
    assert!(matches!(
        runner.state().waiting_for,
        WaitingFor::Priority { .. }
    ));
    (runner, creatures, asked)
}

fn controlled(runner: &GameRunner, creatures: [[ObjectId; 2]; 3]) -> usize {
    creatures
        .concat()
        .iter()
        .filter(|id| runner.state().objects[id].controller == P0)
        .count()
}

#[test]
fn you_take_one_creature_of_each_player_who_chose_fame() {
    let (mut runner, creatures, asked) = spotlight(["fame", "fortune", "fame"]);
    assert_eq!(asked, 2);
    let hand = runner.state().players[0].hand.len();
    assert_eq!(hand, 1, "one card for the player who chose fortune");
    for (both, taken) in creatures.iter().zip([true, false, true]) {
        let state = runner.state();
        let kept = &state.objects[&both[0]];
        assert!(kept.tapped && kept.controller != P0);
        let elk = &state.objects[&both[1]];
        assert_eq!(elk.controller == P0, taken);
        assert_eq!(elk.tapped, !taken);
        assert_eq!(elk.has_keyword(&Keyword::Haste), taken);
    }
    runner.advance_to_phase(Phase::Upkeep);
    assert_eq!(controlled(&runner, creatures), 0, "until end of turn");
}

#[test]
fn nobody_chose_fame() {
    let (runner, creatures, asked) = spotlight(["fortune"; 3]);
    assert_eq!((asked, controlled(&runner, creatures)), (0, 0));
    assert_eq!(runner.state().players[0].hand.len(), 3);
}
