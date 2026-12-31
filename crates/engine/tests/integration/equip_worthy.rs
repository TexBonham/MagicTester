//! "Equip worthy {1}" (Mjölnir, Hammer of Thor): a creature is worthy if it's a legendary
//! non-Villain that's red and/or white.

use engine::game::scenario::{GameScenario, P0, P1};
use engine::types::ability::{AbilityTag, TargetRef};
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaColor::{self, Green, Red, White};
use engine::types::mana::{ManaType, ManaUnit};
use engine::types::phase::Phase;

use crate::support::deck_play::{activate_until, settle, Answers};

const MJOLNIR: &str = "When Mjölnir enters, it deals 4 damage to up to one target creature.\nDouble all damage equipped creature would deal.\nEquip worthy {1} (A creature is worthy if it's a legendary non-Villain that's red and/or white.)\n{2}{R}, Discard this card: It deals 2 damage to each creature.";

#[test]
fn only_a_worthy_creature_can_carry_mjolnir() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let mjolnir = scenario
        .add_artifact_from_oracle(P0, "Mjölnir, Hammer of Thor", MJOLNIR)
        .with_subtypes(vec!["Equipment"])
        .id();
    let mut names = 0;
    let mut creature = |player, legendary: bool, subtype: &str, colors: &[ManaColor]| {
        names += 1;
        let mut card = scenario.add_creature(player, &format!("{subtype} {names}"), 2, 2);
        card.with_subtypes(vec![subtype])
            .with_color(colors.to_vec());
        if legendary {
            card.as_legendary();
        }
        card.id()
    };
    let white = creature(P0, true, "Dog", &[White]);
    let both = creature(P0, true, "Human", &[Red, White]);
    let red_and_green = creature(P0, true, "Elf", &[Red, Green]);
    creature(P0, true, "Elf", &[Green]);
    creature(P0, true, "Villain", &[Red]);
    creature(P0, false, "Dog", &[White]);
    creature(P1, true, "Dog", &[White]);
    scenario.with_mana_pool(
        P0,
        vec![ManaUnit::new(
            ManaType::Colorless,
            ObjectId(0),
            false,
            vec![],
        )],
    );
    let mut runner = scenario.build();

    let equip = runner.state().objects[&mjolnir]
        .abilities
        .iter()
        .position(|ability| ability.ability_tag == Some(AbilityTag::Equip))
        .expect("it can be equipped");
    let mut answers = Answers::targeting(&[white]);
    activate_until(&mut runner, mjolnir, equip, "TargetSelection", &mut answers);
    match &runner.state().waiting_for {
        WaitingFor::TargetSelection { target_slots, .. } => assert_eq!(
            target_slots[0].legal_targets,
            [white, both, red_and_green].map(TargetRef::Object)
        ),
        other => panic!("no target is asked for: {other:?}"),
    }
    settle(&mut runner, &mut answers);
    assert!(runner.state().objects[&white]
        .attachments
        .contains(&mjolnir));
}
