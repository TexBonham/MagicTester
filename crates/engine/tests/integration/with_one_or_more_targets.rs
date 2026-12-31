//! "With one or more targets" is a number of targets, as "with a single target" is: Wyll's
//! Reversal takes a spell or an ability that has a target, and "that many" is how many it has.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;

const WYLLS_REVERSAL: &str = "Choose target spell or ability with one or more targets. Roll a d20 and add the greatest power among creatures you control.\n1—14 | You may choose new targets for that spell or ability.\n15+ | You may choose new targets for that spell or ability. Then copy it. You may choose new targets for the copy.";
const VORACIOUS_BIBLIOPHILE: &str =
    "Flying, vigilance\nWhenever you cast a spell with one or more targets, draw that many cards.";
const ARCEE: &str = "Whenever you cast a spell that targets one or more creatures or Vehicles you control, put that many +1/+1 counters on Arcee. Convert Arcee.";
const ROD_OF_RUIN: &str = "{3}, {T}: This artifact deals 1 damage to any target.";
const SHOCK: &str = "Shock deals 2 damage to any target.";
const SYMBIOSIS: &str = "Two target creatures each get +2/+2 until end of turn.";
const SEEDS_OF_STRENGTH: &str = "Target creature gets +1/+1 until end of turn.\nTarget creature gets +1/+1 until end of turn.\nTarget creature gets +1/+1 until end of turn.";

/// The targets offered for the first slot, after `spell` was announced.
fn offered(runner: &mut GameRunner, spell: ObjectId) -> Vec<TargetRef> {
    let card_id = runner.state().objects[&spell].card_id;
    runner
        .act(GameAction::CastSpell {
            object_id: spell,
            card_id,
            targets: vec![],
            payment_mode: CastPaymentMode::Auto,
        })
        .unwrap();
    match &runner.state().waiting_for {
        WaitingFor::TargetSelection { target_slots, .. } => target_slots[0].legal_targets.clone(),
        other => panic!("no target is asked for: {other:?}"),
    }
}

#[test]
fn a_spell_or_an_ability_that_has_a_target() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for _ in 0..3 {
        scenario.add_basic_land(P0, ManaColor::Red);
    }
    let rod = scenario
        .add_artifact_from_oracle(P0, "Rod of Ruin", ROD_OF_RUIN)
        .id();
    let giant = scenario.add_creature_to_hand(P0, "Hill Giant", 3, 3).id();
    let shock = scenario
        .add_spell_to_hand_from_oracle(P0, "Shock", true, SHOCK)
        .id();
    let reversal = scenario
        .add_spell_to_hand_from_oracle(P0, "Wyll's Reversal", true, WYLLS_REVERSAL)
        .id();
    let mut runner = scenario.build();
    runner.cast(giant).commit();
    runner.cast(shock).target_player(P0).commit();
    runner
        .act(GameAction::ActivateAbility {
            source_id: rod,
            ability_index: 0,
            payment_mode: CastPaymentMode::Auto,
        })
        .unwrap();
    runner
        .act(GameAction::ChooseTarget {
            target: Some(TargetRef::Player(P0)),
        })
        .unwrap();
    let ability = runner.state().stack.last().unwrap().id;
    assert_eq!(runner.state().stack.len(), 3);

    let mut legal = offered(&mut runner, reversal);
    legal.sort();
    let mut expected = vec![TargetRef::Object(shock), TargetRef::Object(ability)];
    expected.sort();
    assert_eq!(legal, expected);

    runner
        .act(GameAction::ChooseTarget {
            target: Some(TargetRef::Object(shock)),
        })
        .unwrap();
    for _ in 0..20 {
        match runner.state().waiting_for.clone() {
            WaitingFor::RetargetChoice { .. } => {
                runner
                    .act(GameAction::RetargetSpell {
                        new_targets: vec![Some(TargetRef::Player(P1))],
                    })
                    .unwrap();
            }
            WaitingFor::CopyRetarget { .. } => {
                runner.act(GameAction::KeepAllCopyTargets).unwrap();
            }
            WaitingFor::OptionalEffectChoice { .. } => {
                runner
                    .act(GameAction::DecideOptionalEffect { accept: true })
                    .unwrap();
            }
            WaitingFor::Priority { .. } if runner.state().stack.len() == 1 => break,
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            other => panic!("unexpected {other:?}"),
        }
    }
    let damage = 20 - runner.life(P1);
    assert!(
        damage == 2 || damage == 4,
        "Shock, and on 15 or more its copy, goes to the new target: {damage}"
    );
    assert_eq!(runner.life(P0), 19, "the Rod's ability keeps its target");
}

/// The cards in hand of a player with the Bibliophile after `text` was cast at `targets`.
fn drawn(text: &str, targets: impl Fn(&[ObjectId; 2]) -> Vec<ObjectId>) -> usize {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_creature_from_oracle(P0, "Voracious Bibliophile", 3, 3, VORACIOUS_BIBLIOPHILE);
    let creatures =
        [P0, P1].map(|player| scenario.add_creature(player, "Grizzly Bears", 2, 2).id());
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Test Spell", true, text)
        .id();
    scenario.with_library_top(P0, &["Plains"; 6]);
    let mut runner = scenario.build();
    runner
        .cast(spell)
        .target_objects(&targets(&creatures))
        .resolve();
    runner.advance_until_stack_empty();
    runner.state().players[0].hand.len()
}

#[test]
fn as_many_cards_as_the_spell_has_targets() {
    assert_eq!(drawn(SYMBIOSIS, |both| both.to_vec()), 2);
    assert_eq!(drawn(SHOCK, |both| vec![both[1]]), 1);
    assert_eq!(
        drawn(SEEDS_OF_STRENGTH, |both| vec![both[0]; 3]),
        3,
        "one creature chosen three times is three targets"
    );
    assert_eq!(drawn("You gain 3 life.", |_| vec![]), 0);
}

#[test]
fn as_many_counters_as_creatures_of_mine_are_targeted() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let arcee = scenario
        .add_creature_from_oracle(P0, "Arcee, Acrobatic Coupe", 2, 2, ARCEE)
        .id();
    let [mine, other, foe] =
        [P0, P0, P1].map(|player| scenario.add_creature(player, "Grizzly Bears", 2, 2).id());
    let [first, second] = [(); 2].map(|()| {
        scenario
            .add_spell_to_hand_from_oracle(P0, "Symbiosis", true, SYMBIOSIS)
            .id()
    });
    let mut runner = scenario.build();
    let counters = |runner: &GameRunner| {
        runner.state().objects[&arcee]
            .counters(Reader::Outside)
            .get(&CounterType::Plus1Plus1)
            .copied()
            .unwrap_or(0)
    };
    runner.cast(first).target_objects(&[mine, foe]).resolve();
    runner.advance_until_stack_empty();
    assert_eq!(counters(&runner), 1);
    runner.cast(second).target_objects(&[mine, other]).resolve();
    runner.advance_until_stack_empty();
    assert_eq!(counters(&runner), 3);
}
