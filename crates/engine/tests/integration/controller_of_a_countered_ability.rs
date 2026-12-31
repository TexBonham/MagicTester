//! CR 608.2h: "Counter target spell, activated ability, or triggered ability. Its controller loses
//! life ..." After an ability was countered, its controller is still the player who controlled it.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const DENY_THE_WITCH: &str = "Counter target spell, activated ability, or triggered ability. Its controller loses life equal to the number of creatures you control.";
const ERTAI: &str = "Flash\nWhen Ertai Resurrected enters, choose up to one —\n• Counter target spell, activated ability, or triggered ability. Its controller draws a card.\n• Destroy another target creature or planeswalker. Its controller draws a card.";
const ROD_OF_RUIN: &str = "{T}: This artifact deals 1 damage to any target.";
const ELVISH_VISIONARY: &str = "When this creature enters, draw a card.";

/// P1's turn: their Rod is aimed at P0, and P0 has priority.
fn rod_on_the_stack(mut scenario: GameScenario) -> (GameRunner, ObjectId) {
    let rod = scenario
        .add_artifact_from_oracle(P1, "Rod of Ruin", ROD_OF_RUIN)
        .id();
    let mut runner = scenario.build();
    let state = runner.state_mut();
    state.active_player = P1;
    state.priority_player = P1;
    state.waiting_for = WaitingFor::Priority { player: P1 };
    runner
        .act(GameAction::ActivateAbility {
            source_id: rod,
            ability_index: 0,
            payment_mode: Default::default(),
        })
        .unwrap();
    runner
        .act(GameAction::ChooseTarget {
            target: Some(TargetRef::Player(P0)),
        })
        .unwrap();
    let ability = runner.state().stack.last().unwrap().id;
    runner.act(GameAction::PassPriority).unwrap();
    assert_eq!(
        runner.state().waiting_for,
        WaitingFor::Priority { player: P0 }
    );
    (runner, ability)
}

fn table() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Deck"; 5]);
    }
    scenario
}

#[test]
fn the_controller_of_an_activated_ability_loses_the_life() {
    let mut scenario = table();
    for name in ["Bear", "Ox", "Elk"] {
        scenario.add_creature(P0, name, 2, 2);
    }
    let deny = scenario
        .add_spell_to_hand_from_oracle(P0, "Deny the Witch", true, DENY_THE_WITCH)
        .id();
    let (mut runner, ability) = rod_on_the_stack(scenario);
    runner.cast(deny).target_object(ability).resolve();
    assert!(runner.state().stack.is_empty());
    assert_eq!((runner.life(P0), runner.life(P1)), (20, 17));
}

#[test]
fn ertai_gives_the_card_to_the_controller_of_the_ability() {
    let mut scenario = table();
    let ertai = scenario
        .add_creature_to_hand(P0, "Ertai Resurrected", 3, 2)
        .from_oracle_text_with_keywords(&["Flash"], ERTAI)
        .id();
    let (mut runner, ability) = rod_on_the_stack(scenario);
    drop(runner.cast(ertai).commit());
    for _ in 0..30 {
        let action = match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => break,
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::ModeChoice { .. } | WaitingFor::AbilityModeChoice { .. } => {
                GameAction::SelectModes { indices: vec![0] }
            }
            WaitingFor::TargetSelection { .. } | WaitingFor::TriggerTargetSelection { .. } => {
                GameAction::ChooseTarget {
                    target: Some(TargetRef::Object(ability)),
                }
            }
            other => panic!("unexpected question: {other:?}"),
        };
        runner.act(action).unwrap();
    }
    let hands = [0, 1].map(|seat| runner.state().players[seat].hand.len());
    assert_eq!(hands, [0, 1], "P1 controlled the ability");
    assert_eq!(runner.life(P0), 20, "the Rod's ability was countered");
}

#[test]
fn a_triggered_ability_and_a_spell_have_a_controller_too() {
    for counter_the_spell in [true, false] {
        let mut scenario = table();
        scenario.add_creature(P0, "Bear", 2, 2);
        let deny = scenario
            .add_spell_to_hand_from_oracle(P0, "Deny the Witch", true, DENY_THE_WITCH)
            .id();
        let visionary = scenario
            .add_creature_to_hand_from_oracle(P1, "Elvish Visionary", 1, 1, ELVISH_VISIONARY)
            .id();
        let mut runner = scenario.build();
        let state = runner.state_mut();
        state.active_player = P1;
        state.priority_player = P1;
        state.waiting_for = WaitingFor::Priority { player: P1 };
        drop(runner.cast(visionary).commit());
        if !counter_the_spell {
            runner.act(GameAction::PassPriority).unwrap();
            runner.act(GameAction::PassPriority).unwrap();
            assert_eq!(runner.state().objects[&visionary].zone, Zone::Battlefield);
        }
        let target = runner.state().stack.last().unwrap().id;
        runner.act(GameAction::PassPriority).unwrap();
        runner.cast(deny).target_object(target).resolve();
        assert!(runner.state().stack.is_empty());
        assert_eq!((runner.life(P0), runner.life(P1)), (20, 19));
        assert_eq!(runner.state().players[1].hand.len(), 0, "no card drawn");
    }
}
