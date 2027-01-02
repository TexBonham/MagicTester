//! CR 509.3b + CR 509.3d + CR 608.2c: "whenever a creature blocks this creature" and "blocks or
//! becomes blocked by this creature" are about blocks with this creature only, and "that creature"
//! is the other one, on whichever side it stands.

use engine::game::combat::AttackTarget;
use engine::game::effects::attach::attach_to;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::zones::Zone;
use engine::types::PlayerId;

const MIRROR_SHIELD: &str = "Equipped creature gets +0/+2 and has hexproof and \"Whenever a creature with deathtouch blocks or becomes blocked by this creature, destroy that creature.\"\nEquip {2} ({2}: Attach to target creature you control. Equip only as a sorcery.)";
const INTEGRANT: &str = "Artifact creatures you control have menace and \"Whenever a creature blocks this creature, that creature gets -1/-1 until end of turn.\"";

/// P0 attacks with these creatures and P1 makes these blocks: how many abilities triggered.
fn combat(
    runner: &mut GameRunner,
    attackers: &[ObjectId],
    blocks: &[(ObjectId, ObjectId)],
) -> usize {
    runner.advance_to_combat();
    let attacks: Vec<_> = attackers
        .iter()
        .map(|&id| (id, AttackTarget::Player(P1)))
        .collect();
    runner.declare_attackers(&attacks).expect("P0 attacks");
    if !matches!(
        runner.state().waiting_for,
        WaitingFor::DeclareBlockers { .. }
    ) {
        runner.pass_both_players();
    }
    runner.declare_blockers(blocks).expect("P1 blocks");
    let triggered = match &runner.state().waiting_for {
        WaitingFor::OrderTriggers { triggers, .. } => triggers.len(),
        _ => runner.state().stack.len(),
    };
    runner.advance_until_stack_empty();
    triggered
}

fn zone(runner: &GameRunner, id: ObjectId) -> Zone {
    runner.state().objects[&id].zone
}

/// Mirror Shield is on a 2/2 of that player; the other creature has deathtouch.
fn mirror_shield(shielded: PlayerId) -> (GameRunner, ObjectId, ObjectId, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let bearer = scenario.add_creature(shielded, "Test Bearer", 2, 2).id();
    let friend = scenario.add_creature(shielded, "Test Friend", 2, 2).id();
    let shield = scenario
        .add_artifact_from_oracle(shielded, "Mirror Shield", MIRROR_SHIELD)
        .with_subtypes(vec!["Equipment"])
        .id();
    let other = if shielded == P0 { P1 } else { P0 };
    let deadly = scenario
        .add_creature(other, "Test Snake", 1, 5)
        .deathtouch()
        .id();
    let mut runner = scenario.build();
    attach_to(runner.state_mut(), shield, bearer);
    (runner, bearer, friend, deadly)
}

#[test]
fn mirror_shield_destroys_a_deadly_blocker_before_damage() {
    let (mut runner, bearer, _, snake) = mirror_shield(P0);
    assert_eq!(combat(&mut runner, &[bearer], &[(snake, bearer)]), 1);
    assert_eq!(zone(&runner, snake), Zone::Graveyard);
    assert_eq!(zone(&runner, bearer), Zone::Battlefield);
}

#[test]
fn mirror_shield_destroys_a_deadly_attacker_that_it_blocks() {
    let (mut runner, bearer, _, snake) = mirror_shield(P1);
    assert_eq!(combat(&mut runner, &[snake], &[(bearer, snake)]), 1);
    assert_eq!(zone(&runner, snake), Zone::Graveyard);
    assert_eq!(zone(&runner, bearer), Zone::Battlefield);
}

#[test]
fn mirror_shield_ignores_the_blocks_of_others() {
    let (mut runner, _, friend, snake) = mirror_shield(P0);
    assert_eq!(combat(&mut runner, &[friend], &[(snake, friend)]), 0);
    assert_eq!(zone(&runner, snake), Zone::Battlefield);
}

/// Ruling: it "will trigger once for each of those creatures" that block one artifact creature; the
/// other artifact creatures that attack don't add to it.
#[test]
fn extraction_integrant_shrinks_each_blocker_once() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let integrant = scenario
        .add_creature_from_oracle(P0, "Extraction Integrant", 1, 1, INTEGRANT)
        .as_artifact_creature()
        .id();
    let golem = scenario
        .add_creature(P0, "Test Golem", 1, 9)
        .as_artifact_creature()
        .id();
    let ogre = scenario.add_creature(P0, "Test Ogre", 1, 9).id();
    let blockers = [(); 3].map(|()| scenario.add_creature(P1, "Test Blocker", 4, 4).id());
    let [first, second, third] = blockers;
    let mut runner = scenario.build();
    let triggered = combat(
        &mut runner,
        &[integrant, golem, ogre],
        &[(first, golem), (second, golem), (third, ogre)],
    );
    assert_eq!(triggered, 2);
    let power = blockers.map(|id| runner.state().objects[&id].power(Reader::Outside));
    assert_eq!(power, [Some(3), Some(3), Some(4)]);
    let mine = &runner.state().objects[&golem];
    assert_eq!(mine.power(Reader::Outside), Some(1));
}
