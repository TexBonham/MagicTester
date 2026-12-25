//! Cards of the five Commander decks, each played with its whole text.

use std::collections::BTreeMap;

use engine::game::scenario::{P0, P1};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaType::{Blue, Colorless};
use engine::types::zones::Zone;

use crate::support::deck_play::{
    activate, mana_pool, play_land, tap_for_mana, tapped, zone, Answers, Table,
};

// ----------------------------------------------------- Talon Gates of Madara

#[test]
fn talon_gates_phases_out_only_a_chosen_target() {
    for take in [false, true] {
        let mut table = Table::new(2);
        let gates = table.hand(P0, "Talon Gates of Madara");
        let mine = table.battlefield(P0, "Grizzly Bears");
        let theirs = table.battlefield(P1, "Craw Wurm");
        let mut runner = table.start();
        let targets = if take { vec![theirs] } else { vec![] };
        let mut answers = Answers::targeting(&targets);
        play_land(&mut runner, gates, &mut answers);
        assert_eq!(answers.count("TriggerTargetSelection"), 1);
        let out = |id: ObjectId| runner.state().objects[&id].is_phased_out();
        assert!(!out(mine), "target chosen: {take}");
        assert_eq!(out(theirs), take);
    }
}

#[test]
fn talon_gates_makes_mana_and_comes_from_the_hand_for_four() {
    let mut table = Table::new(2);
    let gates = table.battlefield(P0, "Talon Gates of Madara");
    let other = table.hand(P0, "Talon Gates of Madara");
    let bear = table.battlefield(P0, "Grizzly Bears");
    table.mana(P0, &[(Colorless, 5)]);
    let mut runner = table.start();

    // {1}, {T}: one mana of any color.
    activate(
        &mut runner,
        gates,
        1,
        &mut Answers {
            mana: vec![Blue],
            ..Default::default()
        },
    );
    assert!(tapped(&runner, gates));
    assert_eq!(
        mana_pool(&runner, P0),
        BTreeMap::from([(Blue, 1), (Colorless, 4)])
    );

    // {4}: from the hand onto the battlefield, where its first ability triggers.
    let mut answers = Answers::targeting(&[bear]);
    activate(&mut runner, other, 2, &mut answers);
    assert_eq!(zone(&runner, other), Zone::Battlefield);
    assert!(runner.state().objects[&bear].is_phased_out());
    assert_eq!(mana_pool(&runner, P0), BTreeMap::from([(Blue, 1)]));

    // {T}: {C}.
    tap_for_mana(&mut runner, other, Some(Colorless));
    assert_eq!(
        mana_pool(&runner, P0),
        BTreeMap::from([(Blue, 1), (Colorless, 1)])
    );
}
