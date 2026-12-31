//! "Other Faeries you control have shroud" is about every Faerie permanent, Bitterblossom among
//! them; "other Faerie creatures you control get +1/+1" is about creatures.

use engine::game::keywords::has_keyword;
use engine::game::layers::flush_layers;
use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::ManaType;
use engine::types::phase::Phase;

use crate::support::deck_play::{activate, power_toughness, Answers, Table};

const SCION_OF_OONA: &str = "Flash\nFlying\nOther Faerie creatures you control get +1/+1.\nOther Faeries you control have shroud. (They can't be the targets of spells or abilities.)";
const TIMBER_PROTECTOR: &str = "Other Treefolk creatures you control get +1/+1.\nOther Treefolk and Forests you control have indestructible.";
const JANDOR: &str = "Each Beast, Camel, Horse, Elephant, and Wolf creature you control is a Mount in addition to its other types and has saddle 2.";
const TYVAR_KELL: &str = "Elves you control have \"{T}: Add {B}.\"";

const REGAL_CARACAL: &str = "Other Cats you control get +1/+1 and have lifelink. (Damage dealt by those creatures also causes you to gain that much life.)\nWhen this creature enters, create two 1/1 white Cat creature tokens with lifelink.";

struct Board {
    runner: GameRunner,
    creature: ObjectId,
    kindred: ObjectId,
    other: ObjectId,
}

/// The card beside a creature and a kindred enchantment of the type, and an enchantment without it.
fn board(name: &str, text: &str, subtype: &str) -> Board {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario
        .add_creature_from_oracle(P0, name, 1, 1, text)
        .with_subtypes(vec![subtype]);
    let creature = scenario
        .add_creature(P0, "Creature of the type", 1, 1)
        .with_subtypes(vec![subtype])
        .id();
    let kindred = scenario
        .add_enchantment_from_oracle(P0, "Kindred of the type", "")
        .with_subtypes(vec![subtype])
        .id();
    let other = scenario
        .add_enchantment_from_oracle(P0, "Glorious Anthem", "")
        .id();
    let mut runner = scenario.build();
    flush_layers(runner.state_mut());
    Board {
        runner,
        creature,
        kindred,
        other,
    }
}

impl Board {
    fn has(&self, keyword: &Keyword) -> [bool; 3] {
        [self.creature, self.kindred, self.other]
            .map(|id| has_keyword(&self.runner.state().objects[&id], keyword))
    }
}

#[test]
fn scion_of_oona_gives_shroud_to_a_kindred_enchantment() {
    let board = board("Scion of Oona", SCION_OF_OONA, "Faerie");
    assert_eq!(board.has(&Keyword::Shroud), [true, true, false]);
    assert_eq!(power_toughness(&board.runner, board.creature), (2, 2));
}

#[test]
fn timber_protector_names_a_creature_type_and_a_land_type() {
    let board = board("Timber Protector", TIMBER_PROTECTOR, "Treefolk");
    assert_eq!(board.has(&Keyword::Indestructible), [true, true, false]);
}

#[test]
fn tyvar_kell_gives_the_ability_to_a_kindred_enchantment() {
    let board = board("Tyvar Kell", TYVAR_KELL, "Elf");
    let abilities = [board.creature, board.kindred, board.other]
        .map(|id| board.runner.state().objects[&id].abilities.len());
    assert_eq!(abilities, [1, 1, 0]);
}

/// One "creature" at the end of the list belongs to every type in it.
#[test]
fn jandors_list_of_types_is_about_creatures() {
    for subtype in ["Beast", "Wolf"] {
        let board = board("Jandor, Fortuned Traveler", JANDOR, subtype);
        let mounts = [board.creature, board.kindred, board.other].map(|id| {
            let object = &board.runner.state().objects[&id];
            object.card_types.subtypes.iter().any(|it| it == "Mount")
        });
        assert_eq!(mounts, [true, false, false], "{subtype}");
    }
}

/// Printed cards, in a game that knows the list of creature types: a permanent that is no creature
/// has one of them only when it is kindred.
#[test]
fn an_attached_lion_sash_is_no_cat() {
    let mut table = Table::new(2);
    let bitterblossom = table.battlefield(P0, "Bitterblossom");
    let sash = table.battlefield(P0, "Lion Sash");
    table.mana(P0, &[(ManaType::Colorless, 2)]);
    let scenario = &mut table.scenario;
    let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    scenario
        .add_creature_from_oracle(P0, "Scion of Oona", 1, 1, SCION_OF_OONA)
        .with_subtypes(vec!["Faerie", "Soldier"]);
    scenario
        .add_creature_from_oracle(P0, "Regal Caracal", 3, 3, REGAL_CARACAL)
        .with_subtypes(vec!["Cat"]);
    let mut runner = table.start();
    let has =
        |runner: &GameRunner, id, keyword| has_keyword(&runner.state().objects[&id], &keyword);
    assert!(has(&runner, bitterblossom, Keyword::Shroud));
    assert!(has(&runner, sash, Keyword::Lifelink));
    activate(&mut runner, sash, 1, &mut Answers::targeting(&[bear]));
    assert!(has(&runner, bitterblossom, Keyword::Shroud));
    assert!(
        !has(&runner, sash, Keyword::Lifelink),
        "no creature, no Cat"
    );
}
