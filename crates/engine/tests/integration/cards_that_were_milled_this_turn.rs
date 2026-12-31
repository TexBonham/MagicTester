//! "… in a graveyard that was milled this turn": a card that got there in another way, or on an
//! earlier turn, isn't meant.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::zones::move_to_zone;
use engine::types::ability::TargetRef;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{activate, can_cast, cast, zone, Answers};

const TATO: &str = "Landfall — Whenever a land you control enters, you may get two rad counters.\n{T}: Put target land card in a graveyard that was milled this turn onto the battlefield tapped under your control.";
const MASTER: &str = "When The Master enters, target player gets two rad counters.\n{T}: Put target creature card in a graveyard that was milled this turn onto the battlefield under your control. It's a green Mutant with base power and toughness 3/3. (It loses its other colors and creature types.)";
const RAUL: &str = "Once during each of your turns, you may cast a spell from among cards in your graveyard that were milled this turn.\n{T}: Each player mills a card.";

struct Board {
    runner: GameRunner,
    source: ObjectId,
    /// Two cards that P1 milled this turn.
    milled: [ObjectId; 2],
    /// In a graveyard since an earlier turn, discarded this turn, put there from the library this
    /// turn without being milled.
    others: [ObjectId; 3],
}

fn board(name: &str, text: &str, land: bool) -> Board {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let source = scenario.add_creature_from_oracle(P0, name, 1, 4, text).id();
    scenario.with_library_top(P0, &["Island"; 3]);
    let mut card = |scenario: &mut GameScenario, zone| {
        let mut card = match zone {
            Zone::Library => scenario.add_creature_to_library_top(P1, "Forest Bear", 2, 2),
            Zone::Hand => scenario.add_creature_to_hand(P1, "Forest Bear", 2, 2),
            _ => scenario.add_creature_to_graveyard(P1, "Forest Bear", 2, 2),
        };
        if land {
            card.as_land();
        }
        card.id()
    };
    let old = card(&mut scenario, Zone::Graveyard);
    let discarded = card(&mut scenario, Zone::Hand);
    let put = card(&mut scenario, Zone::Library);
    let milled = [
        card(&mut scenario, Zone::Library),
        card(&mut scenario, Zone::Library),
    ];
    let mill = scenario
        .add_spell_to_hand_from_oracle(P0, "Glimpse", false, "Target player mills two cards.")
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    let mut answers = Answers {
        targets: vec![TargetRef::Player(P1)],
        ..Answers::default()
    };
    cast(&mut runner, mill, &mut answers);
    for id in [discarded, put] {
        move_to_zone(runner.state_mut(), id, Zone::Graveyard, &mut Vec::new());
    }
    for id in milled {
        assert_eq!(zone(&runner, id), Zone::Graveyard);
    }
    Board {
        runner,
        source,
        milled,
        others: [old, discarded, put],
    }
}

/// Uses the {T} ability on the first milled card; the cards that it offered.
fn put(board: &mut Board) -> Vec<ObjectId> {
    let mut answers = Answers::targeting(&board.milled[..1]);
    activate(&mut board.runner, board.source, 0, &mut answers);
    let mut offered = answers
        .asked
        .iter()
        .find(|asked| asked.prompt == "TargetSelection")
        .expect("a card is asked for")
        .offered
        .clone();
    offered.sort_unstable();
    offered
}

#[test]
fn tato_farmer_takes_only_a_land_that_was_milled() {
    let mut board = board("Tato Farmer", TATO, true);
    let mut milled = board.milled.to_vec();
    milled.sort_unstable();
    assert_eq!(put(&mut board), milled);
    let land = &board.runner.state().objects[&board.milled[0]];
    assert_eq!(land.zone, Zone::Battlefield);
    assert_eq!(land.controller, P0);
    assert!(land.tapped);
    for id in board.others {
        assert_eq!(zone(&board.runner, id), Zone::Graveyard);
    }
}

#[test]
fn the_master_takes_only_a_creature_that_was_milled() {
    let mut board = board("The Master, Transcendent", MASTER, false);
    let mut milled = board.milled.to_vec();
    milled.sort_unstable();
    assert_eq!(put(&mut board), milled);
    let creature = &board.runner.state().objects[&board.milled[0]];
    assert_eq!(creature.controller, P0);
    assert_eq!(creature.power(Reader::Outside), Some(3));
    assert!(creature
        .card_types
        .subtypes
        .iter()
        .any(|subtype| subtype == "Mutant"));
}

#[test]
fn raul_casts_a_spell_that_was_milled_but_no_other() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let raul = scenario
        .add_creature_from_oracle(P0, "Raul, Trouble Shooter", 1, 4, RAUL)
        .id();
    scenario.with_library_top(P1, &["Island"; 3]);
    let spell = |scenario: &mut GameScenario, zone| {
        let mut card = match zone {
            Zone::Library => scenario.add_creature_to_library_top(P0, "Hill Giant", 3, 3),
            _ => scenario.add_creature_to_graveyard(P0, "Hill Giant", 3, 3),
        };
        card.with_mana_cost(ManaCost::generic(0)).id()
    };
    let old = spell(&mut scenario, Zone::Graveyard);
    let next = spell(&mut scenario, Zone::Library);
    let milled = spell(&mut scenario, Zone::Library);
    let mut runner = scenario.build();
    activate(&mut runner, raul, 0, &mut Answers::default());
    assert_eq!(zone(&runner, milled), Zone::Graveyard);
    assert_eq!(zone(&runner, next), Zone::Library);
    assert!(can_cast(&runner, milled));
    assert!(!can_cast(&runner, old), "it was there before");
    cast(&mut runner, milled, &mut Answers::default());
    assert_eq!(zone(&runner, milled), Zone::Battlefield);
}
