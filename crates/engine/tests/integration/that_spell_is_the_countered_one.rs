//! "Counter target spell. …, where X is that spell's mana value": the countered spell, neither the
//! spell with the instruction nor the permanent whose arrival was the trigger.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::{ManaChoice, ManaChoicePrompt, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const SPELL_SWINDLE: &str = "Counter target spell. Create X Treasure tokens, where X is that spell's mana value. (They're artifacts with \"{T}, Sacrifice this token: Add one mana of any color.\")";
const MYSTIC_GENESIS: &str = "Counter target spell. Create an X/X green Ooze creature token, where X is that spell's mana value.";
const COUNTERPOINT: &str = "Counter target spell. You may cast a creature, instant, sorcery, or planeswalker spell from your graveyard with mana value less than or equal to that spell's mana value without paying its mana cost.";
const PLASM_CAPTURE: &str = "Counter target spell. At the beginning of your next first main phase, add X mana in any combination of colors, where X is that spell's mana value.";
const DRAINING_WHELK: &str = "Flash\nFlying\nWhen this creature enters, counter target spell. Put X +1/+1 counters on this creature, where X is that spell's mana value.";
const DUSTY_PARLOR: &str = "Whenever you cast an enchantment spell, put a number of +1/+1 counters equal to that spell's mana value on up to one target creature.";
const METALLURGIC_SUMMONINGS: &str = "Whenever you cast an instant or sorcery spell, create an X/X colorless Construct artifact creature token, where X is that spell's mana value.";

/// P1 has cast a spell of mana value 4 in its own turn; P0 has priority.
fn four_drop_of_the_opponent(mut scenario: GameScenario) -> (GameRunner, ObjectId) {
    scenario.at_phase(Phase::PreCombatMain);
    let giant = scenario
        .add_creature_to_hand(P1, "Hill Giant", 3, 3)
        .with_mana_cost(ManaCost::generic(4))
        .id();
    let colorless = ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]);
    scenario.with_mana_pool(P1, vec![colorless; 4]);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Plains"; 6]);
    }
    let mut runner = scenario.build();
    let state = runner.state_mut();
    state.active_player = P1;
    state.priority_player = P1;
    state.waiting_for = WaitingFor::Priority { player: P1 };
    runner.cast(giant).commit();
    runner.act(GameAction::PassPriority).unwrap();
    (runner, giant)
}

fn tokens(runner: &GameRunner, name: &str) -> Vec<ObjectId> {
    let state = runner.state();
    state
        .battlefield
        .iter()
        .copied()
        .filter(|id| state.objects[id].is_token && state.objects[id].name == name)
        .collect()
}

#[test]
fn a_treasure_for_each_mana_of_the_countered_spell() {
    let mut scenario = GameScenario::new();
    let swindle = scenario
        .add_spell_to_hand_from_oracle(P0, "Spell Swindle", true, SPELL_SWINDLE)
        .id();
    let (mut runner, giant) = four_drop_of_the_opponent(scenario);
    runner.cast(swindle).target_object(giant).resolve();
    assert_eq!(runner.state().objects[&giant].zone, Zone::Graveyard);
    assert_eq!(tokens(&runner, "Treasure").len(), 4);
}

#[test]
fn an_ooze_as_big_as_the_countered_spell() {
    let mut scenario = GameScenario::new();
    let genesis = scenario
        .add_spell_to_hand_from_oracle(P0, "Mystic Genesis", true, MYSTIC_GENESIS)
        .id();
    let (mut runner, giant) = four_drop_of_the_opponent(scenario);
    runner.cast(genesis).target_object(giant).resolve();
    let [ooze] = tokens(&runner, "Ooze")[..] else {
        panic!("one Ooze");
    };
    assert_eq!(
        runner.state().objects[&ooze].power(Reader::Outside),
        Some(4)
    );
}

#[test]
fn the_whelk_counts_the_spell_it_counters() {
    let mut scenario = GameScenario::new();
    let whelk = scenario
        .add_creature_to_hand_from_oracle(P0, "Draining Whelk", 1, 1, DRAINING_WHELK)
        .flash()
        .id();
    let (mut runner, giant) = four_drop_of_the_opponent(scenario);
    runner.cast(whelk).target_object(giant).resolve();
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().objects[&giant].zone, Zone::Graveyard);
    assert_eq!(
        runner.state().objects[&whelk]
            .counters(Reader::Outside)
            .get(&CounterType::Plus1Plus1),
        Some(&4)
    );
}

#[test]
fn a_card_up_to_the_mana_value_of_the_countered_spell() {
    let mut scenario = GameScenario::new();
    let counterpoint = scenario
        .add_spell_to_hand_from_oracle(P0, "Counterpoint", true, COUNTERPOINT)
        .id();
    let [four, five] = [4, 5].map(|mana_value| {
        scenario
            .add_creature_to_graveyard(P0, "Serra Angel", 4, 4)
            .with_mana_cost(ManaCost::generic(mana_value))
            .id()
    });
    let (mut runner, giant) = four_drop_of_the_opponent(scenario);
    runner
        .cast(counterpoint)
        .target_object(giant)
        .accept_optional()
        .resolve();
    if let WaitingFor::EffectZoneChoice { cards, .. } = &runner.state().waiting_for {
        assert_eq!(cards, &[four]);
        runner
            .act(GameAction::SelectCards { cards: vec![four] })
            .unwrap();
    }
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().objects[&four].zone, Zone::Battlefield);
    assert_eq!(runner.state().objects[&five].zone, Zone::Graveyard);
}

#[test]
fn mana_in_the_next_first_main_phase() {
    let mut scenario = GameScenario::new();
    let capture = scenario
        .add_spell_to_hand_from_oracle(P0, "Plasm Capture", true, PLASM_CAPTURE)
        .id();
    let (mut runner, giant) = four_drop_of_the_opponent(scenario);
    runner.cast(capture).target_object(giant).resolve();
    for _ in 0..60 {
        match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } => {
                if runner.state().active_player == P0
                    && runner.state().phase == Phase::PreCombatMain
                    && runner.state().stack.is_empty()
                {
                    break;
                }
                runner.act(GameAction::PassPriority).unwrap();
            }
            WaitingFor::DeclareAttackers { .. } => {
                runner.declare_attackers(&[]).unwrap();
            }
            WaitingFor::ChooseManaColor {
                choice: ManaChoicePrompt::AnyCombination { count: 4, .. },
                ..
            } => {
                let choice = ManaChoice::Combination(vec![ManaType::Red; 4]);
                runner
                    .act(GameAction::ChooseManaColor { choice, count: 1 })
                    .unwrap();
            }
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!(runner.state().players[0].mana_pool.total(), 4);
}

/// Without a spell that was named before, "that spell" is the one of the trigger event.
#[test]
fn whenever_you_cast_a_spell_that_spell_is_the_one_you_cast() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_enchantment_from_oracle(P0, "Metallurgic Summonings", METALLURGIC_SUMMONINGS);
    scenario.add_enchantment_from_oracle(P0, "Dusty Parlor", DUSTY_PARLOR);
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Divination", false, "Draw two cards.")
        .with_mana_cost(ManaCost::generic(3))
        .id();
    scenario.with_library_top(P0, &["Plains"; 6]);
    let colorless = ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]);
    scenario.with_mana_pool(P0, vec![colorless; 3]);
    let mut runner = scenario.build();
    runner.cast(spell).resolve();
    runner.advance_until_stack_empty();
    let [construct] = tokens(&runner, "Construct")[..] else {
        panic!("one Construct");
    };
    assert_eq!(
        runner.state().objects[&construct].power(Reader::Outside),
        Some(3)
    );
}
