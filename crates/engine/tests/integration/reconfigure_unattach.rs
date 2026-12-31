//! The second ability of reconfigure, "[cost]: unattach this permanent": the Equipment comes off
//! and is a creature again (rulings on Lizard Blades).

use engine::ai_support::legal_actions;
use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::actions::GameAction;
use engine::types::card_type::CoreType;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::{ManaType, ManaUnit};
use engine::types::phase::Phase;

use crate::support::deck_play::{activate, power_toughness, Answers};

const LIZARD_BLADES: &str = "Double strike\nEquipped creature has double strike.\nReconfigure {2} ({2}: Attach to target creature you control; or unattach from a creature. Reconfigure only as a sorcery. While attached, this isn't a creature.)";
const LION_SASH: &str = "{W}: Exile target card from a graveyard. If it was a permanent card, put a +1/+1 counter on this permanent.\nEquipped creature gets +1/+1 for each +1/+1 counter on this Equipment.\nReconfigure {2} ({2}: Attach to target creature you control; or unattach from a creature. Reconfigure only as a sorcery. While attached, this isn't a creature.)";

/// The indices of the abilities that attach and unattach it, if they can be used now.
fn offered(runner: &GameRunner, equipment: ObjectId) -> Vec<usize> {
    legal_actions(runner.state())
        .iter()
        .filter_map(|action| match action {
            GameAction::ActivateAbility {
                source_id,
                ability_index,
                ..
            } if *source_id == equipment => Some(*ability_index),
            _ => None,
        })
        .collect()
}

fn is_creature(runner: &GameRunner, id: ObjectId) -> bool {
    runner.state().objects[&id]
        .card_types
        .core_types
        .contains(&CoreType::Creature)
}

/// The Equipment and a creature, both of player 0, with mana for both uses.
fn table(name: &str, text: &str, abilities_before: usize) -> (GameRunner, ObjectId, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let mut card = scenario.add_creature(P0, name, 1, 1);
    let equipment = card
        .as_artifact_creature()
        .with_subtypes(vec!["Equipment", "Lizard"])
        .from_oracle_text_with_keywords(&["Reconfigure"], text)
        .id();
    let cadet = scenario.add_creature(P0, "Eager Cadet", 1, 1).id();
    scenario.with_mana_pool(
        P0,
        vec![ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]); 4],
    );
    let mut runner = scenario.build();
    assert_eq!(offered(&runner, equipment), [abilities_before]);
    activate(
        &mut runner,
        equipment,
        abilities_before,
        &mut Answers::targeting(&[cadet]),
    );
    (runner, equipment, cadet)
}

#[test]
fn lizard_blades_come_off_and_are_a_creature_again() {
    let (mut runner, blades, cadet) = table("Lizard Blades", LIZARD_BLADES, 0);
    let has_double_strike =
        |runner: &GameRunner, id| runner.state().objects[&id].has_keyword(&Keyword::DoubleStrike);
    assert!(has_double_strike(&runner, cadet));
    assert!(!is_creature(&runner, blades));
    assert!(offered(&runner, blades).contains(&1));

    activate(&mut runner, blades, 1, &mut Answers::default());
    assert_eq!(runner.state().objects[&blades].attached_to, None);
    assert!(runner.state().objects[&cadet].attachments.is_empty());
    assert!(!has_double_strike(&runner, cadet));
    assert!(is_creature(&runner, blades));
    assert_eq!(power_toughness(&runner, blades), (1, 1));
    assert!(has_double_strike(&runner, blades));
}

#[test]
fn lion_sash_can_be_unattached_only_in_the_own_main_phase() {
    let (mut runner, sash, cadet) = table("Lion Sash", LION_SASH, 1);
    assert!(!is_creature(&runner, sash));
    runner.advance_to_phase(Phase::End);
    assert!(offered(&runner, sash).is_empty(), "only as a sorcery");
    assert_eq!(runner.state().objects[&cadet].attachments, [sash]);
}
