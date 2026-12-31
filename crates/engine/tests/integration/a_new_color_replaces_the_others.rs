//! "Is black and is a Nightmare in addition to its other creature types" keeps the creature
//! types, not the colors; "in addition to its other colors and types" keeps both.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaColor::{self, Black, Green, Red};
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;

use crate::support::deck_play::{activate, cast, power_toughness, Answers};

const CHAINER: &str = "All Nightmares get +1/+1.\n{B}{B}{B}, Pay 3 life: Put target creature card from a graveyard onto the battlefield under your control. That creature is black and is a Nightmare in addition to its other creature types.\nWhen Chainer leaves the battlefield, exile all Nightmares.";
const DRALNUS_CRUSADE: &str = "All Goblins get +1/+1.\nAll Goblins are black and are Zombies in addition to their other creature types.";
const RISE_FROM_THE_GRAVE: &str = "Put target creature card from a graveyard onto the battlefield under your control. That creature is a black Zombie in addition to its other colors and types.";

fn table() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario
}

fn dead_bear(scenario: &mut GameScenario) -> ObjectId {
    scenario
        .add_creature_to_graveyard(P1, "Grizzly Bears", 2, 2)
        .with_subtypes(vec!["Bear"])
        .with_color(vec![Green])
        .id()
}

fn is(runner: &GameRunner, id: ObjectId, colors: &[ManaColor], subtypes: &[&str]) {
    let object = &runner.state().objects[&id];
    assert_eq!(object.color, colors);
    assert_eq!(object.card_types.subtypes, subtypes);
}

#[test]
fn chainer_makes_the_creature_black_only() {
    let mut scenario = table();
    let chainer = scenario
        .add_creature_from_oracle(P0, "Chainer, Dementia Master", 3, 3, CHAINER)
        .id();
    let bear = dead_bear(&mut scenario);
    scenario.with_mana_pool(
        P0,
        vec![ManaUnit::new(ManaType::Black, ObjectId(0), false, vec![]); 3],
    );
    let mut runner = scenario.build();
    activate(&mut runner, chainer, 0, &mut Answers::targeting(&[bear]));
    is(&runner, bear, &[Black], &["Bear", "Nightmare"]);
    assert_eq!(power_toughness(&runner, bear), (3, 3));
}

#[test]
fn dralnus_crusade_makes_goblins_black_only() {
    let mut scenario = table();
    let goblin = scenario
        .add_creature(P1, "Raging Goblin", 1, 1)
        .with_subtypes(vec!["Goblin"])
        .with_color(vec![Red])
        .id();
    scenario.add_enchantment_from_oracle(P0, "Dralnu's Crusade", DRALNUS_CRUSADE);
    let mut runner = scenario.build();
    engine::game::layers::flush_layers(runner.state_mut());
    is(&runner, goblin, &[Black], &["Goblin", "Zombie"]);
}

#[test]
fn rise_from_the_grave_keeps_the_color() {
    let mut scenario = table();
    let bear = dead_bear(&mut scenario);
    let rise = scenario
        .add_spell_to_hand_from_oracle(P0, "Rise from the Grave", false, RISE_FROM_THE_GRAVE)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    cast(&mut runner, rise, &mut Answers::targeting(&[bear]));
    is(&runner, bear, &[Green, Black], &["Bear", "Zombie"]);
}
