//! CR 719.3b + CR 707.2: a permanent that was cast as a prototyped spell has the prototype's mana
//! cost, color, power and toughness, and so have the copies made of it (Skitterbeam Battalion's
//! ruling: "which vary depending on whether it was cast as a prototyped spell").

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::ability::TargetRef;
use engine::types::actions::{AlternativeCastDecision, GameAction};
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const SKITTERBEAM: &str = "Prototype {3}{R}{R} — 2/2 (You may cast this spell with different mana cost, color, and size. It keeps its abilities and types.)\nTrample, haste\nWhen this creature enters, if you cast it, create two tokens that are copies of it.";
const STEEL_SERAPH: &str = "Prototype {1}{W}{W} — 3/3 (You may cast this spell with different mana cost, color, and size. It keeps its abilities and types.)\nFlying\nAt the beginning of combat on your turn, target creature you control gains your choice of flying, vigilance, or lifelink until end of turn.";
const CLONE: &str =
    "You may have this creature enter as a copy of any creature on the battlefield.";
const MURDER: &str = "Destroy target creature.";

fn mana(color: ManaType, amount: usize) -> Vec<ManaUnit> {
    (0..amount)
        .map(|_| ManaUnit::new(color, ObjectId(0), false, vec![]))
        .collect()
}

/// Name, power, toughness, colors and mana value of every permanent called `name`.
fn copies(runner: &GameRunner, name: &str) -> Vec<(ObjectId, i32, i32, Vec<ManaColor>, u32)> {
    let state = runner.state();
    let mut found: Vec<_> = state
        .battlefield
        .iter()
        .filter_map(|id| state.objects.get(id))
        .filter(|object| object.name == name)
        .map(|object| {
            (
                object.id,
                object.power(Reader::Outside).unwrap(),
                object.toughness(Reader::Outside).unwrap(),
                object.color.clone(),
                object.mana_cost.mana_value(),
            )
        })
        .collect();
    found.sort_by_key(|copy| copy.0);
    found
}

fn cast(runner: &mut GameRunner, spell: ObjectId, decision: AlternativeCastDecision) {
    drop(runner.cast(spell).alternative_cast(decision).commit());
    runner.advance_until_stack_empty();
}

#[test]
fn the_battalion_s_tokens_are_as_big_as_the_battalion() {
    for (decision, size, colors, mana_value) in [
        (
            AlternativeCastDecision::Alternative,
            2,
            vec![ManaColor::Red],
            5,
        ),
        (AlternativeCastDecision::Normal, 4, vec![], 9),
    ] {
        let mut scenario = GameScenario::new();
        scenario
            .at_phase(Phase::PreCombatMain)
            .with_mana_pool(P0, mana(ManaType::Red, 9));
        let battalion = scenario
            .add_creature_to_hand(P0, "Skitterbeam Battalion", 4, 4)
            .as_artifact_creature()
            .with_subtypes(vec!["Construct"])
            .from_oracle_text_with_keywords(&["Prototype", "Trample", "Haste"], SKITTERBEAM)
            .with_mana_cost(ManaCost::generic(9))
            .id();
        let mut runner = scenario.build();
        cast(&mut runner, battalion, decision);

        let seen = copies(&runner, "Skitterbeam Battalion");
        assert_eq!(seen.len(), 3, "the Battalion and two tokens");
        for (id, power, toughness, color, value) in seen {
            assert_eq!(
                (power, toughness, color, value),
                (size, size, colors.clone(), mana_value),
                "{id:?} (the Battalion is {battalion:?})"
            );
        }
    }
}

/// Casts Clone and lets it copy the only creature.
fn clone_it(runner: &mut GameRunner, clone: ObjectId, original: ObjectId) {
    runner.cast(clone).commit();
    for _ in 0..20 {
        let action = match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return,
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::ReplacementChoice { .. } => GameAction::ChooseReplacement { index: 0 },
            WaitingFor::CopyTargetChoice { .. } => GameAction::ChooseTarget {
                target: Some(TargetRef::Object(original)),
            },
            other => panic!("unexpected question: {other:?}"),
        };
        runner.act(action).unwrap();
    }
    panic!("Clone never entered");
}

#[test]
fn a_clone_keeps_the_prototype_s_size_and_the_card_gets_its_own_back() {
    let mut scenario = GameScenario::new();
    scenario
        .at_phase(Phase::PreCombatMain)
        .with_mana_pool(P0, mana(ManaType::White, 3));
    let seraph = scenario
        .add_creature_to_hand(P0, "Steel Seraph", 5, 4)
        .as_artifact_creature()
        .with_subtypes(vec!["Angel"])
        .from_oracle_text_with_keywords(&["Prototype", "Flying"], STEEL_SERAPH)
        .with_mana_cost(ManaCost::generic(6))
        .id();
    let clone = scenario
        .add_creature_to_hand_from_oracle(P0, "Clone", 0, 0, CLONE)
        .id();
    let kill = scenario
        .add_spell_to_hand_from_oracle(P0, "Murder", true, MURDER)
        .id();
    let mut runner = scenario.build();
    cast(&mut runner, seraph, AlternativeCastDecision::Alternative);
    clone_it(&mut runner, clone, seraph);

    let white = (3, 3, vec![ManaColor::White], 3);
    let as_white = |runner: &GameRunner| -> Vec<ObjectId> {
        copies(runner, "Steel Seraph")
            .into_iter()
            .map(|(id, power, toughness, color, value)| {
                assert_eq!((power, toughness, color, value), white, "{id:?}");
                id
            })
            .collect()
    };
    assert_eq!(as_white(&runner), [seraph, clone]);

    runner.cast(kill).target_object(seraph).resolve();
    assert_eq!(as_white(&runner), [clone], "the copy stays as it is");
    let card = &runner.state().objects[&seraph];
    assert_eq!(card.zone, Zone::Graveyard);
    assert_eq!(card.color, vec![]);
    assert_eq!(card.mana_cost.mana_value(), 6);
}
