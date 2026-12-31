//! "Whenever a creature … with a counter on it leaves, … for each counter on it": the counters of
//! the creature that left, not of the permanent that has the ability.

use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;

const THE_OOZE: &str = "Whenever a creature you control with a +1/+1 counter on it leaves the battlefield, create a Mutagen token for each +1/+1 counter on it.\n{T}: Exile target card from a graveyard. Create a Mutagen token.";
const CLEOPATRA: &str = "Allies — At the beginning of your end step, put a +1/+1 counter on each of up to two other target legendary creatures.\nBetrayal — Whenever a legendary creature with counters on it dies, draw a card for each counter on it. You lose 2 life.";
const HANGARBACK_WALKER: &str = "When this creature dies, create a 1/1 colorless Thopter artifact creature token with flying for each +1/+1 counter on this creature.";
const MURDER: &str = "Destroy target creature.";

fn murder(scenario: &mut GameScenario) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, "Murder", true, MURDER)
        .id()
}

fn tokens(runner: &GameRunner, name: &str) -> usize {
    let state = runner.state();
    state
        .battlefield
        .iter()
        .filter(|id| state.objects[*id].is_token && state.objects[*id].name == name)
        .count()
}

#[test]
fn a_token_for_each_counter_of_the_creature_that_left() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_artifact_from_oracle(P0, "The Ooze", THE_OOZE);
    let bear = scenario
        .add_creature(P0, "Grizzly Bears", 2, 2)
        .with_plus_counters(3)
        .id();
    let murder = murder(&mut scenario);
    let mut runner = scenario.build();
    runner.cast(murder).target_object(bear).resolve();
    runner.advance_until_stack_empty();
    assert_eq!(tokens(&runner, "Mutagen"), 3);
}

#[test]
fn a_card_for_each_counter_of_the_legendary_creature_that_died() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario
        .add_creature_from_oracle(P0, "Cleopatra, Exiled Pharaoh", 2, 4, CLEOPATRA)
        .with_plus_counters(1);
    let isamaru = scenario
        .add_creature(P0, "Isamaru, Hound of Konda", 2, 2)
        .as_legendary()
        .with_plus_counters(2)
        .id();
    scenario.with_library_top(P0, &["Plains"; 5]);
    let murder = murder(&mut scenario);
    let mut runner = scenario.build();
    let life = runner.life(P0);
    runner.cast(murder).target_object(isamaru).resolve();
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().players[0].hand.len(), 2);
    assert_eq!(runner.life(P0), life - 2);
}

#[test]
fn a_creature_that_dies_itself_counts_its_own_counters() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let walker = scenario
        .add_creature_from_oracle(P0, "Hangarback Walker", 0, 0, HANGARBACK_WALKER)
        .with_plus_counters(2)
        .id();
    let murder = murder(&mut scenario);
    let mut runner = scenario.build();
    runner.cast(murder).target_object(walker).resolve();
    runner.advance_until_stack_empty();
    assert_eq!(tokens(&runner, "Thopter"), 2);
}
