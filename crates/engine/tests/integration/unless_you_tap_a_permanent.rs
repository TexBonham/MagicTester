//! "Sacrifice it unless you tap an untapped permanent you control": the player chooses what to tap,
//! and the land stays (Command Bridge, Public Thoroughfare, Koskun Falls).

use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{play_land, settle, tapped, zone, Answers};

const COMMAND_BRIDGE: &str = "This land enters tapped.\nWhen this land enters, sacrifice it unless you tap an untapped permanent you control.\n{T}: Add one mana of any color.";

fn bridge_with(untapped: usize) -> (GameRunner, ObjectId, Vec<ObjectId>) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let bridge = scenario
        .add_land_to_hand(P0, "Command Bridge")
        .from_oracle_text(COMMAND_BRIDGE)
        .id();
    let others = (0..untapped)
        .map(|_| scenario.add_creature(P0, "Grizzly Bears", 2, 2).id())
        .collect();
    (scenario.build(), bridge, others)
}

fn enter(runner: &mut GameRunner, bridge: ObjectId, answers: &mut Answers) {
    play_land(runner, bridge, answers);
    settle(runner, answers);
}

#[test]
fn command_bridge_stays_for_a_tapped_permanent() {
    let (mut runner, bridge, others) = bridge_with(2);
    let mut answers = Answers {
        accept: true,
        picks: vec![others[1]],
        ..Answers::default()
    };
    enter(&mut runner, bridge, &mut answers);
    assert_eq!(zone(&runner, bridge), Zone::Battlefield);
    assert!(tapped(&runner, others[1]));
    assert!(!tapped(&runner, others[0]));
    // The Bridge itself is tapped, so it isn't offered.
    let asked = answers
        .asked
        .iter()
        .find(|asked| asked.prompt == "PayCost")
        .expect("what to tap is asked");
    assert_eq!(asked.offered, others);
}

/// The tapped Bridge is the only permanent: there is nothing to say yes to, so nothing is asked.
#[test]
fn command_bridge_is_sacrificed_without_a_permanent_to_tap() {
    let (mut runner, bridge, _) = bridge_with(0);
    let mut answers = Answers::yes();
    enter(&mut runner, bridge, &mut answers);
    assert_eq!(answers.count("UnlessPayment"), 0);
    assert_eq!(zone(&runner, bridge), Zone::Graveyard);
}

#[test]
fn command_bridge_is_sacrificed_when_nothing_is_to_be_tapped() {
    let (mut runner, bridge, others) = bridge_with(1);
    enter(&mut runner, bridge, &mut Answers::default());
    assert_eq!(zone(&runner, bridge), Zone::Graveyard);
    assert!(!tapped(&runner, others[0]));
}
