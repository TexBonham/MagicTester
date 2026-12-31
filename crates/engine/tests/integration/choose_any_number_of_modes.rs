//! "Choose any number —" lets the player choose no mode at all (rulings on Rankle, Master of
//! Pranks); "choose one or more —" doesn't.

use engine::ai_support::legal_actions;
use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{settle, zone, Answers};

const RANKLE: &str = "Flying, haste\nWhenever Rankle deals combat damage to a player, choose any number —\n• Each player discards a card.\n• Each player loses 1 life and draws a card.\n• Each player sacrifices a creature of their choice.";

struct Hit {
    runner: GameRunner,
    rankle: ObjectId,
    hands: [ObjectId; 2],
    drawn: [ObjectId; 2],
}

/// Rankle has just dealt combat damage; its controller is asked for modes. Each player holds one
/// card and will draw one.
fn hit() -> Hit {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let rankle = scenario
        .add_creature_from_oracle(P0, "Rankle, Master of Pranks", 3, 3, RANKLE)
        .id();
    let hands = [P0, P1].map(|player| scenario.add_card_to_hand(player, "Plains"));
    let drawn = [P0, P1].map(|player| scenario.add_card_to_library_top(player, "Island"));
    let mut runner = scenario.build();
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(rankle, AttackTarget::Player(P1))])
        .expect("Rankle attacks");
    for _ in 0..12 {
        if matches!(
            runner.state().waiting_for,
            WaitingFor::AbilityModeChoice { .. }
        ) {
            break;
        }
        let action = match runner.state().waiting_for {
            WaitingFor::DeclareBlockers { .. } => GameAction::DeclareBlockers {
                assignments: vec![],
            },
            _ => GameAction::PassPriority,
        };
        runner.act(action).expect("combat goes on");
    }
    assert_eq!(runner.waiting_for_kind(), "AbilityModeChoice");
    Hit {
        runner,
        rankle,
        hands,
        drawn,
    }
}

fn choose(runner: &mut GameRunner, modes: &[usize]) {
    runner
        .act(GameAction::SelectModes {
            indices: modes.to_vec(),
        })
        .expect("the modes are accepted");
    let mut answers = Answers::default();
    settle(runner, &mut answers);
}

#[test]
fn rankle_may_do_nothing() {
    let Hit {
        mut runner,
        rankle,
        hands,
        drawn,
    } = hit();
    assert!(legal_actions(runner.state()).contains(&GameAction::SelectModes { indices: vec![] }));
    choose(&mut runner, &[]);
    assert_eq!(zone(&runner, rankle), Zone::Battlefield);
    for card in hands {
        assert_eq!(zone(&runner, card), Zone::Hand);
    }
    for card in drawn {
        assert_eq!(zone(&runner, card), Zone::Library);
    }
    assert_eq!((runner.life(P0), runner.life(P1)), (20, 17));
}

/// All three modes are still there, in the order printed: discard, then draw, then sacrifice.
#[test]
fn rankle_may_do_everything() {
    let Hit {
        mut runner,
        rankle,
        hands,
        drawn,
    } = hit();
    choose(&mut runner, &[0, 1, 2]);
    for card in hands {
        assert_eq!(zone(&runner, card), Zone::Graveyard);
    }
    for card in drawn {
        assert_eq!(zone(&runner, card), Zone::Hand);
    }
    assert_eq!((runner.life(P0), runner.life(P1)), (19, 16));
    assert_eq!(zone(&runner, rankle), Zone::Graveyard);
}
