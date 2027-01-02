//! "Enchanted creature gets +2/+2 for each other enchantment": other than the Aura. "For each
//! other creature": other than the enchanted creature.

use engine::game::game_object::AttachTarget;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameScenario, P0, P1};
use engine::types::card_type::CoreType;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;

const MASK: &str = "Enchant creature\nEnchanted creature gets +2/+2 for each other enchantment on the battlefield.";
const BRAVADO: &str =
    "Enchant creature\nEnchanted creature gets +1/+1 for each other creature you control.";

/// The power of a 3/3 with the Aura, beside `enchantments` more enchantments and two other
/// creatures of mine.
fn power(name: &str, text: &str, enchantments: usize, is_enchantment: bool) -> i32 {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let courser = scenario.add_creature(P0, "Centaur Courser", 3, 3).id();
    for _ in 0..2 {
        scenario.add_creature(P0, "Grizzly Bears", 2, 2);
    }
    for player in [P0, P1].into_iter().cycle().take(enchantments) {
        scenario.add_enchantment_from_oracle(player, "Great Wall", "");
    }
    let aura: ObjectId = scenario
        .add_creature(P0, name, 0, 0)
        .as_enchantment()
        .with_subtypes(vec!["Aura"])
        .from_oracle_text_with_keywords(&["enchant"], text)
        .id();
    let mut runner = scenario.build();
    let state = runner.state_mut();
    if is_enchantment {
        let courser = state.objects.get_mut(&courser).unwrap();
        courser.card_types.core_types.push(CoreType::Enchantment);
        courser.base_card_types = courser.card_types.clone();
    }
    state.objects.get_mut(&aura).unwrap().attached_to = Some(AttachTarget::Object(courser));
    state
        .objects
        .get_mut(&courser)
        .unwrap()
        .attachments
        .push(aura);
    state.layers_dirty.mark_full();
    engine::game::layers::flush_layers(state);
    let courser = &runner.state().objects[&courser];
    assert_eq!(
        courser.power(Reader::Outside),
        courser.toughness(Reader::Outside)
    );
    courser.power(Reader::Outside).unwrap()
}

#[test]
fn ancestral_mask_does_not_count_itself() {
    assert_eq!(power("Ancestral Mask", MASK, 0, false), 3);
    assert_eq!(power("Ancestral Mask", MASK, 2, false), 7);
    assert_eq!(
        power("Ancestral Mask", MASK, 0, true),
        5,
        "the enchanted creature is an enchantment, too"
    );
}

#[test]
fn bravado_does_not_count_the_enchanted_creature() {
    assert_eq!(power("Bravado", BRAVADO, 2, false), 5);
}
