//! CR 701.15a + CR 608.2c: "you may have that player gain control of Slicer until end of turn. If you
//! do, untap Slicer, goad it, and it can't be sacrificed this turn." Nobody targets Slicer: "it" is
//! the card itself, so it has to attack, and somebody else than its owner.

use engine::game::combat::AttackTarget;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

const SLICER: &str = "Double strike, haste\nAt the beginning of each opponent's upkeep, you may have that player gain control of Slicer until end of turn. If you do, untap Slicer, goad it, and it can't be sacrificed this turn. If you don't, convert it.";
const P2: PlayerId = PlayerId(2);

/// From P0's end step into P1's turn; P0 answers the "may", then P1 comes to declaring attackers.
fn lend(accept: bool) -> (GameRunner, ObjectId) {
    let mut scenario = GameScenario::new_n_player(3, 7);
    scenario.at_phase(Phase::End);
    for player in [P0, P1, P2] {
        scenario.with_library_top(player, &["Notes", "Notes"]);
    }
    let slicer = scenario
        .add_creature_from_oracle(P0, "Slicer, Hired Muscle", 3, 4, SLICER)
        .id();
    let mut runner = scenario.build();
    runner.state_mut().objects.get_mut(&slicer).unwrap().tapped = true;
    let mut asked = false;
    for _ in 0..60 {
        match runner.state().waiting_for.clone() {
            WaitingFor::OptionalEffectChoice { player, .. } => {
                assert_eq!(player, P0);
                asked = true;
                runner
                    .act(GameAction::DecideOptionalEffect { accept })
                    .unwrap();
            }
            WaitingFor::DeclareAttackers { player, .. } => {
                assert_eq!(player, P1);
                break;
            }
            _ if runner.state().active_player == P1
                && runner.state().phase == Phase::PostCombatMain =>
            {
                break;
            }
            _ => {
                runner.act(GameAction::PassPriority).unwrap();
            }
        }
    }
    assert!(asked);
    (runner, slicer)
}

#[test]
fn it_has_to_attack_and_not_its_owner() {
    let (mut runner, slicer) = lend(true);
    let object = &runner.state().objects[&slicer];
    assert_eq!(object.controller, P1);
    assert!(!object.tapped);
    assert_eq!(object.power(Reader::Outside), Some(3));
    assert!(
        runner.declare_attackers(&[]).is_err(),
        "a goaded creature attacks if able"
    );
    assert!(
        runner
            .declare_attackers(&[(slicer, AttackTarget::Player(P0))])
            .is_err(),
        "and a player other than the one who goaded it"
    );
    runner
        .declare_attackers(&[(slicer, AttackTarget::Player(P2))])
        .unwrap();
}

#[test]
fn declined_it_stays_and_is_not_goaded() {
    let (runner, slicer) = lend(false);
    let object = &runner.state().objects[&slicer];
    assert_eq!(object.controller, P0);
    assert!(object.goaded_by.is_empty());
}
