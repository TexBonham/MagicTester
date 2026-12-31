//! CR 614.1c: "enters with N counters on it if you cast it" and "... if you didn't cast it
//! from your hand" ask how the permanent came: cast at all, whatever zone it was cast from,
//! or cast from the hand (Nine-Lives Familiar, Epochrasite).

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::counter::CounterType;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const NINE_LIVES_FAMILIAR: &str = "This creature enters with eight revival counters on it if you cast it.\nWhen this creature dies, if it had a revival counter on it, return it to the battlefield with one fewer revival counter on it at the beginning of the next end step.";
const EPOCHRASITE: &str = "This creature enters with three +1/+1 counters on it if you didn't cast it from your hand.\nWhen this creature dies, exile it with three time counters on it and it gains suspend. (At the beginning of its owner's upkeep, they remove a time counter. When the last is removed, they may cast this card without paying its mana cost. It has haste.)";
const ZOMBIFY: &str = "Return target creature card from your graveyard to the battlefield.";
const MURDER: &str = "Destroy target creature.";
const KARADOR: &str = "This spell costs {1} less to cast for each creature card in your graveyard.\nOnce during each of your turns, you may cast a creature spell from your graveyard.";

#[derive(Clone, Copy)]
enum Comes {
    CastFromHand,
    CastFromGraveyard,
    PutOntoTheBattlefield,
}

fn revival() -> CounterType {
    CounterType::Generic("revival".to_string())
}

fn counters(runner: &GameRunner, id: ObjectId, kind: &CounterType) -> u32 {
    runner.state().objects[&id]
        .counters(Reader::Outside)
        .get(kind)
        .copied()
        .unwrap_or(0)
}

/// Brings the creature onto the battlefield and hands out a Murder for it.
fn enters(name: &str, text: &str, comes: Comes) -> (GameRunner, ObjectId, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let creature = match comes {
        Comes::CastFromHand => scenario.add_creature_to_hand_from_oracle(P0, name, 1, 1, text),
        Comes::CastFromGraveyard | Comes::PutOntoTheBattlefield => {
            let mut card = scenario.add_creature_to_graveyard(P0, name, 1, 1);
            card.from_oracle_text(text);
            card
        }
    }
    .with_mana_cost(ManaCost::generic(0))
    .id();
    let mut spell = |name: &str, text: &str| {
        scenario
            .add_spell_to_hand_from_oracle(P0, name, true, text)
            .with_mana_cost(ManaCost::generic(0))
            .id()
    };
    let zombify = spell("Zombify", ZOMBIFY);
    let murder = spell("Murder", MURDER);
    if matches!(comes, Comes::CastFromGraveyard) {
        scenario.add_creature_from_oracle(P0, "Karador, Ghost Chieftain", 3, 4, KARADOR);
    }
    let mut runner = scenario.build();
    match comes {
        Comes::CastFromHand | Comes::CastFromGraveyard => {
            runner.cast(creature).resolve();
        }
        Comes::PutOntoTheBattlefield => {
            runner.cast(zombify).target_object(creature).resolve();
        }
    }
    assert_eq!(runner.state().objects[&creature].zone, Zone::Battlefield);
    (runner, creature, murder)
}

#[test]
fn nine_lives_familiar_gets_its_counters_only_when_it_is_cast() {
    for (comes, expected) in [
        (Comes::CastFromHand, 8),
        (Comes::CastFromGraveyard, 8),
        (Comes::PutOntoTheBattlefield, 0),
    ] {
        let (runner, familiar, _) = enters("Nine-Lives Familiar", NINE_LIVES_FAMILIAR, comes);
        assert_eq!(counters(&runner, familiar, &revival()), expected);
    }
}

/// It comes back with one fewer than it had, and none of the eight again: it isn't cast.
#[test]
fn nine_lives_familiar_returns_with_seven() {
    let (mut runner, familiar, murder) = enters(
        "Nine-Lives Familiar",
        NINE_LIVES_FAMILIAR,
        Comes::CastFromHand,
    );
    runner.cast(murder).target_object(familiar).resolve();
    assert_eq!(runner.state().objects[&familiar].zone, Zone::Graveyard);
    runner.advance_to_end_step();
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().objects[&familiar].zone, Zone::Battlefield);
    assert_eq!(counters(&runner, familiar, &revival()), 7);
}

#[test]
fn epochrasite_is_small_only_when_it_is_cast_from_the_hand() {
    for (comes, expected) in [
        (Comes::CastFromHand, 0),
        (Comes::CastFromGraveyard, 3),
        (Comes::PutOntoTheBattlefield, 3),
    ] {
        let (runner, epochrasite, _) = enters("Epochrasite", EPOCHRASITE, comes);
        assert_eq!(
            counters(&runner, epochrasite, &CounterType::Plus1Plus1),
            expected
        );
    }
}
