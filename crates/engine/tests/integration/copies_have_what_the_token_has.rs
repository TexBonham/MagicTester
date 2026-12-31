//! CR 111.3 + CR 707.2: "Create a 5/1 red Elemental creature token named Lightning Rager. It has
//! trample, haste, and ..." What the creating instruction says a token has is part of its text, so
//! a copy of the token has it, too. "It gains haste" is an effect on that one token.

use engine::game::keywords::has_keyword;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::ManaType;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::shared_card_db;

const GROWTH: &str =
    "Create a 0/1 colorless Eldrazi Spawn creature token. It has \"Sacrifice this token: Add {C}.\"";
const RAGER: &str = "Create a 5/1 red Elemental creature token named Lightning Rager. It has trample, haste, and \"At the beginning of the end step, sacrifice this token.\"";
const ASTRAL_DRAGON: &str = "Flying\nProject Image — When this creature enters, create two tokens that are copies of target noncreature permanent, except they're 3/3 Dragon creatures in addition to their other types, and they have flying.";
const COPY: &str = "Create a token that's a copy of target creature token you control.";
const HASTY_COPY: &str =
    "Create a token that's a copy of target creature you control. That token gains haste.";

fn named(runner: &GameRunner, name: &str) -> Vec<ObjectId> {
    let state = runner.state();
    let mut ids: Vec<ObjectId> = state
        .battlefield
        .iter()
        .copied()
        .filter(|id| state.objects[id].name == name)
        .collect();
    ids.sort();
    ids
}

/// Casts the first spell, then copies the token called `name` with the second one. Returns the
/// original and the copy.
fn create_and_copy(first: &str, name: &str) -> (GameRunner, [ObjectId; 2]) {
    let mut scenario = GameScenario::new();
    scenario
        .at_phase(Phase::PreCombatMain)
        .with_library_top(P0, &["Forest"]);
    let first = scenario
        .add_spell_to_hand_from_oracle(P0, "First", false, first)
        .id();
    let copy = scenario
        .add_spell_to_hand_from_oracle(P0, "Second", false, COPY)
        .id();
    let mut runner = scenario.build();
    runner.cast(first).commit();
    runner.advance_until_stack_empty();
    let [original] = named(&runner, name)[..] else {
        panic!("one token first");
    };
    runner.cast(copy).target_object(original).commit();
    runner.advance_until_stack_empty();
    let both = named(&runner, name);
    let [_, second] = both[..] else {
        panic!("the copy has the name: {both:?}");
    };
    (runner, [original, second])
}

#[test]
fn a_copied_spawn_can_be_sacrificed_for_mana() {
    let (mut runner, [_, copy]) = create_and_copy(GROWTH, "Eldrazi Spawn");
    runner
        .act(GameAction::ActivateAbility {
            source_id: copy,
            ability_index: 0,
            payment_mode: Default::default(),
        })
        .unwrap();
    assert!(!runner.state().battlefield.contains(&copy));
    assert_eq!(
        runner.state().players[0]
            .mana_pool
            .count_color(ManaType::Colorless),
        1
    );
}

#[test]
fn a_copied_rager_tramples_hastes_and_goes() {
    let (mut runner, both) = create_and_copy(RAGER, "Lightning Rager");
    for id in both {
        let object = &runner.state().objects[&id];
        assert!(has_keyword(object, &Keyword::Trample));
        assert!(has_keyword(object, &Keyword::Haste));
    }
    for _ in 0..40 {
        match runner.state().waiting_for.clone() {
            WaitingFor::OrderTriggers { triggers, .. } => {
                runner
                    .act(GameAction::OrderTriggers {
                        order: (0..triggers.len()).collect(),
                    })
                    .unwrap();
            }
            WaitingFor::DeclareAttackers { .. } => {
                runner.declare_attackers(&[]).unwrap();
            }
            WaitingFor::Priority { .. }
                if runner.state().phase == Phase::End && runner.state().stack.is_empty() =>
            {
                break;
            }
            _ => {
                runner.act(GameAction::PassPriority).unwrap();
            }
        }
    }
    assert_eq!(named(&runner, "Lightning Rager"), []);
}

/// The token catalog knows the Rager of the real card. What the card says about it isn't there
/// twice, neither on the token nor on its copy.
#[test]
fn a_real_rager_has_its_trigger_once() {
    let db = shared_card_db().expect("the card fixture");
    let mut scenario = GameScenario::new();
    scenario.with_library_top(P0, &["Plains"; 3]);
    scenario.add_real_card(P0, "Rite of the Raging Storm", Zone::Battlefield, db);
    let copy = scenario
        .add_spell_to_hand_from_oracle(P0, "Second", false, COPY)
        .id();
    let mut runner = scenario.build();
    let state = runner.state_mut();
    state.turn_number = 2;
    state.phase = Phase::Untap;
    state.active_player = P0;
    state.priority_player = P0;
    runner.auto_advance_to_main_phase();
    runner.advance_until_stack_empty();
    let [original] = named(&runner, "Lightning Rager")[..] else {
        panic!("one token first");
    };
    runner.cast(copy).target_object(original).commit();
    runner.advance_until_stack_empty();
    let both = named(&runner, "Lightning Rager");
    assert_eq!(both.len(), 2);
    for id in both {
        let object = &runner.state().objects[&id];
        assert!(has_keyword(object, &Keyword::Trample));
        assert!(has_keyword(object, &Keyword::Haste));
        let at_the_end = object
            .trigger_definitions
            .iter_unchecked()
            .filter(|entry| entry.definition.phase == Some(Phase::End))
            .count();
        assert_eq!(at_the_end, 1);
    }
}

#[test]
fn a_copied_dragon_image_flies() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let trinket = scenario
        .add_artifact_from_oracle(P0, "Trinket", "Indestructible")
        .id();
    let dragon = scenario
        .add_creature_to_hand_from_oracle(P0, "Astral Dragon", 4, 4, ASTRAL_DRAGON)
        .id();
    let copy = scenario
        .add_spell_to_hand_from_oracle(P0, "Second", false, COPY)
        .id();
    let mut runner = scenario.build();
    runner.cast(dragon).commit();
    for _ in 0..12 {
        match runner.state().waiting_for.clone() {
            WaitingFor::TriggerTargetSelection { .. } => {
                runner
                    .act(GameAction::SelectTargets {
                        targets: vec![TargetRef::Object(trinket)],
                    })
                    .unwrap();
            }
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => break,
            _ => {
                runner.act(GameAction::PassPriority).unwrap();
            }
        }
    }
    let images = named(&runner, "Trinket");
    assert_eq!(images.len(), 3, "the artifact and two images");
    let image = *images.iter().find(|id| **id != trinket).unwrap();
    runner.cast(copy).target_object(image).commit();
    runner.advance_until_stack_empty();
    let fourth = *named(&runner, "Trinket").last().unwrap();
    assert!(!images.contains(&fourth));
    let object = &runner.state().objects[&fourth];
    assert_eq!(
        (
            object.power(Reader::Outside),
            object.toughness(Reader::Outside)
        ),
        (Some(3), Some(3))
    );
    assert!(has_keyword(object, &Keyword::Flying));
}

/// What a token gains isn't part of its text.
#[test]
fn a_haste_that_was_gained_is_not_copied() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let bear = scenario.add_creature(P0, "Bear", 2, 2).id();
    let first = scenario
        .add_spell_to_hand_from_oracle(P0, "First", false, HASTY_COPY)
        .id();
    let second = scenario
        .add_spell_to_hand_from_oracle(P0, "Second", false, COPY)
        .id();
    let mut runner = scenario.build();
    runner.cast(first).target_object(bear).commit();
    runner.advance_until_stack_empty();
    let hasty = named(&runner, "Bear")[1];
    assert!(has_keyword(
        &runner.state().objects[&hasty],
        &Keyword::Haste
    ));
    runner.cast(second).target_object(hasty).commit();
    runner.advance_until_stack_empty();
    let plain = named(&runner, "Bear")[2];
    assert!(!has_keyword(
        &runner.state().objects[&plain],
        &Keyword::Haste
    ));
}
