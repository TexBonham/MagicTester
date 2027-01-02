//! "Enchanted creature … can't be enchanted by other Auras": the Aura that says so stays where it
//! is, and the others are put into their owners' graveyards (ruling on Consecrate Land).

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

use crate::support::deck_play::{can_cast, cast, zone, Answers};

const ANTI_MAGIC_AURA: &str = "Enchant creature\nEnchanted creature can't be the target of spells and can't be enchanted by other Auras.";
const CONSECRATE_LAND: &str =
    "Enchant land\nEnchanted land has indestructible and can't be enchanted by other Auras.";

fn aura(scenario: &mut GameScenario, player: PlayerId, name: &str, text: &str) -> ObjectId {
    scenario
        .add_creature_to_hand(player, name, 0, 0)
        .as_enchantment()
        .with_subtypes(vec!["Aura"])
        .from_oracle_text_with_keywords(&["enchant"], text)
        .with_mana_cost(ManaCost::zero())
        .id()
}

fn table() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Plains"; 4]);
    }
    scenario
}

fn hosts(runner: &GameRunner, id: ObjectId) -> Vec<ObjectId> {
    runner.state().objects[&id].attachments.clone()
}

#[test]
fn anti_magic_aura_stays_and_the_others_go() {
    let mut scenario = table();
    let courser = scenario.add_creature(P1, "Centaur Courser", 3, 3).id();
    let strength = aura(
        &mut scenario,
        P0,
        "Holy Strength",
        "Enchant creature\nEnchanted creature gets +1/+2.",
    );
    let anti_magic = aura(&mut scenario, P0, "Anti-Magic Aura", ANTI_MAGIC_AURA);
    let late = aura(
        &mut scenario,
        P0,
        "Unholy Strength",
        "Enchant creature\nEnchanted creature gets +2/+1.",
    );
    let mut runner = scenario.build();
    cast(&mut runner, strength, &mut Answers::targeting(&[courser]));
    assert_eq!(hosts(&runner, courser), [strength], "reach guard");

    cast(&mut runner, anti_magic, &mut Answers::targeting(&[courser]));
    assert_eq!(hosts(&runner, courser), [anti_magic]);
    assert_eq!(zone(&runner, anti_magic), Zone::Battlefield);
    assert_eq!(zone(&runner, strength), Zone::Graveyard);
    assert!(
        !can_cast(&runner, late),
        "the only creature can't be the target of spells"
    );
}

/// Enchanted by the one Aura, the land survives a Stone Rain.
#[test]
fn consecrate_land_stays_and_protects() {
    let mut scenario = table();
    let forest = scenario.add_basic_land(P0, ManaColor::Green);
    let growth = aura(
        &mut scenario,
        P0,
        "Wild Growth",
        "Enchant land\nWhenever enchanted land is tapped for mana, its controller adds an additional {G}.",
    );
    let consecrate = aura(&mut scenario, P0, "Consecrate Land", CONSECRATE_LAND);
    let rain = scenario
        .add_spell_to_hand_from_oracle(P0, "Stone Rain", false, "Destroy target land.")
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    cast(&mut runner, growth, &mut Answers::targeting(&[forest]));
    assert_eq!(hosts(&runner, forest), [growth], "reach guard");

    cast(&mut runner, consecrate, &mut Answers::targeting(&[forest]));
    assert_eq!(hosts(&runner, forest), [consecrate]);
    assert_eq!(zone(&runner, consecrate), Zone::Battlefield);
    assert_eq!(zone(&runner, growth), Zone::Graveyard);

    cast(&mut runner, rain, &mut Answers::targeting(&[forest]));
    assert_eq!(zone(&runner, forest), Zone::Battlefield);
    assert_eq!(hosts(&runner, forest), [consecrate]);
}
