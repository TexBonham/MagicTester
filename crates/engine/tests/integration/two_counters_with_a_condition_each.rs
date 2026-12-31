//! CR 122.1 + CR 608.2c: "Put a +1/+1 counter on it if it's a creature and a loyalty counter on it if
//! it's a planeswalker." Each counter has its own condition: a creature gets the first, a
//! planeswalker the second, a permanent that is both gets both.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameScenario, P0};
use engine::types::card_type::CoreType;
use engine::types::counter::CounterType;
use engine::types::phase::Phase;

const FORGE_OF_HEROES: &str = "{T}: Add {C}.\n{T}: Choose target commander that entered this turn. Put a +1/+1 counter on it if it's a creature and a loyalty counter on it if it's a planeswalker.";

/// The +1/+1 and the loyalty counters on a commander of these types.
fn counters_on(types: &[CoreType]) -> (u32, u32) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let forge = scenario
        .add_land_from_oracle(P0, "Forge of Heroes", FORGE_OF_HEROES)
        .id();
    let commander = scenario.add_creature(P0, "Commander", 3, 3).id();
    if types.contains(&CoreType::Planeswalker) {
        scenario.with_counter(commander, CounterType::Loyalty, 4);
    }
    let mut runner = scenario.build();
    let state = runner.state_mut();
    let turn = state.turn_number;
    let object = state.objects.get_mut(&commander).unwrap();
    object.is_commander = true;
    object.entered_battlefield_turn = Some(turn);
    object.card_types.core_types = types.to_vec();
    object.base_card_types.core_types = types.to_vec();
    runner.activate(forge, 1).target_object(commander).resolve();
    let counters = runner.state().objects[&commander].counters(Reader::Outside);
    let of = |kind| counters.get(&kind).copied().unwrap_or(0);
    (of(CounterType::Plus1Plus1), of(CounterType::Loyalty))
}

#[test]
fn each_counter_asks_for_its_own_type() {
    assert_eq!(counters_on(&[CoreType::Creature]), (1, 0));
    assert_eq!(counters_on(&[CoreType::Planeswalker]), (0, 5));
    assert_eq!(
        counters_on(&[CoreType::Creature, CoreType::Planeswalker]),
        (1, 5)
    );
    assert_eq!(counters_on(&[CoreType::Artifact]), (0, 0));
}
