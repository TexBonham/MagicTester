//! CR 509.3 + CR 608.2c: "Whenever this creature blocks a creature, that creature doesn't untap
//! during its controller's next untap step" holds the attacker, not the blocker. With "blocks or
//! becomes blocked by a creature", "that creature" is always the other one.

use engine::game::combat::AttackTarget;
use engine::game::effects::attach::attach_to;
use engine::game::keywords::has_keyword;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::phase::Phase;
use engine::types::PlayerId;

const WALL_OF_FROST: &str = "Defender\nWhenever this creature blocks a creature, that creature doesn't untap during its controller's next untap step.";
const VERTIGO_SPAWN: &str = "Defender\nWhenever this creature blocks a creature, tap that creature. That creature doesn't untap during its controller's next untap step.";
const SHIELD_OF_THE_RIGHTEOUS: &str = "Equipped creature gets +0/+2 and has vigilance.\nWhenever equipped creature blocks a creature, that creature doesn't untap during its controller's next untap step.\nEquip {2}";
const BARROW_BLADE: &str = "Equipped creature gets +1/+1.\nWhenever equipped creature blocks or becomes blocked by a creature, that creature loses all abilities until end of turn.\nEquip {1}";

fn board() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Library Card"; 8]);
    }
    scenario
}

fn block(runner: &mut GameRunner, attacker: ObjectId, blocker: ObjectId) {
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(attacker, AttackTarget::Player(P1))])
        .expect("P0 attacks");
    runner.advance_until_stack_empty();
    if !matches!(
        runner.state().waiting_for,
        WaitingFor::DeclareBlockers { .. }
    ) {
        runner.pass_both_players();
    }
    runner
        .declare_blockers(&[(blocker, attacker)])
        .expect("P1 blocks");
    runner.advance_until_stack_empty();
}

/// Goes on without attacks to the main phase of `player`'s next turn.
fn next_turn_of(runner: &mut GameRunner, player: PlayerId) {
    let turn = runner.state().turn_number;
    for _ in 0..120 {
        let state = runner.state();
        if state.turn_number > turn
            && state.active_player == player
            && state.phase == Phase::PreCombatMain
        {
            return;
        }
        let action = match state.waiting_for {
            WaitingFor::DeclareAttackers { .. } => GameAction::DeclareAttackers {
                attacks: vec![],
                bands: vec![],
            },
            _ => GameAction::PassPriority,
        };
        runner.act(action).expect("the turn goes on");
    }
    panic!("no next turn: {:?}", runner.state().waiting_for);
}

fn tapped(runner: &GameRunner, id: ObjectId) -> bool {
    runner.state().objects[&id].tapped
}

/// P1's `blocker` blocks P0's Giant: it stays tapped in P0's next untap step and untaps in the one
/// after, and the blocker isn't held.
fn the_attacker_is_held(runner: &mut GameRunner, giant: ObjectId, blocker: ObjectId) {
    block(runner, giant, blocker);
    assert!(tapped(runner, giant));
    runner
        .state_mut()
        .objects
        .get_mut(&blocker)
        .expect("the blocker lives")
        .tapped = true;
    next_turn_of(runner, P1);
    assert!(!tapped(runner, blocker), "the blocker untaps");
    next_turn_of(runner, P0);
    assert!(tapped(runner, giant), "the attacker stays tapped");
    next_turn_of(runner, P0);
    assert!(!tapped(runner, giant), "once only");
}

#[test]
fn wall_of_frost_and_vertigo_spawn_hold_the_attacker() {
    for (name, text) in [
        ("Wall of Frost", WALL_OF_FROST),
        ("Vertigo Spawn", VERTIGO_SPAWN),
    ] {
        let mut scenario = board();
        let giant = scenario.add_creature(P0, "Hill Giant", 3, 3).id();
        let wall = scenario.add_creature_from_oracle(P1, name, 0, 7, text).id();
        let mut runner = scenario.build();
        the_attacker_is_held(&mut runner, giant, wall);
    }
}

#[test]
fn shield_of_the_righteous_holds_the_attacker() {
    let mut scenario = board();
    let giant = scenario.add_creature(P0, "Hill Giant", 3, 3).id();
    let ogre = scenario.add_creature(P1, "Gray Ogre", 2, 2).id();
    let shield = scenario
        .add_artifact_from_oracle(P1, "Shield of the Righteous", SHIELD_OF_THE_RIGHTEOUS)
        .with_subtypes(vec!["Equipment"])
        .id();
    let mut runner = scenario.build();
    attach_to(runner.state_mut(), shield, ogre);
    the_attacker_is_held(&mut runner, giant, ogre);
}

#[test]
fn barrow_blade_takes_the_abilities_of_the_other_creature() {
    for equipped_attacks in [true, false] {
        let mut scenario = board();
        let mut trampler = scenario.add_creature(P0, "Trampler", 3, 3);
        trampler.with_keyword(Keyword::Trample);
        let trampler = trampler.id();
        let mut reacher = scenario.add_creature(P1, "Reacher", 3, 3);
        reacher.with_keyword(Keyword::Reach);
        let reacher = reacher.id();
        let blade = scenario
            .add_artifact_from_oracle(P0, "Barrow-Blade", BARROW_BLADE)
            .with_subtypes(vec!["Equipment"])
            .id();
        let mut runner = scenario.build();
        let host = if equipped_attacks { trampler } else { reacher };
        attach_to(runner.state_mut(), blade, host);
        block(&mut runner, trampler, reacher);
        let objects = &runner.state().objects;
        assert_eq!(
            has_keyword(&objects[&trampler], &Keyword::Trample),
            equipped_attacks
        );
        assert_eq!(
            has_keyword(&objects[&reacher], &Keyword::Reach),
            !equipped_attacks
        );
    }
}
