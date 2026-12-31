//! "Goad each creature target player controls" asks for that player; "goad each creature that
//! player controls" after combat damage takes the damaged one.

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::events::GameEvent;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;

const KOMAINU: &str = "Menace\nEquipped creature gets +2/+2 and has menace.\nWhenever this creature or equipped creature deals combat damage to a player, goad each creature that player controls.\nReconfigure {4} ({4}: Attach to target creature you control; or unattach from a creature. Reconfigure only as a sorcery. While attached, this isn't a creature.)";
const GEODE_RAGER: &str = "First strike\nLandfall — Whenever a land you control enters, goad each creature target player controls. (Until your next turn, those creatures attack each combat if able and attack a player other than you if able.)";
const FOREST: &str = "{T}: Add {G}.";

/// The attack of `attacker` on P1 goes through; the trigger is on the stack or has resolved.
fn hit(runner: &mut GameRunner, attacker: ObjectId) -> Vec<GameEvent> {
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(attacker, AttackTarget::Player(P1))])
        .unwrap();
    let mut events = Vec::new();
    for _ in 0..20 {
        match runner.state().waiting_for {
            WaitingFor::Priority { .. } if runner.state().phase == Phase::PostCombatMain => break,
            WaitingFor::Priority { .. } => {
                events.extend(runner.act(GameAction::PassPriority).unwrap().events);
            }
            WaitingFor::DeclareBlockers { .. } => {
                events.extend(runner.declare_blockers(&[]).unwrap().events);
            }
            _ => break,
        }
    }
    events
}

fn player_was_targeted(events: &[GameEvent]) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            GameEvent::BecomesTarget {
                target: TargetRef::Player(_),
                ..
            }
        )
    })
}

#[test]
fn each_creature_of_the_damaged_player_is_goaded() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::BeginCombat);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Plains"; 4]);
    }
    let komainu = scenario
        .add_creature_from_oracle(P0, "Komainu Battle Armor", 2, 2, KOMAINU)
        .id();
    let mine = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let theirs = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let mut runner = scenario.build();
    let events = hit(&mut runner, komainu);
    runner.advance_until_stack_empty();
    assert!(!player_was_targeted(&events));
    assert!(!runner.state().objects[&theirs].goaded_by.is_empty());
    assert!(runner.state().objects[&mine].goaded_by.is_empty());
}

#[test]
fn geode_rager_goads_the_creatures_of_a_target_player() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let rager = scenario
        .add_creature_from_oracle(P0, "Geode Rager", 4, 3, GEODE_RAGER)
        .id();
    let theirs = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let land = scenario
        .add_land_to_hand(P0, "Forest")
        .from_oracle_text(FOREST)
        .id();
    let mut runner = scenario.build();
    let card_id = runner.state().objects[&land].card_id;
    runner
        .act(GameAction::PlayLand {
            object_id: land,
            card_id,
        })
        .unwrap();
    let WaitingFor::TriggerTargetSelection { selection, .. } = &runner.state().waiting_for else {
        panic!("a player is a target: {:?}", runner.state().waiting_for);
    };
    assert_eq!(
        selection.current_legal_targets,
        [TargetRef::Player(P0), TargetRef::Player(P1)]
    );
    runner
        .act(GameAction::ChooseTarget {
            target: Some(TargetRef::Player(P1)),
        })
        .unwrap();
    runner.advance_until_stack_empty();
    assert!(!runner.state().objects[&theirs].goaded_by.is_empty());
    assert!(runner.state().objects[&rager].goaded_by.is_empty());
}
