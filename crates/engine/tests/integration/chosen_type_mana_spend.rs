//! Mana "of the chosen type" that also pays for abilities: Secluded Courtyard ("a creature spell
//! of the chosen type or ... an ability of a creature source of the chosen type"), Eclipsed Realms
//! (the same without "creature") and The Ringhart Crest ("... or a legendary creature spell").

use engine::game::scenario::{CardBuilder, GameRunner, GameScenario, P0, P1};
use engine::types::ability::ChosenAttribute;
use engine::types::actions::GameAction;
use engine::types::card_type::CoreType;
use engine::types::game_state::CastPaymentMode;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCostShard::{self, Green, Red, White};
use engine::types::mana::{ManaColor, ManaCost};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const SECLUDED_COURTYARD: &str = "As this land enters, choose a creature type.\n{T}: Add {C}.\n{T}: Add one mana of any color. Spend this mana only to cast a creature spell of the chosen type or activate an ability of a creature source of the chosen type.";
const ECLIPSED_REALMS: &str = "As this land enters, choose Elemental, Elf, Faerie, Giant, Goblin, Kithkin, Merfolk, or Treefolk.\n{T}: Add {C}.\n{T}: Add one mana of any color. Spend this mana only to cast a spell of the chosen type or activate an ability of a source of the chosen type.";
const UNCLAIMED_TERRITORY: &str = "As this land enters, choose a creature type.\n{T}: Add {C}.\n{T}: Add one mana of any color. Spend this mana only to cast a creature spell of the chosen type.";
const RINGHART_CREST: &str = "As The Ringhart Crest enters, choose a creature type.\n{T}: Add {G}. Spend this mana only to cast a creature spell of the chosen type or a legendary creature spell.";
const IMPERIOUS_PERFECT: &str =
    "Other Elves you control get +1/+1.\n{G}, {T}: Create a 1/1 green Elf Warrior creature token.";
const GOBLIN_BALLOON_BRIGADE: &str = "{R}: This creature gains flying until end of turn.";
const TARFIRE: &str = "Tarfire deals 2 damage to any target.";
const ROMANA: &str = "Vigilance\n{1}, {T}: Create a tapped token that's a copy of target token that entered this turn.";

fn cost(shards: &[ManaCostShard], generic: u32) -> ManaCost {
    ManaCost::Cost {
        shards: shards.to_vec(),
        generic,
    }
}

struct Board {
    runner: GameRunner,
    source: ObjectId,
    perfect: ObjectId,
    brigade: ObjectId,
    elf_spell: ObjectId,
    goblin_spell: ObjectId,
    tarfire: ObjectId,
}

/// One permanent that makes this mana, two creatures with an ability for one colored mana, two
/// creature spells and a Goblin instant for one colored mana.
fn board(name: &str, text: &str, chosen: Option<&str>) -> Board {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let source = scenario.add_land_from_oracle(P0, name, text).id();
    let perfect = scenario
        .add_creature_from_oracle(P0, "Imperious Perfect", 2, 2, IMPERIOUS_PERFECT)
        .with_subtypes(vec!["Elf", "Warrior"])
        .id();
    let brigade = scenario
        .add_creature_from_oracle(P0, "Goblin Balloon Brigade", 1, 1, GOBLIN_BALLOON_BRIGADE)
        .with_subtypes(vec!["Goblin", "Warrior"])
        .id();
    let elf_spell = scenario
        .add_creature_to_hand(P0, "Norwood Ranger", 1, 2)
        .with_subtypes(vec!["Elf", "Scout", "Ranger"])
        .with_mana_cost(cost(&[Green], 0))
        .id();
    let goblin_spell = scenario
        .add_creature_to_hand(P0, "Mons's Goblin Raiders", 1, 1)
        .with_subtypes(vec!["Goblin"])
        .with_mana_cost(cost(&[Red], 0))
        .id();
    let tarfire =
        kindred_goblin(&mut scenario.add_spell_to_hand_from_oracle(P0, "Tarfire", true, TARFIRE));
    let mut runner = scenario.build();
    if let Some(chosen) = chosen {
        choose(&mut runner, source, chosen);
    }
    Board {
        runner,
        source,
        perfect,
        brigade,
        elf_spell,
        goblin_spell,
        tarfire,
    }
}

fn kindred_goblin(card: &mut CardBuilder) -> ObjectId {
    card.with_mana_cost(cost(&[Red], 0))
        .with_subtypes(vec!["Goblin"])
        .id()
}

fn choose(runner: &mut GameRunner, source: ObjectId, creature_type: &str) {
    runner
        .state_mut()
        .objects
        .get_mut(&source)
        .unwrap()
        .chosen_attributes
        .push(ChosenAttribute::CreatureType(creature_type.to_string()));
}

/// Whether the game lets the player do this and the source pays for it.
fn pays_for(runner: &GameRunner, source: ObjectId, action: GameAction) -> bool {
    let mut trial = GameRunner::from_state(runner.state().clone());
    trial.act(action).is_ok() && trial.state().objects[&source].tapped
}

fn pays_for_spell(runner: &GameRunner, source: ObjectId, spell: ObjectId) -> bool {
    let action = GameAction::CastSpell {
        object_id: spell,
        card_id: runner.state().objects[&spell].card_id,
        targets: vec![],
        payment_mode: CastPaymentMode::Auto,
    };
    pays_for(runner, source, action)
}

fn pays_for_ability(runner: &GameRunner, source: ObjectId, creature: ObjectId) -> bool {
    let action = GameAction::ActivateAbility {
        source_id: creature,
        ability_index: 0,
        payment_mode: CastPaymentMode::Auto,
    };
    pays_for(runner, source, action)
}

/// CR 106.6: what the mana may be spent on, card by card.
#[test]
fn mana_of_the_chosen_type_pays_for_what_the_land_says() {
    // Land, chosen type, then: the Elf's ability, the Goblin's ability, an Elf creature spell, a
    // Goblin creature spell.
    for (name, text, chosen, expected) in [
        (
            "Secluded Courtyard",
            SECLUDED_COURTYARD,
            Some("Elf"),
            [true, false, true, false],
        ),
        (
            "Secluded Courtyard",
            SECLUDED_COURTYARD,
            Some("Goblin"),
            [false, true, false, true],
        ),
        (
            "Eclipsed Realms",
            ECLIPSED_REALMS,
            Some("Elf"),
            [true, false, true, false],
        ),
        (
            "Unclaimed Territory",
            UNCLAIMED_TERRITORY,
            Some("Elf"),
            [false, false, true, false],
        ),
        // Without a chosen type the mana can't be spent on anything (ruling).
        (
            "Secluded Courtyard",
            SECLUDED_COURTYARD,
            None,
            [false, false, false, false],
        ),
    ] {
        let board = board(name, text, chosen);
        let Board { runner, source, .. } = &board;
        assert_eq!(
            [
                pays_for_ability(runner, *source, board.perfect),
                pays_for_ability(runner, *source, board.brigade),
                pays_for_spell(runner, *source, board.elf_spell),
                pays_for_spell(runner, *source, board.goblin_spell),
            ],
            expected,
            "{name}, {chosen:?} chosen"
        );
    }
}

#[test]
fn the_token_of_an_elf_is_paid_by_the_courtyard() {
    let Board {
        mut runner,
        source,
        perfect,
        ..
    } = board("Secluded Courtyard", SECLUDED_COURTYARD, Some("Elf"));
    let before = runner.battlefield_count(P0);
    runner.activate(perfect, 0).resolve();
    assert_eq!(runner.battlefield_count(P0), before + 1);
    assert!(runner.state().objects[&source].tapped);
}

/// "A spell of the chosen type" need not be a creature spell; "a creature spell" must be one.
#[test]
fn a_kindred_spell_is_paid_by_realms_and_not_by_the_courtyard() {
    for (name, text, paid) in [
        ("Eclipsed Realms", ECLIPSED_REALMS, true),
        ("Secluded Courtyard", SECLUDED_COURTYARD, false),
    ] {
        let mut board = board(name, text, Some("Goblin"));
        let tarfire = board
            .runner
            .state_mut()
            .objects
            .get_mut(&board.tarfire)
            .unwrap();
        tarfire.card_types.core_types.push(CoreType::Kindred);
        tarfire.base_card_types = tarfire.card_types.clone();
        assert!(
            pays_for_spell(&board.runner, board.source, board.goblin_spell),
            "{name}"
        );
        // The spell asks for its target first, and the payment follows.
        let mut runner = board.runner;
        let life = runner.life(P1);
        let cast = runner.cast(board.tarfire).target_player(P1).try_resolve();
        assert_eq!(cast.is_ok(), paid, "{name}");
        let lost = if paid { 2 } else { 0 };
        assert_eq!(runner.life(P1), life - lost, "{name}");
    }
}

/// A creature type of two words ("Time Lord") beside the word "creature".
#[test]
fn the_chosen_type_may_have_two_words() {
    for (chosen, paid) in [("Time Lord", true), ("Doctor", false)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let source = scenario
            .add_land_from_oracle(P0, "Secluded Courtyard", SECLUDED_COURTYARD)
            .id();
        scenario.add_basic_land(P0, ManaColor::Green);
        scenario.add_basic_land(P0, ManaColor::Green);
        scenario.add_basic_land(P0, ManaColor::Green);
        let romana = scenario
            .add_creature_to_hand_from_oracle(P0, "Romana II", 2, 4, ROMANA)
            .with_subtypes(vec!["Time Lord", "Scientist"])
            .with_mana_cost(cost(&[White], 3))
            .id();
        let mut runner = scenario.build();
        choose(&mut runner, source, chosen);
        assert_eq!(pays_for_spell(&runner, source, romana), paid, "{chosen}");
    }
}

/// The Ringhart Crest and a Forest pay for an Elf and for a legend, not for a Bear.
#[test]
fn the_crest_also_pays_for_legendary_creatures() {
    for (name, subtype, legendary, paid) in [
        ("Elvish Warrior", "Elf", false, true),
        ("Yisan, the Wanderer Bard", "Bard", true, true),
        ("Grizzly Bears", "Bear", false, false),
    ] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let crest = scenario
            .add_artifact_from_oracle(P0, "The Ringhart Crest", RINGHART_CREST)
            .id();
        scenario.add_basic_land(P0, ManaColor::Green);
        let mut spell = scenario.add_creature_to_hand(P0, name, 2, 2);
        spell
            .with_subtypes(vec![subtype])
            .with_mana_cost(cost(&[Green], 1));
        if legendary {
            spell.as_legendary();
        }
        let spell = spell.id();
        let mut runner = scenario.build();
        choose(&mut runner, crest, "Elf");
        assert_eq!(pays_for_spell(&runner, crest, spell), paid, "{name}");
        if paid {
            runner.cast(spell).resolve();
            assert_eq!(
                runner.state().objects[&spell].zone,
                Zone::Battlefield,
                "{name}"
            );
        }
    }
}
