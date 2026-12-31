//! "Enchant red or green creature", "Enchant nonland permanent", "Enchant creature with mana value
//! 2 or less": the Aura can be cast at such a permanent and at no other, and stays only on such a
//! permanent.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const DETENTION_VORTEX: &str = "Enchant nonland permanent\nEnchanted permanent can't attack or block, and its activated abilities can't be activated.\n{3}: Destroy this Aura. Only your opponents may activate this ability and only as a sorcery.";
const ENCASE_IN_ICE: &str = "Enchant red or green creature\nWhen this Aura enters, tap enchanted creature.\nEnchanted creature doesn't untap during its controller's untap step.";
const THREADS_OF_DISLOYALTY: &str =
    "Enchant creature with mana value 2 or less\nYou control enchanted creature.";
const RUNNERS_BANE: &str = "Enchant creature with power 3 or less\nWhen this Aura enters, tap enchanted creature.\nEnchanted creature doesn't untap during its controller's untap step.";
const GIANTS_GRASP: &str = "Enchant Giant you control\nWhen this Aura enters, gain control of target nonland permanent for as long as this Aura remains on the battlefield.";

struct Table {
    runner: GameRunner,
    aura: ObjectId,
    /// Two Giants of mine, then player 1's Hill Giant, Bears, Cadet and Air Elemental.
    creatures: [ObjectId; 6],
    rod: ObjectId,
    land: ObjectId,
}

/// Player 0 has the Aura in hand; player 1's creatures are red, green, white and blue.
fn table(name: &str, text: &str) -> Table {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let creatures = [
        (P0, "Hill Giant", 3, 3, ManaColor::Red, 4),
        (P0, "Hill Giant", 3, 3, ManaColor::Red, 4),
        (P1, "Hill Giant", 3, 3, ManaColor::Red, 4),
        (P1, "Grizzly Bears", 2, 2, ManaColor::Green, 2),
        (P1, "Eager Cadet", 1, 1, ManaColor::White, 1),
        (P1, "Air Elemental", 4, 4, ManaColor::Blue, 5),
    ]
    .map(|(player, name, power, toughness, color, mana_value)| {
        let kind = if name == "Hill Giant" {
            "Giant"
        } else {
            "Human"
        };
        scenario
            .add_creature(player, name, power, toughness)
            .with_subtypes(vec![kind])
            // The cost sets the color, so the color comes last.
            .with_mana_cost(ManaCost::generic(mana_value))
            .with_color(vec![color])
            .id()
    });
    let rod = scenario
        .add_artifact_from_oracle(P1, "Rod of Ruin", "")
        .id();
    let land = scenario.add_basic_land(P1, ManaColor::White);
    let aura = scenario
        .add_spell_to_hand(P0, name, false)
        .as_enchantment()
        .with_subtypes(vec!["Aura"])
        .from_oracle_text_with_keywords(&["enchant"], text)
        .id();
    Table {
        runner: scenario.build(),
        aura,
        creatures,
        rod,
        land,
    }
}

fn cast(table: &mut Table) {
    let aura = &table.runner.state().objects[&table.aura];
    let (card_id, keywords) = (aura.card_id, aura.keywords.clone());
    table
        .runner
        .act(GameAction::CastSpell {
            object_id: table.aura,
            card_id,
            targets: vec![],
            payment_mode: CastPaymentMode::Auto,
        })
        .unwrap_or_else(|error| panic!("{error:?} with {keywords:?}"));
}

/// What the Aura can be cast at, in the order of the ids.
fn offered(name: &str, text: &str) -> (Vec<ObjectId>, Table) {
    let mut table = table(name, text);
    cast(&mut table);
    let WaitingFor::TargetSelection { target_slots, .. } = &table.runner.state().waiting_for else {
        panic!("{name}: {:?}", table.runner.state().waiting_for);
    };
    let mut offered: Vec<ObjectId> = target_slots[0]
        .legal_targets
        .iter()
        .map(|target| match target {
            TargetRef::Object(id) => *id,
            TargetRef::Player(player) => panic!("{name} at {player:?}"),
        })
        .collect();
    offered.sort_unstable();
    (offered, table)
}

#[test]
fn an_aura_is_cast_at_what_its_line_describes() {
    let (ids, table) = offered("Detention Vortex", DETENTION_VORTEX);
    let mut nonland = table.creatures.to_vec();
    nonland.push(table.rod);
    assert_eq!(ids, nonland);
    assert!(!ids.contains(&table.land));

    let (ids, table) = offered("Encase in Ice", ENCASE_IN_ICE);
    assert_eq!(ids, table.creatures[..4]);

    let (ids, table) = offered("Threads of Disloyalty", THREADS_OF_DISLOYALTY);
    assert_eq!(ids, table.creatures[3..5]);

    let (ids, table) = offered("Runner's Bane", RUNNERS_BANE);
    assert_eq!(ids, table.creatures[..5]);

    let (ids, table) = offered("Giant's Grasp", GIANTS_GRASP);
    assert_eq!(ids, table.creatures[..2]);
}

#[test]
fn the_aura_falls_off_when_the_creature_changes_its_color() {
    let mut table = table("Encase in Ice", ENCASE_IN_ICE);
    cast(&mut table);
    let bears = table.creatures[3];
    table
        .runner
        .act(GameAction::ChooseTarget {
            target: Some(TargetRef::Object(bears)),
        })
        .unwrap();
    table.runner.advance_until_stack_empty();
    let state = table.runner.state_mut();
    assert_eq!(state.objects[&table.aura].zone, Zone::Battlefield);
    assert!(state.objects[&bears].tapped);
    let creature = state.objects.get_mut(&bears).unwrap();
    creature.color = vec![ManaColor::White];
    creature.base_color = vec![ManaColor::White];
    table.runner.act(GameAction::PassPriority).unwrap();
    assert_eq!(
        table.runner.state().objects[&table.aura].zone,
        Zone::Graveyard
    );
}
