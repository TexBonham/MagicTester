//! "Choose target creature with mana value less than X": with a single creature on the table X has
//! to be one more than its mana value, and nothing there has a number that great.

use engine::game::scenario::{GameScenario, P0, P1};
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{can_cast, cast, zone, Answers};

const MARCH: &str = "As an additional cost to cast this spell, you may exile any number of green cards from your hand. This spell costs {2} less to cast for each card exiled this way.\nChoose target creature with mana value less than X. Search your library for a creature card with the same name as that creature, put it onto the battlefield tapped, then shuffle.";

#[test]
fn a_march_finds_the_only_creature_there_is() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for _ in 0..4 {
        scenario.add_basic_land(P0, ManaColor::Green);
    }
    let bears_cost = ManaCost::Cost {
        shards: vec![ManaCostShard::Green],
        generic: 1,
    };
    let bear = scenario
        .add_creature(P1, "Grizzly Bears", 2, 2)
        .with_mana_cost(bears_cost.clone())
        .id();
    let other = scenario
        .add_creature_to_library_top(P0, "Grizzly Bears", 2, 2)
        .with_mana_cost(bears_cost)
        .id();
    let march = scenario
        .add_spell_to_hand_from_oracle(P0, "Green March", true, MARCH)
        .with_mana_cost(ManaCost::Cost {
            shards: vec![ManaCostShard::X, ManaCostShard::Green],
            generic: 0,
        })
        .id();
    let mut runner = scenario.build();
    assert!(can_cast(&runner, march));
    let mut answers = Answers::targeting(&[bear]);
    answers.x = 3;
    answers.picks = vec![other];
    cast(&mut runner, march, &mut answers);
    assert_eq!(zone(&runner, other), Zone::Battlefield);
}
