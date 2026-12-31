//! "Loses all abilities and becomes a blue Frog with base power and toughness 1/1": colors and
//! creature types are replaced, but no card type is named, so an artifact or a land stays one
//! (ruling on Turn to Frog, Snakeform, Polymorphist's Jest).

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::card_type::{CoreType, Supertype};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost};
use engine::types::phase::Phase;

use crate::support::deck_play::{cast, power_toughness, Answers};

const TURN_TO_FROG: &str = "Until end of turn, target creature loses all abilities and becomes a blue Frog with base power and toughness 1/1.";
const SNAKEFORM: &str = "Until end of turn, target creature loses all abilities and becomes a green Snake with base power and toughness 1/1.\nDraw a card.";
const POLYMORPHISTS_JEST: &str = "Until end of turn, each creature target player controls loses all abilities and becomes a blue Frog with base power and toughness 1/1.";
const FROGIFY: &str = "Enchant creature\nEnchanted creature loses all abilities and is a blue Frog creature with base power and toughness 1/1. (It loses all other card types and creature types.)";

fn table() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_library_top(P0, &["Plains"; 3]);
    scenario
}

/// The game knows which subtypes are creature types.
fn start(scenario: GameScenario) -> GameRunner {
    let mut runner = scenario.build();
    runner.state_mut().all_creature_types = ["Frog", "Goblin", "Golem", "Snake"]
        .map(String::from)
        .to_vec();
    runner
}

fn spell(scenario: &mut GameScenario, name: &str, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, name, true, text)
        .with_mana_cost(ManaCost::zero())
        .id()
}

fn golem(scenario: &mut GameScenario) -> ObjectId {
    scenario
        .add_creature_from_oracle(P1, "Bosh, Iron Golem", 6, 7, "Trample")
        .as_artifact_creature()
        .as_legendary()
        .with_subtypes(vec!["Golem"])
        .id()
}

/// A Mountain that is a Goblin, too.
fn land_creature(scenario: &mut GameScenario) -> ObjectId {
    scenario
        .add_creature(P1, "Gobland", 2, 2)
        .as_land()
        .as_creature()
        .with_subtypes(vec!["Mountain", "Goblin"])
        .id()
}

/// A 1/1 of one color and one creature type, with exactly these card types.
fn assert_form(
    runner: &GameRunner,
    id: ObjectId,
    color: ManaColor,
    subtypes: &[&str],
    types: &[CoreType],
) {
    let object = &runner.state().objects[&id];
    let mut found = object.card_types.core_types.clone();
    found.sort_by_key(|core_type| format!("{core_type:?}"));
    assert_eq!(found, types, "{}", object.name);
    assert_eq!(object.card_types.subtypes, subtypes, "{}", object.name);
    assert_eq!(object.color, [color]);
    assert!(object.keywords.is_empty());
    assert_eq!(power_toughness(runner, id), (1, 1));
}

#[test]
fn an_artifact_creature_stays_an_artifact() {
    for (name, text, color, subtype) in [
        ("Turn to Frog", TURN_TO_FROG, ManaColor::Blue, "Frog"),
        ("Snakeform", SNAKEFORM, ManaColor::Green, "Snake"),
    ] {
        let mut scenario = table();
        let golem = golem(&mut scenario);
        let spell = spell(&mut scenario, name, text);
        let mut runner = start(scenario);
        cast(&mut runner, spell, &mut Answers::targeting(&[golem]));
        let types = [CoreType::Artifact, CoreType::Creature];
        assert_form(&runner, golem, color, &[subtype], &types);
        assert_eq!(
            runner.state().objects[&golem].card_types.supertypes,
            [Supertype::Legendary]
        );
    }
}

#[test]
fn a_land_creature_stays_a_land() {
    let mut scenario = table();
    let (golem, land) = (golem(&mut scenario), land_creature(&mut scenario));
    let jest = spell(&mut scenario, "Polymorphist's Jest", POLYMORPHISTS_JEST);
    let mut runner = start(scenario);
    let mut answers = Answers {
        targets: vec![TargetRef::Player(P1)],
        ..Answers::default()
    };
    cast(&mut runner, jest, &mut answers);
    let blue = ManaColor::Blue;
    let artifact = [CoreType::Artifact, CoreType::Creature];
    assert_form(&runner, golem, blue, &["Frog"], &artifact);
    let types = [CoreType::Creature, CoreType::Land];
    assert_form(&runner, land, blue, &["Mountain", "Frog"], &types);
}

/// "Is a blue Frog creature" names the card type, and that replaces the others.
#[test]
fn frogify_leaves_only_a_creature() {
    let mut scenario = table();
    let golem = golem(&mut scenario);
    let frogify = scenario
        .add_enchantment_to_hand_from_oracle(P0, "Frogify", "")
        .with_subtypes(vec!["Aura"])
        .from_oracle_text_with_keywords(&["Enchant"], FROGIFY)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = start(scenario);
    cast(&mut runner, frogify, &mut Answers::targeting(&[golem]));
    let types = [CoreType::Creature];
    assert_form(&runner, golem, ManaColor::Blue, &["Frog"], &types);
}
