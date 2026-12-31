//! CR 603.7c + CR 608.2c: "Sacrifice those creatures at the beginning of the next end step." All of
//! them go, whatever put them onto the battlefield.

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const STORMSINGER: &str = "First strike\nWhenever this creature attacks, for each creature token you control that entered this turn, create a tapped and attacking token that's a copy of that token. At the beginning of the next end step, sacrifice those tokens.";
const WAKE_THE_DEAD: &str = "Cast this spell only during combat on an opponent's turn.\nReturn X target creature cards from your graveyard to the battlefield. Sacrifice those creatures at the beginning of the next end step.";
const WILL_RIKER: &str = "At the beginning of combat on your turn, reveal cards from the top of your library until you reveal two land cards. Put those land cards onto the battlefield and the rest on the bottom of your library in a random order. Sacrifice those lands at the beginning of your next end step.";
const RAISE_THE_ALARM: &str = "Create two 1/1 white Soldier creature tokens.";

/// Passes priority until `phase`, answering only what an attack asks for.
fn pass_to(runner: &mut GameRunner, phase: Phase) {
    for _ in 0..60 {
        if runner.state().phase == phase && runner.state().stack.is_empty() {
            return;
        }
        match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            WaitingFor::DeclareBlockers { .. } => {
                runner.declare_blockers(&[]).unwrap();
            }
            other => panic!("a question on the way to {phase:?}: {other:?}"),
        }
    }
    panic!("{phase:?} never came");
}

fn soldiers(runner: &GameRunner) -> usize {
    let state = runner.state();
    state
        .battlefield
        .iter()
        .filter(|id| state.objects[id].name == "Soldier")
        .count()
}

#[test]
fn both_copies_go_and_the_originals_stay() {
    let mut scenario = GameScenario::new();
    scenario
        .at_phase(Phase::PreCombatMain)
        .with_library_top(P1, &["Island", "Island"]);
    let singer = scenario
        .add_creature_from_oracle(P0, "Redoubled Stormsinger", 3, 3, STORMSINGER)
        .id();
    let alarm = scenario
        .add_spell_to_hand_from_oracle(P0, "Raise the Alarm", true, RAISE_THE_ALARM)
        .id();
    let mut runner = scenario.build();
    runner.cast(alarm).commit();
    runner.advance_until_stack_empty();
    assert_eq!(soldiers(&runner), 2);
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(singer, AttackTarget::Player(P1))])
        .unwrap();
    runner.advance_until_stack_empty();
    assert_eq!(soldiers(&runner), 4, "one copy of each token");
    pass_to(&mut runner, Phase::End);
    assert_eq!(soldiers(&runner), 2, "both copies are sacrificed");
    let copies_left = runner
        .state()
        .battlefield
        .iter()
        .filter(|id| {
            let object = &runner.state().objects[id];
            object.name == "Soldier" && object.tapped
        })
        .count();
    assert_eq!(copies_left, 0, "the copies attacked, the originals didn't");
}

#[test]
fn every_creature_that_was_returned_goes() {
    let mut scenario = GameScenario::new();
    scenario
        .at_phase(Phase::PreCombatMain)
        .with_library_top(P1, &["Island", "Island"]);
    let attacker = scenario.add_creature(P0, "Ox", 2, 4).id();
    let dead =
        ["Bear", "Elk", "Wurm"].map(|name| scenario.add_creature_to_graveyard(P1, name, 2, 2).id());
    let bystander = scenario.add_creature(P1, "Cat", 1, 1).id();
    let wake = scenario
        .add_spell_to_hand_from_oracle(P1, "Wake the Dead", true, WAKE_THE_DEAD)
        .with_mana_cost(ManaCost::Cost {
            shards: vec![ManaCostShard::X, ManaCostShard::Black],
            generic: 0,
        })
        .id();
    let mut runner = scenario.build();
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(attacker, AttackTarget::Player(P1))])
        .unwrap();
    for _ in 0..3 {
        runner.state_mut().players[1].mana_pool.add(ManaUnit::new(
            ManaType::Black,
            ObjectId(0),
            false,
            vec![],
        ));
    }
    runner.act(GameAction::PassPriority).unwrap();
    runner
        .cast(wake)
        .x(2)
        .target_objects(&[dead[0], dead[1]])
        .commit();
    runner.pass_both_players();
    let zones = |runner: &GameRunner| dead.map(|id| runner.state().objects[&id].zone);
    assert_eq!(
        zones(&runner),
        [Zone::Battlefield, Zone::Battlefield, Zone::Graveyard]
    );
    pass_to(&mut runner, Phase::End);
    assert_eq!(zones(&runner), [Zone::Graveyard; 3]);
    assert_eq!(runner.state().objects[&bystander].zone, Zone::Battlefield);
}

#[test]
fn both_revealed_lands_go() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::Upkeep);
    scenario.with_library_top(P0, &["Rest"]);
    let lands = ["Desert", "Quarry"].map(|name| scenario.add_land_to_library_top(P0, name).id());
    scenario.with_library_top(P0, &["Drawn"]);
    let own = scenario.add_basic_land(P0, ManaColor::Red);
    scenario.add_creature_from_oracle(P0, "Will Riker, First in the Field", 4, 3, WILL_RIKER);
    let mut runner = scenario.build();
    let zones = |runner: &GameRunner| lands.map(|id| runner.state().objects[&id].zone);
    pass_to(&mut runner, Phase::PreCombatMain);
    runner.advance_to_phase(Phase::BeginCombat);
    runner.advance_until_stack_empty();
    assert_eq!(zones(&runner), [Zone::Battlefield; 2]);
    for _ in 0..60 {
        if runner.state().phase == Phase::End && runner.state().stack.is_empty() {
            break;
        }
        match runner.state().waiting_for.clone() {
            WaitingFor::DeclareAttackers { .. } => {
                runner.declare_attackers(&[]).unwrap();
            }
            _ => {
                runner.act(GameAction::PassPriority).unwrap();
            }
        }
    }
    assert_eq!(zones(&runner), [Zone::Graveyard; 2]);
    assert_eq!(runner.state().objects[&own].zone, Zone::Battlefield);
}
