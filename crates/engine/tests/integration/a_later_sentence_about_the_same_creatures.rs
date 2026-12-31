//! "Creatures you control of the chosen type get +1/+1. As long as you have the city's blessing, they
//! also have vigilance": "they" are the creatures of the sentence before, and "it" on an Equipment is
//! the equipped creature.

use engine::game::effects::attach::attach_to;
use engine::game::layers::flush_layers;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::ChosenAttribute;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;

use crate::support::deck_play::power_toughness;

const RADIANT_DESTINY: &str = "Ascend (If you control ten or more permanents, you get the city's blessing for the rest of the game.)\nAs this enchantment enters, choose a creature type.\nCreatures you control of the chosen type get +1/+1. As long as you have the city's blessing, they also have vigilance.";
const TENZA: &str = "Equipped creature gets +1/+1. As long as it's legendary, it gets an additional +2/+2. As long as it's red, it has trample.\nEquip {1} ({1}: Attach to target creature you control. Equip only as a sorcery.)";

fn has(runner: &GameRunner, id: ObjectId, keyword: &Keyword) -> bool {
    runner.state().objects[&id].has_keyword(keyword)
}

#[test]
fn radiant_destiny_gives_the_chosen_type_vigilance_with_the_blessing() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let destiny = scenario
        .add_enchantment_from_oracle(P0, "Radiant Destiny", RADIANT_DESTINY)
        .id();
    let mut elf = |player, name: &str, kind: &str| {
        scenario
            .add_creature(player, name, 2, 3)
            .with_subtypes(vec![kind])
            .id()
    };
    let mine = elf(P0, "Elvish Warrior", "Elf");
    let goblin = elf(P0, "Goblin Piker", "Goblin");
    let theirs = elf(P1, "Elvish Warrior", "Elf");
    let mut runner = scenario.build();
    let state = runner.state_mut();
    state.all_creature_types = ["Elf", "Goblin"].map(String::from).to_vec();
    state
        .objects
        .get_mut(&destiny)
        .expect("the enchantment")
        .chosen_attributes
        .push(ChosenAttribute::CreatureType("Elf".to_string()));
    state.layers_dirty.mark_full();
    flush_layers(state);
    assert_eq!(power_toughness(&runner, mine), (3, 4));
    assert_eq!(power_toughness(&runner, goblin), (2, 3));
    assert!(!has(&runner, mine, &Keyword::Vigilance));

    let state = runner.state_mut();
    state.city_blessing.insert(P0);
    state.layers_dirty.mark_full();
    flush_layers(state);
    assert!(has(&runner, mine, &Keyword::Vigilance));
    for other in [goblin, theirs, destiny] {
        assert!(!has(&runner, other, &Keyword::Vigilance));
    }
}

#[test]
fn tenza_reads_the_equipped_creature() {
    for (legendary, color, size, trample) in [
        (false, ManaColor::Green, (3, 3), false),
        (true, ManaColor::Green, (5, 5), false),
        (false, ManaColor::Red, (3, 3), true),
    ] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let tenza = scenario
            .add_artifact_from_oracle(P0, "Tenza, Godo's Maul", TENZA)
            .with_subtypes(vec!["Equipment"])
            .as_legendary()
            .id();
        let mut creature = scenario.add_creature(P0, "Grizzly Bears", 2, 2);
        creature.with_color(vec![color]);
        if legendary {
            creature.as_legendary();
        }
        let creature = creature.id();
        let mut runner = scenario.build();
        attach_to(runner.state_mut(), tenza, creature);
        flush_layers(runner.state_mut());
        assert_eq!(power_toughness(&runner, creature), size);
        assert_eq!(has(&runner, creature, &Keyword::Trample), trample);
    }
}
