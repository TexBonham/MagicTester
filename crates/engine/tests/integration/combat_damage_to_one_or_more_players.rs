//! CR 603.2c: "Whenever one or more creatures you control deal combat damage to one or more
//! players" triggers once for the whole damage step, however many players were hit, and never
//! for damage to creatures (Contaminant Grafter, The Destined Thief).

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::PlayerId;

const P2: PlayerId = PlayerId(2);

const CONTAMINANT_GRAFTER: &str = "Trample, toxic 1\nWhenever one or more creatures you control deal combat damage to one or more players, proliferate.\nCorrupted — At the beginning of your end step, if an opponent has three or more poison counters, draw a card, then you may put a land card from your hand onto the battlefield.";
const THE_DESTINED_THIEF: &str = "The Destined Thief can't be blocked.\n{U}, {T}: Another target creature you control can't be blocked this turn.\nWhenever one or more creatures you control deal combat damage to one or more players, draw a card, then discard a card. If you have a full party, instead draw three cards.";

/// P0's creatures attack P1 and P2; `blocks` pairs a 3/3 of the defending player with an
/// attacker. Returns how often the source's trigger was put on the stack.
fn triggers_from_combat(
    name: &str,
    text: &str,
    attacks: &[PlayerId],
    blocks: &[usize],
) -> (usize, GameRunner) {
    let mut scenario = GameScenario::new_n_player(3, 42);
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1, P2] {
        scenario.with_library_top(player, &["Library Card"; 6]);
    }
    let source = scenario.add_creature_from_oracle(P0, name, 1, 9, text).id();
    let attackers: Vec<ObjectId> = attacks
        .iter()
        .map(|_| scenario.add_creature(P0, "Grizzly Bears", 2, 2).id())
        .collect();
    let blockers: Vec<ObjectId> = attacks
        .iter()
        .map(|player| scenario.add_creature(*player, "Hill Giant", 3, 3).id())
        .collect();
    let mut runner = scenario.build();
    runner.advance_to_combat();
    let declared: Vec<_> = attackers
        .iter()
        .zip(attacks)
        .map(|(attacker, player)| (*attacker, AttackTarget::Player(*player)))
        .collect();
    runner.declare_attackers(&declared).expect("the attack");

    let mut triggers = 0;
    let mut stacked = false;
    for _ in 0..200 {
        let waiting = runner
            .state()
            .stack
            .iter()
            .filter(|entry| entry.source_id == source)
            .count();
        // Count each occurrence once, when the triggers of the step come onto the stack.
        if waiting > 0 && !stacked {
            triggers += waiting;
        }
        stacked = waiting > 0;
        if matches!(
            runner.state().phase,
            Phase::EndCombat | Phase::PostCombatMain
        ) {
            break;
        }
        match runner.state().waiting_for.clone() {
            WaitingFor::DeclareBlockers { player, .. } => {
                let pairs: Vec<_> = blocks
                    .iter()
                    .filter(|index| attacks[**index] == player)
                    .map(|index| (blockers[*index], attackers[*index]))
                    .collect();
                runner.declare_blockers(&pairs).expect("the blocks");
            }
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).expect("pass");
            }
            WaitingFor::ProliferateChoice { .. } => {
                runner
                    .act(GameAction::SelectTargets {
                        targets: vec![TargetRef::Player(P1)],
                    })
                    .expect("proliferate P1");
            }
            _ => break,
        }
    }
    (triggers, runner)
}

#[test]
fn contaminant_grafter_ignores_damage_to_creatures() {
    let grafter = |attacks: &[PlayerId], blocks: &[usize]| {
        triggers_from_combat("Contaminant Grafter", CONTAMINANT_GRAFTER, attacks, blocks).0
    };
    assert_eq!(grafter(&[P1], &[0]), 0, "the only attacker was blocked");
    assert_eq!(grafter(&[P1], &[]), 1);
    assert_eq!(grafter(&[P1, P2], &[1]), 1, "one hit a player");
}

#[test]
fn contaminant_grafter_triggers_once_for_two_players() {
    assert_eq!(
        triggers_from_combat("Contaminant Grafter", CONTAMINANT_GRAFTER, &[P1, P2], &[]).0,
        1
    );
}

#[test]
fn the_destined_thief_triggers_once_for_the_whole_step() {
    for (attacks, blocks, expected) in [
        (vec![P1, P2], vec![], 1),
        (vec![P1, P1], vec![0], 1),
        (vec![P1, P2], vec![0, 1], 0),
    ] {
        let (triggers, _) =
            triggers_from_combat("The Destined Thief", THE_DESTINED_THIEF, &attacks, &blocks);
        assert_eq!(triggers, expected, "{attacks:?}, blocked: {blocks:?}");
    }
}
