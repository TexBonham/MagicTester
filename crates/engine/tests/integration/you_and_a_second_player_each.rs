//! CR 608.2c: "You and <second player> each draw a card" for two more ways to name the second
//! player: the controller of the creatures that dealt the damage, and another target player.

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

const NELLY: &str = "Vigilance\nWhenever Nelly Borca attacks, suspect target creature. Then goad all suspected creatures. (A suspected creature has menace and can't block.)\nWhenever one or more creatures an opponent controls deal combat damage to one or more of your opponents, you and the controller of those creatures each draw a card.";
const SPLINTER: &str = "When Splinter enters, destroy up to one target tapped creature.\nWhen Splinter leaves the battlefield, you and another target player each draw a card.";
const MURDER: &str = "Destroy target creature.";
const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);

fn table() -> GameScenario {
    let mut scenario = GameScenario::new_n_player(4, 11);
    scenario.at_phase(Phase::PreCombatMain);
    for seat in 0..4 {
        for _ in 0..4 {
            scenario.add_card_to_library_top(PlayerId(seat), "Deck");
        }
    }
    scenario
}

fn hands(runner: &GameRunner) -> [usize; 4] {
    [P0, P1, P2, P3].map(|player| runner.state().players[usize::from(player.0)].hand.len())
}

/// P1 attacks these players with a creature each and nobody blocks.
fn nelly_sees(defenders: &[PlayerId]) -> [usize; 4] {
    let mut scenario = table();
    scenario.add_creature_from_oracle(P0, "Nelly Borca", 2, 4, NELLY);
    let attacks: Vec<_> = defenders
        .iter()
        .map(|&defender| {
            let attacker = scenario.add_creature(P1, "Elk", 3, 3).id();
            (attacker, AttackTarget::Player(defender))
        })
        .collect();
    let mut runner = scenario.build();
    let state = runner.state_mut();
    state.active_player = P1;
    state.priority_player = P1;
    state.waiting_for = WaitingFor::Priority { player: P1 };
    runner.advance_to_combat();
    runner.declare_attackers(&attacks).unwrap();
    for _ in 0..40 {
        if runner.state().phase == Phase::PostCombatMain {
            break;
        }
        match runner.state().waiting_for.clone() {
            WaitingFor::DeclareBlockers { .. } => runner.declare_blockers(&[]).unwrap(),
            WaitingFor::Priority { .. } => runner.act(GameAction::PassPriority).unwrap(),
            other => panic!("unexpected question: {other:?}"),
        };
    }
    for defender in defenders {
        assert!(runner.state().players[usize::from(defender.0)].life < 20);
    }
    hands(&runner)
}

#[test]
fn you_and_the_controller_of_those_creatures_each_draw() {
    assert_eq!(nelly_sees(&[P2]), [1, 1, 0, 0]);
    assert_eq!(
        nelly_sees(&[P2, P3, P3]),
        [1, 1, 0, 0],
        "once for all of them"
    );
    assert_eq!(nelly_sees(&[P0]), [0; 4], "you aren't your opponent");
}

#[test]
fn you_and_another_target_player_each_draw() {
    let mut scenario = table();
    let splinter = scenario
        .add_creature_from_oracle(P0, "Splinter", 2, 2, SPLINTER)
        .id();
    let murder = scenario
        .add_spell_to_hand_from_oracle(P0, "Murder", true, MURDER)
        .id();
    let mut runner = scenario.build();
    drop(runner.cast(murder).target_object(splinter).commit());
    while matches!(runner.state().waiting_for, WaitingFor::Priority { .. }) {
        runner.act(GameAction::PassPriority).unwrap();
    }
    let WaitingFor::TriggerTargetSelection {
        player,
        target_slots,
        ..
    } = runner.state().waiting_for.clone()
    else {
        panic!("a target is chosen: {:?}", runner.state().waiting_for);
    };
    assert_eq!(player, P0);
    let mut legal = target_slots[0].legal_targets.clone();
    legal.sort_by_key(|target| format!("{target:?}"));
    assert_eq!(legal, [P1, P2, P3].map(TargetRef::Player));
    runner
        .act(GameAction::ChooseTarget {
            target: Some(TargetRef::Player(P3)),
        })
        .unwrap();
    runner.advance_until_stack_empty();
    assert_eq!(hands(&runner), [1, 0, 0, 1]);
}
