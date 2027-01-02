//! CR 602.2b + CR 702.122a: crew, saddle and station are activated abilities, so "whenever a
//! player activates an ability" sees them (Avalanche of Sector 7, Harsh Mentor, Elrond), and
//! Rings of Brighthearth copies them. Equip is seen once, as before.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaType, ManaUnit};
use engine::types::phase::Phase;

const AVALANCHE: &str = "Menace\nAvalanche of Sector 7's power is equal to the number of artifacts your opponents control.\nWhenever an opponent activates an ability of an artifact they control, Avalanche of Sector 7 deals 1 damage to that player.";
const HARSH_MENTOR: &str = "Whenever an opponent activates an ability of an artifact, creature, or land on the battlefield, if it isn't a mana ability, this creature deals 2 damage to that player.";
const RINGS: &str = "Whenever you activate an ability, if it isn't a mana ability, you may pay {2}. If you do, copy that ability. You may choose new targets for the copy.";
const COPTER: &str = "Flying\nWhenever this Vehicle attacks or blocks, you may draw a card. If you do, discard a card.\nCrew 1 (Tap any number of creatures you control with total power 1 or more: This Vehicle becomes an artifact creature until end of turn.)";
const OX: &str = "Whenever this creature attacks while saddled, put a +1/+1 counter on target creature.\nSacrifice this creature: Creatures you control with counters on them gain hexproof and indestructible until end of turn.\nSaddle 1 (Tap any number of other creatures you control with total power 1 or more: This Mount becomes saddled until end of turn. Saddle only as a sorcery.)";
const DAWNSIRE: &str = "Station (Tap another creature you control: Put charge counters equal to its power on this Spacecraft. Station only as a sorcery. It's an artifact creature at 20+.)\n10+ | Whenever you attack, Dawnsire deals 100 damage to up to one target creature or planeswalker.\n20+ | Flying";
const BONESPLITTER: &str = "Equipped creature gets +2/+0.\nEquip {1}";

#[derive(Clone, Copy, Debug)]
enum Activation {
    Crew,
    Saddle,
    Station,
    Equip,
}

/// P0's Vehicle, Mount, Spacecraft or Equipment beside a 3/3.
fn add_source(scenario: &mut GameScenario, activation: Activation) -> ObjectId {
    match activation {
        Activation::Crew => {
            let mut copter = scenario.add_artifact_from_oracle(P0, "Smuggler's Copter", "");
            copter
                .with_subtypes(vec!["Vehicle"])
                .from_oracle_text_with_keywords(&["Flying", "Crew"], COPTER);
            copter.id()
        }
        Activation::Saddle => {
            let mut ox = scenario.add_creature(P0, "Bulwark Ox", 2, 2);
            ox.with_subtypes(vec!["Ox", "Mount"])
                .from_oracle_text_with_keywords(&["Saddle"], OX);
            ox.id()
        }
        Activation::Station => {
            let mut craft =
                scenario.add_artifact_from_oracle(P0, "Dawnsire, Sunstar Dreadnought", "");
            craft
                .with_subtypes(vec!["Spacecraft"])
                .from_oracle_text_with_keywords(&["Station"], DAWNSIRE);
            craft.id()
        }
        Activation::Equip => scenario
            .add_artifact_from_oracle(P0, "Bonesplitter", BONESPLITTER)
            .with_subtypes(vec!["Equipment"])
            .id(),
    }
}

/// P0 activates it with the 3/3.
fn activate(runner: &mut GameRunner, activation: Activation, source: ObjectId, giant: ObjectId) {
    let steps = match activation {
        Activation::Crew => [vec![], vec![giant]].map(|creature_ids| GameAction::CrewVehicle {
            vehicle_id: source,
            creature_ids,
        }),
        Activation::Saddle => [vec![], vec![giant]].map(|creature_ids| GameAction::SaddleMount {
            mount_id: source,
            creature_ids,
        }),
        Activation::Station => [None, Some(giant)].map(|creature_id| GameAction::ActivateStation {
            spacecraft_id: source,
            creature_id,
        }),
        Activation::Equip => {
            runner
                .act(GameAction::ActivateAbility {
                    source_id: source,
                    ability_index: 0,
                    payment_mode: CastPaymentMode::Auto,
                })
                .expect("P0 equips");
            // The one creature may be chosen already.
            if let WaitingFor::TargetSelection { .. } = runner.state().waiting_for {
                runner
                    .act(GameAction::ChooseTarget {
                        target: Some(TargetRef::Object(giant)),
                    })
                    .expect("the creature");
            }
            return;
        }
    };
    for step in steps {
        runner.act(step).expect("P0 activates the ability");
    }
}

fn board(activation: Activation) -> (GameScenario, ObjectId, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let source = add_source(&mut scenario, activation);
    let giant = scenario.add_creature(P0, "Hill Giant", 3, 3).id();
    let mana = (0..3)
        .map(|_| ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]))
        .collect();
    scenario.with_mana_pool(P0, mana);
    (scenario, source, giant)
}

/// The life P0 loses to `watcher` for one activation.
fn life_lost(watcher: (&str, &str), activation: Activation) -> i32 {
    let (mut scenario, source, giant) = board(activation);
    scenario.add_creature_from_oracle(P1, watcher.0, 2, 3, watcher.1);
    let mut runner = scenario.build();
    activate(&mut runner, activation, source, giant);
    runner.advance_until_stack_empty();
    20 - runner.life(P0)
}

#[test]
fn harsh_mentor_sees_every_activation_once() {
    for activation in [
        Activation::Crew,
        Activation::Saddle,
        Activation::Station,
        Activation::Equip,
    ] {
        let lost = life_lost(("Harsh Mentor", HARSH_MENTOR), activation);
        assert_eq!(lost, 2, "{activation:?}");
    }
}

/// "An ability of an artifact": a Mount is a creature.
#[test]
fn avalanche_of_sector_7_sees_the_abilities_of_artifacts() {
    for (activation, expected) in [
        (Activation::Crew, 1),
        (Activation::Saddle, 0),
        (Activation::Station, 1),
        (Activation::Equip, 1),
    ] {
        let lost = life_lost(("Avalanche of Sector 7", AVALANCHE), activation);
        assert_eq!(lost, expected, "{activation:?}");
    }
}

/// The copy of a station ability puts the same counters on the Spacecraft again.
#[test]
fn rings_of_brighthearth_copies_a_station_ability() {
    for (pays, counters) in [(true, 6), (false, 3)] {
        let (mut scenario, craft, giant) = board(Activation::Station);
        scenario.add_artifact_from_oracle(P0, "Rings of Brighthearth", RINGS);
        let mut runner = scenario.build();
        activate(&mut runner, Activation::Station, craft, giant);
        for _ in 0..20 {
            let action = match &runner.state().waiting_for {
                WaitingFor::Priority { .. } if runner.state().stack.is_empty() => break,
                WaitingFor::Priority { .. } => GameAction::PassPriority,
                WaitingFor::OptionalEffectChoice { .. } => {
                    GameAction::DecideOptionalEffect { accept: pays }
                }
                other => panic!("unexpected question: {other:?}"),
            };
            runner.act(action).expect("the stack resolves");
        }
        let charge = CounterType::Generic("charge".to_string());
        let found = runner.state().objects[&craft].counters(Reader::Outside);
        assert_eq!(found.get(&charge).copied().unwrap_or(0), counters);
    }
}
