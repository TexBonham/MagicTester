//! "... is a Vehicle artifact with crew 5 and it loses all other card types": the crew ability
//! comes with the types, on an enchanted creature (Swift Reconfiguration) and on a copy
//! (Imposter Mech).

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::card_type::CoreType;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;

use crate::support::deck_play::{cast, power_toughness, Answers};

const SWIFT_RECONFIGURATION: &str = "Flash\nEnchant creature or Vehicle\nEnchanted permanent is a Vehicle artifact with crew 5 and it loses all other card types. (It's not a creature unless it's crewed.)";
const IMPOSTER_MECH: &str = "You may have this Vehicle enter as a copy of a creature an opponent controls, except it's a Vehicle artifact with crew 3 and it loses all other card types.\nCrew 3";

fn core_types(runner: &GameRunner, id: ObjectId) -> &[CoreType] {
    &runner.state().objects[&id].card_types.core_types
}

/// CR 702.122a: tap `crewer` to crew `vehicle`. The game refuses a crewer that is too weak.
fn crew(runner: &mut GameRunner, vehicle: ObjectId, crewer: ObjectId) -> bool {
    runner
        .act(GameAction::CrewVehicle {
            vehicle_id: vehicle,
            creature_ids: vec![],
        })
        .and_then(|_| {
            runner.act(GameAction::CrewVehicle {
                vehicle_id: vehicle,
                creature_ids: vec![crewer],
            })
        })
        .map(|_| runner.advance_until_stack_empty())
        .is_ok()
}

#[test]
fn a_creature_under_swift_reconfiguration_can_be_crewed() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let courser = scenario
        .add_creature(P0, "Centaur Courser", 3, 3)
        .with_subtypes(vec!["Centaur", "Warrior"])
        .id();
    let wurm = scenario.add_creature(P0, "Craw Wurm", 6, 4).id();
    let aura = scenario
        .add_enchantment_to_hand_from_oracle(P0, "Swift Reconfiguration", SWIFT_RECONFIGURATION)
        .with_subtypes(vec!["Aura"])
        .with_mana_cost(ManaCost::zero())
        .from_oracle_text_with_keywords(&["flash", "enchant"], SWIFT_RECONFIGURATION)
        .id();
    let mut runner = scenario.build();

    cast(&mut runner, aura, &mut Answers::targeting(&[courser]));
    assert_eq!(core_types(&runner, courser), [CoreType::Artifact]);
    assert_eq!(
        runner.state().objects[&courser].card_types.subtypes,
        ["Vehicle"]
    );

    assert!(crew(&mut runner, courser, wurm));
    assert!(runner.state().objects[&wurm].tapped);
    assert!(core_types(&runner, courser).contains(&CoreType::Artifact));
    assert!(core_types(&runner, courser).contains(&CoreType::Creature));
    assert_eq!(power_toughness(&runner, courser), (3, 3));
}

/// The copy has crew 3: three power crews it, two don't.
#[test]
fn imposter_mech_as_a_copy_can_be_crewed() {
    for (power, crewed) in [(2, false), (3, true)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let crewer = scenario.add_creature(P0, "Hill Giant", power, 3).id();
        let elemental = scenario
            .add_creature_from_oracle(P1, "Air Elemental", 4, 4, "Flying")
            .with_subtypes(vec!["Elemental"])
            .id();
        let mech = scenario
            .add_artifact_to_hand_from_oracle(P0, "Imposter Mech", IMPOSTER_MECH)
            .with_subtypes(vec!["Vehicle"])
            .with_mana_cost(ManaCost::zero())
            .id();
        let mut runner = scenario.build();

        let mut answers = Answers {
            accept: true,
            ..Answers::picking(&[elemental])
        };
        cast(&mut runner, mech, &mut answers);
        let copy = &runner.state().objects[&mech];
        assert_eq!(copy.name, "Air Elemental");
        assert_eq!(copy.card_types.core_types, [CoreType::Artifact]);
        assert_eq!(copy.card_types.subtypes, ["Vehicle"]);
        assert!(copy.has_keyword(&Keyword::Flying));

        assert_eq!(crew(&mut runner, mech, crewer), crewed, "power {power}");
        if crewed {
            assert!(core_types(&runner, mech).contains(&CoreType::Creature));
            assert_eq!(power_toughness(&runner, mech), (4, 4));
        }
    }
}
