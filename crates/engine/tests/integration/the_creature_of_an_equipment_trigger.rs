//! "Whenever equipped creature attacks, … The creature gets +N/+N": the attacker gets it.

use engine::game::combat::AttackTarget;
use engine::game::game_object::AttachTarget;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const PACT_WEAPON: &str = "As long as this Equipment is attached to a creature, you don't lose the game for having 0 or less life.\nWhenever equipped creature attacks, draw a card and reveal it. The creature gets +X/+X until end of turn and you lose X life, where X is that card's mana value.\nEquip—Discard a card.";
const SLAB_HAMMER: &str = "Whenever equipped creature attacks, you may return a land you control to its owner's hand. If you do, the creature gets +2/+2 until end of turn.\nEquip {2}";

/// P0's first turn with a 1/1 that carries the Equipment; P0 owns a land, and the top cards of
/// their library have mana value 4.
fn attack(name: &str, text: &str) -> (GameRunner, ObjectId, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Plains"; 4]);
    }
    for _ in 0..2 {
        scenario
            .add_creature_to_library_top(P0, "Hill Giant", 3, 3)
            .with_mana_cost(ManaCost::generic(4));
    }
    let cadet = scenario.add_creature(P0, "Eager Cadet", 1, 1).id();
    let other = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    scenario.add_basic_land(P0, ManaColor::Red);
    let equipment = scenario
        .add_artifact_from_oracle(P0, name, text)
        .with_subtypes(vec!["Equipment"])
        .id();
    let mut runner = scenario.build();
    let state = runner.state_mut();
    state.objects.get_mut(&equipment).unwrap().attached_to = Some(AttachTarget::Object(cadet));
    state
        .objects
        .get_mut(&cadet)
        .unwrap()
        .attachments
        .push(equipment);
    state.layers_dirty.mark_full();
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(cadet, AttackTarget::Player(P1))])
        .expect("the creature attacks");
    (runner, cadet, other)
}

/// Passes priority until the stack is empty, saying yes to every offer.
fn settle(runner: &mut GameRunner) {
    for _ in 0..20 {
        match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return,
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            WaitingFor::OptionalEffectChoice { .. } => {
                runner
                    .act(GameAction::DecideOptionalEffect { accept: true })
                    .unwrap();
            }
            WaitingFor::EffectZoneChoice { cards, .. } => {
                runner
                    .act(GameAction::SelectCards {
                        cards: vec![cards[0]],
                    })
                    .unwrap();
            }
            other => panic!("an unexpected question: {other:?}"),
        }
    }
    panic!("the stack never emptied");
}

fn size(runner: &GameRunner, id: ObjectId) -> (Option<i32>, Option<i32>) {
    let object = &runner.state().objects[&id];
    (
        object.power(Reader::Outside),
        object.toughness(Reader::Outside),
    )
}

#[test]
fn pact_weapon_makes_the_attacker_bigger_by_the_drawn_card() {
    let (mut runner, cadet, other) = attack("Pact Weapon", PACT_WEAPON);
    settle(&mut runner);
    assert_eq!(size(&runner, cadet), (Some(5), Some(5)));
    assert_eq!(size(&runner, other), (Some(2), Some(2)));
    assert_eq!(runner.life(P0), 16);
}

#[test]
fn slab_hammer_makes_the_attacker_bigger_for_a_land() {
    let (mut runner, cadet, other) = attack("Slab Hammer", SLAB_HAMMER);
    settle(&mut runner);
    assert_eq!(size(&runner, cadet), (Some(3), Some(3)));
    assert_eq!(size(&runner, other), (Some(2), Some(2)));
    let state = runner.state();
    let lands = state
        .objects
        .values()
        .filter(|object| object.name == "Mountain" && object.zone == Zone::Hand)
        .count();
    assert_eq!(lands, 1);
}
