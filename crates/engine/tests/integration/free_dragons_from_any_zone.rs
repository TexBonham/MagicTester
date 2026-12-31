//! "You may cast Dragon spells without paying their mana costs" (Dracogenesis) names no zone: a
//! Dragon that may be cast from exile or from the top of the library is free there, too. One with
//! an alternative cost of its own (escape) isn't: only one alternative cost can be used.

use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaCostShard};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{can_cast, cast, zone, Answers};

const DRACOGENESIS: &str = "You may cast Dragon spells without paying their mana costs.";
const RECKLESS_IMPULSE: &str =
    "Exile the top two cards of your library. Until the end of your next turn, you may play those cards.";
const MAGUS_OF_THE_FUTURE: &str = "Play with the top card of your library revealed.\nYou may play lands and cast spells from the top of your library.";
const UNDERWORLD_BREACH: &str = "Each nonland card in your graveyard has escape. The escape cost is equal to the card's mana cost plus exile three other cards from your graveyard. (You may cast cards from your graveyard for their escape cost.)\nAt the beginning of the end step, sacrifice this enchantment.";

/// Dracogenesis, a Dragon and a Giant for six mana each on top of the library, and no land.
fn table() -> (GameScenario, ObjectId, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_library_top(P0, &["Plains"; 3]);
    scenario.add_enchantment_from_oracle(P0, "Dracogenesis", DRACOGENESIS);
    let mut card = |name: &str, subtype: &str| {
        scenario
            .add_creature_to_library_top(P0, name, 4, 4)
            .with_subtypes(vec![subtype])
            .with_mana_cost(ManaCost::Cost {
                shards: vec![ManaCostShard::Red; 2],
                generic: 4,
            })
            .id()
    };
    let giant = card("Fire Giant", "Giant");
    let dragon = card("Shivan Dragon", "Dragon");
    (scenario, dragon, giant)
}

fn cast_for_nothing(mut runner: GameRunner, dragon: ObjectId) {
    assert!(can_cast(&runner, dragon));
    cast(&mut runner, dragon, &mut Answers::default());
    assert_eq!(zone(&runner, dragon), Zone::Battlefield);
}

#[test]
fn an_exiled_dragon_that_may_be_played_is_free() {
    let (mut scenario, dragon, giant) = table();
    let impulse = scenario
        .add_spell_to_hand_from_oracle(P0, "Reckless Impulse", false, RECKLESS_IMPULSE)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    cast(&mut runner, impulse, &mut Answers::default());
    assert_eq!(zone(&runner, dragon), Zone::Exile);
    assert_eq!(zone(&runner, giant), Zone::Exile);
    assert!(!can_cast(&runner, giant), "no Dragon: to be paid");
    cast_for_nothing(runner, dragon);
}

#[test]
fn a_dragon_on_top_of_the_library_is_free() {
    let (mut scenario, dragon, _) = table();
    scenario.add_creature_from_oracle(P0, "Magus of the Future", 2, 3, MAGUS_OF_THE_FUTURE);
    cast_for_nothing(scenario.build(), dragon);
}

#[test]
fn a_dragon_with_escape_costs_its_escape_cost() {
    let (mut scenario, _, _) = table();
    scenario.add_enchantment_from_oracle(P0, "Underworld Breach", UNDERWORLD_BREACH);
    scenario.with_graveyard(P0, &["Plains"; 4]);
    let dragon = scenario
        .add_creature_to_graveyard(P0, "Dragon Hatchling", 0, 1)
        .with_subtypes(vec!["Dragon"])
        .with_mana_cost(ManaCost::Cost {
            shards: vec![ManaCostShard::Red],
            generic: 1,
        })
        .id();
    assert!(!can_cast(&scenario.build(), dragon));
}
