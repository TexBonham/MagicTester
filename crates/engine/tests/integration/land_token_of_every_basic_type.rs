//! CR 305.6 + CR 111.3: "create a tapped colorless land token named Everywhere that is every basic
//! land type". The name ends where the relative clause begins; the token is a land with the five
//! basic land types, so it taps for a mana of any color.

use engine::game::mana_sources::activatable_land_mana_options;
use engine::game::scenario::{GameScenario, P0};
use engine::types::card_type::CoreType;
use engine::types::mana::{ManaCost, ManaType};
use engine::types::phase::Phase;

const EVERYWHERE: &str = "Whenever this permanent enters or attacks, create a tapped colorless land token named Everywhere that is every basic land type.";

#[test]
fn everywhere_is_a_land_with_the_five_basic_types() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let overlord = scenario
        .add_creature_to_hand_from_oracle(P0, "Test Overlord", 6, 5, EVERYWHERE)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.cast(overlord).commit();
    runner.advance_until_stack_empty();

    let state = runner.state();
    let tokens: Vec<_> = state
        .battlefield
        .iter()
        .map(|id| &state.objects[id])
        .filter(|object| object.is_token)
        .collect();
    let [land] = tokens[..] else {
        panic!("one token: {tokens:?}");
    };
    assert_eq!(land.name, "Everywhere");
    assert_eq!(land.card_types.core_types, [CoreType::Land]);
    assert_eq!(
        land.card_types.subtypes,
        ["Plains", "Island", "Swamp", "Mountain", "Forest"]
    );
    assert!(land.tapped);
    assert!(land.color.is_empty());

    let land = land.id;
    runner.state_mut().objects.get_mut(&land).unwrap().tapped = false;
    let mut colors: Vec<ManaType> = activatable_land_mana_options(runner.state(), land, P0)
        .iter()
        .map(|option| option.mana_type)
        .collect();
    colors.sort();
    colors.dedup();
    let mut every = vec![
        ManaType::White,
        ManaType::Blue,
        ManaType::Black,
        ManaType::Red,
        ManaType::Green,
    ];
    every.sort();
    assert_eq!(colors, every);
}
