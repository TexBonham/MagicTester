//! "Sacrifice this creature: … equal to its power": the power it last had on the battlefield,
//! with its counters, not the printed power of the card in the graveyard.

use engine::game::layers::evaluate_layers;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::keywords::Keyword;
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;

const SYR_GINGER: &str = "Syr Ginger has trample, hexproof, and haste as long as an opponent controls a planeswalker.\nWhenever another artifact you control is put into a graveyard from the battlefield, put a +1/+1 counter on Syr Ginger and scry 1.\n{2}, {T}, Sacrifice Syr Ginger: You gain life equal to its power.";
const BLAZING_BOMB: &str = "Whenever you cast a noncreature spell, if at least four mana was spent to cast it, put a +1/+1 counter on this creature.\nBlow Up — {T}, Sacrifice this creature: It deals damage equal to its power to target creature. Activate only as a sorcery.";
const WALL_OF_LIMBS: &str = "Defender (This creature can't attack.)\nWhenever you gain life, put a +1/+1 counter on this creature.\n{5}{B}{B}, Sacrifice this creature: Target player loses X life, where X is this creature's power.";
const LENA: &str = "When Lena enters, create a 1/1 white Soldier creature token for each nontoken creature you control.\nSacrifice Lena: Creatures you control with power less than Lena's power gain indestructible until end of turn.";
const GOLIATH: &str = "Scavenge {4}{G}{G} ({4}{G}{G}, Exile this card from your graveyard: Put a number of +1/+1 counters equal to this card's power on target creature. Scavenge only as a sorcery.)";
const MURDER: &str = "Destroy target creature.";

fn scenario_with_lands(color: ManaColor, lands: usize) -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for _ in 0..lands {
        scenario.add_basic_land(P0, color);
    }
    scenario
}

/// The counters of the set-up count in the power, as they do after any action of a game.
fn settled(scenario: GameScenario) -> GameRunner {
    let mut runner = scenario.build();
    evaluate_layers(runner.state_mut());
    runner
}

#[test]
fn life_equal_to_the_power_it_last_had() {
    let mut scenario = scenario_with_lands(ManaColor::Green, 2);
    let ginger = scenario
        .add_creature_from_oracle(P0, "Syr Ginger, the Meal Ender", 3, 1, SYR_GINGER)
        .with_plus_counters(2)
        .id();
    let mut runner = settled(scenario);
    let outcome = runner.activate(ginger, 0).resolve();
    outcome.assert_life_delta(P0, 5);
}

#[test]
fn damage_equal_to_the_power_it_last_had() {
    for (plus, minus, damage) in [(1, 0, 2), (3, 0, 4), (0, 0, 1)] {
        let mut scenario = scenario_with_lands(ManaColor::Red, 0);
        let bomb = scenario
            .add_creature_from_oracle(P0, "Blazing Bomb", 1, 1, BLAZING_BOMB)
            .with_plus_counters(plus)
            .with_minus_counters(minus)
            .id();
        let wall = scenario.add_creature(P1, "Wall of Stone", 0, 8).id();
        let mut runner = settled(scenario);
        let outcome = runner.activate(bomb, 0).target_object(wall).resolve();
        assert_eq!(outcome.damage_marked(wall), damage, "{plus} counters");
    }
}

#[test]
fn x_is_the_power_it_last_had() {
    let mut scenario = scenario_with_lands(ManaColor::Black, 7);
    let wall = scenario
        .add_creature_from_oracle(P0, "Wall of Limbs", 0, 3, WALL_OF_LIMBS)
        .with_plus_counters(4)
        .id();
    let mut runner = settled(scenario);
    let outcome = runner.activate(wall, 1).target_player(P1).resolve();
    outcome.assert_life_delta(P1, -4);
}

#[test]
fn creatures_are_compared_with_the_power_it_last_had() {
    let mut scenario = scenario_with_lands(ManaColor::White, 0);
    let lena = scenario
        .add_creature_from_oracle(P0, "Lena, Selfless Champion", 3, 3, LENA)
        .with_plus_counters(2)
        .id();
    let four = scenario.add_creature(P0, "Air Elemental", 4, 4).id();
    let five = scenario.add_creature(P0, "Serra Avatar", 5, 5).id();
    let mut runner = settled(scenario);
    runner.activate(lena, 0).resolve();
    let indestructible = |id| runner.state().objects[&id].has_keyword(&Keyword::Indestructible);
    assert!(indestructible(four), "four is less than Lena's five");
    assert!(!indestructible(five));
}

/// An ability used from the graveyard reads the card there, whatever it was before it died.
#[test]
fn scavenge_reads_the_power_of_the_card_in_the_graveyard() {
    let mut scenario = scenario_with_lands(ManaColor::Green, 6);
    let goliath = scenario
        .add_creature_from_oracle(P0, "Deadbridge Goliath", 5, 5, GOLIATH)
        .with_plus_counters(3)
        .id();
    let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let murder = scenario
        .add_spell_to_hand_from_oracle(P0, "Murder", true, MURDER)
        .id();
    let mut runner = settled(scenario);
    runner.cast(murder).target_object(goliath).resolve();
    let outcome = runner.activate(goliath, 0).target_object(bear).resolve();
    outcome.assert_power_toughness(bear, 7, 7);
}
