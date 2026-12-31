//! "Whenever a creature enters, destroy all other creatures that share a color with it": other
//! than the creature that entered, not other than the permanent with the ability.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const SPREADING_PLAGUE: &str = "Whenever a creature enters, destroy all other creatures that share a color with it. They can't be regenerated.";
const CLOUDSTONE_CURIO: &str = "Whenever a nonartifact permanent you control enters, you may return another permanent you control that shares a permanent type with it to its owner's hand.";

#[test]
fn the_plague_spares_the_creature_that_entered() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_enchantment_from_oracle(P0, "Spreading Plague", SPREADING_PLAGUE);
    let [drake, elemental] = ["Wind Drake", "Air Elemental"].map(|name| {
        scenario
            .add_creature(P1, name, 2, 2)
            .with_color(vec![ManaColor::Blue])
            .id()
    });
    let bear = scenario
        .add_creature(P1, "Grizzly Bears", 2, 2)
        .with_color(vec![ManaColor::Green])
        .id();
    let merfolk = scenario
        .add_creature_to_hand(P0, "Coral Merfolk", 2, 1)
        .with_color(vec![ManaColor::Blue])
        .id();
    let mut runner = scenario.build();
    runner.cast(merfolk).resolve();
    runner.advance_until_stack_empty();
    let zone = |id| runner.state().objects[&id].zone;
    assert_eq!(
        [merfolk, drake, elemental, bear].map(zone),
        [
            Zone::Battlefield,
            Zone::Graveyard,
            Zone::Graveyard,
            Zone::Battlefield
        ]
    );
}

/// Casts a creature beside the Curio and accepts the return, if it is offered.
fn curio(others: usize) -> (GameRunner, Vec<engine::types::identifiers::ObjectId>) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_artifact_from_oracle(P0, "Cloudstone Curio", CLOUDSTONE_CURIO);
    let mut creatures: Vec<_> = (0..others)
        .map(|_| scenario.add_creature(P0, "Centaur Courser", 3, 3).id())
        .collect();
    let merfolk = scenario
        .add_creature_to_hand(P0, "Coral Merfolk", 2, 1)
        .id();
    creatures.push(merfolk);
    let mut runner = scenario.build();
    runner.cast(merfolk).commit();
    for _ in 0..8 {
        match runner.state().waiting_for {
            WaitingFor::OptionalEffectChoice { .. } => {
                runner
                    .act(GameAction::DecideOptionalEffect { accept: true })
                    .unwrap();
            }
            WaitingFor::Priority { .. } if !runner.state().stack.is_empty() => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            _ => break,
        }
    }
    (runner, creatures)
}

#[test]
fn the_curio_returns_another_permanent_than_the_one_that_entered() {
    let (runner, creatures) = curio(1);
    if let WaitingFor::EffectZoneChoice { cards, .. } = &runner.state().waiting_for {
        assert_eq!(cards, &creatures[..1]);
        return;
    }
    let zone = |index: usize| runner.state().objects[&creatures[index]].zone;
    assert_eq!((zone(0), zone(1)), (Zone::Hand, Zone::Battlefield));
}

#[test]
fn a_creature_that_enters_alone_stays() {
    let (runner, creatures) = curio(0);
    assert_eq!(
        runner.state().objects[&creatures[0]].zone,
        Zone::Battlefield
    );
}
