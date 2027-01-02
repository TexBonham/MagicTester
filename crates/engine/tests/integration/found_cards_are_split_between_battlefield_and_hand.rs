//! CR 701.23a + CR 608.2c: "Search your library for up to three basic land cards and reveal them.
//! Put two of them onto the battlefield tapped and the other into your hand." The searcher says
//! which ones enter; the battlefield is served first when fewer cards were found.

use engine::game::scenario::{GameScenario, P0};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const BLOOM_KIN: &str = "This creature gets +1/+1 for each Forest you control.\nDisguise {4}{G}\nWhen this creature is turned face up, search your library for up to two Forest cards and reveal them. Put one of them onto the battlefield tapped and the other into your hand, then shuffle.";
const VIEWPOINT: &str = "Search your library for up to three basic land cards and reveal them. Put two of them onto the battlefield tapped and the other into your hand, then shuffle.";

#[test]
fn two_of_three_enter_tapped_and_the_other_is_kept() {
    for found in 1..=3 {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let lands: Vec<ObjectId> = ["Forest", "Island", "Swamp"]
            .map(|name| {
                scenario
                    .add_land_to_library_top(P0, name)
                    .with_subtypes(vec![name])
                    .as_basic()
                    .id()
            })
            .to_vec();
        let spell = scenario
            .add_spell_to_hand_from_oracle(P0, "Viewpoint Synchronization", false, VIEWPOINT)
            .id();
        let mut runner = scenario.build();
        runner.cast(spell).resolve();
        assert!(matches!(
            runner.state().waiting_for,
            WaitingFor::SearchChoice { player: P0, .. }
        ));
        runner
            .act(GameAction::SelectCards {
                cards: lands[..found].to_vec(),
            })
            .unwrap();
        if found == 3 {
            match &runner.state().waiting_for {
                WaitingFor::SearchPartitionChoice {
                    player,
                    primary_count,
                    ..
                } => assert_eq!((*player, *primary_count), (P0, 2)),
                other => panic!("which two enter? {other:?}"),
            }
            runner
                .act(GameAction::SelectCards {
                    cards: vec![lands[0], lands[2]],
                })
                .unwrap();
        }
        let entered: Vec<ObjectId> = match found {
            1 => vec![lands[0]],
            2 => vec![lands[0], lands[1]],
            _ => vec![lands[0], lands[2]],
        };
        for (index, land) in lands.iter().enumerate() {
            let object = &runner.state().objects[land];
            let expected = if entered.contains(land) {
                assert!(object.tapped);
                Zone::Battlefield
            } else if index < found {
                Zone::Hand
            } else {
                Zone::Library
            };
            assert_eq!(object.zone, expected, "{found} found, land {index}");
        }
    }
}

#[test]
fn one_of_two_enters_tapped_and_the_other_is_kept() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain).with_mana_pool(
        P0,
        (0..8)
            .map(|_| ManaUnit::new(ManaType::Green, ObjectId(0), false, vec![]))
            .collect(),
    );
    let lands = ["First Forest", "Second Forest"].map(|name| {
        scenario
            .add_land_to_library_top(P0, name)
            .with_subtypes(vec!["Forest"])
            .id()
    });
    let kin = scenario
        .add_creature_to_hand_from_oracle(P0, "Flourishing Bloom-Kin", 0, 0, BLOOM_KIN)
        .id();
    let mut runner = scenario.build();
    let card_id = runner.state().objects[&kin].card_id;
    runner
        .act(GameAction::PlayFaceDown {
            object_id: kin,
            card_id,
        })
        .unwrap();
    runner.advance_until_stack_empty();
    runner
        .act(GameAction::TurnFaceUp {
            object_id: kin,
            x: Some(0),
        })
        .unwrap();
    for _ in 0..10 {
        let action = match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => break,
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::SearchChoice { count, .. } => {
                assert_eq!(count, 2);
                GameAction::SelectCards {
                    cards: lands.to_vec(),
                }
            }
            WaitingFor::SearchPartitionChoice { primary_count, .. } => {
                assert_eq!(primary_count, 1);
                GameAction::SelectCards {
                    cards: vec![lands[1]],
                }
            }
            other => panic!("unexpected question: {other:?}"),
        };
        runner.act(action).unwrap();
    }
    let state = runner.state();
    assert_eq!(state.objects[&lands[0]].zone, Zone::Hand);
    let entered = &state.objects[&lands[1]];
    assert!(entered.zone == Zone::Battlefield && entered.tapped);
}
