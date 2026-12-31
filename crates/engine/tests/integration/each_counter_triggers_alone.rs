//! CR 603.2c + CR 122.1: "Whenever a +1/+1 counter is put on this creature" triggers once for
//! each of the counters that are put on it together (rulings of Fathom Mage, Flourishing
//! Defenses and Protean Hydra). "One or more counters" (Simic Ascendancy, Dusk Legion Duelist)
//! stays one trigger.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;

const FATHOM_MAGE: &str = "Evolve (Whenever a creature you control enters, if that creature has greater power or toughness than this creature, put a +1/+1 counter on this creature.)\nWhenever a +1/+1 counter is put on this creature, you may draw a card.";
const FLOURISHING_DEFENSES: &str = "Whenever a -1/-1 counter is put on a creature, you may create a 1/1 green Elf Warrior creature token.";
const PROTEAN_HYDRA: &str = "This creature enters with X +1/+1 counters on it.\nIf damage would be dealt to this creature, prevent that damage and remove that many +1/+1 counters from it.\nWhenever a +1/+1 counter is removed from this creature, put two +1/+1 counters on it at the beginning of the next end step.";
const ARWEN: &str = "Each other creature you control enters with a number of additional +1/+1 counters on it equal to Arwen's toughness.";
const SIMIC_ASCENDANCY: &str = "{1}{G}{U}: Put a +1/+1 counter on target creature you control.\nWhenever one or more +1/+1 counters are put on a creature you control, put that many growth counters on this enchantment.\nAt the beginning of your upkeep, if this enchantment has twenty or more growth counters on it, you win the game.";
const DUSK_LEGION_DUELIST: &str = "Vigilance\nWhenever one or more +1/+1 counters are put on this creature, draw a card. This ability triggers only once each turn.";
const ANT_MAN: &str = "Whenever Ant-Man attacks, you may pay {1}. When you do, put a +1/+1 counter on target creature.\nWhenever you put a +1/+1 counter on a creature, create a 1/1 green Insect creature token. This ability triggers only once each turn.";
const EXPANDED_ANATOMY: &str =
    "Put two +1/+1 counters on target creature. It gains vigilance until end of turn.";
const STINGING_SHOT: &str = "Put three -1/-1 counters on target creature with flying.\nCycling {2} ({2}, Discard this card: Draw a card.)";
const SHOCK: &str = "Shock deals 2 damage to any target.";

fn board() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Library Card"; 6]);
    }
    scenario
}

fn spell(scenario: &mut GameScenario, name: &str, instant: bool, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, name, instant, text)
        .with_mana_cost(ManaCost::generic(0))
        .id()
}

/// Resolves everything and says yes to every "may". Returns how often P0 was asked.
fn settle(runner: &mut GameRunner) -> usize {
    for asked in 0..40 {
        runner.advance_until_stack_empty();
        if !matches!(
            runner.state().waiting_for,
            WaitingFor::OptionalEffectChoice { player: P0, .. }
        ) {
            return asked;
        }
        runner
            .act(GameAction::DecideOptionalEffect { accept: true })
            .expect("P0 says yes");
    }
    panic!("it doesn't end: {:?}", runner.state().waiting_for);
}

fn counters(runner: &GameRunner, id: ObjectId, kind: &CounterType) -> u32 {
    let counters = runner.state().objects[&id].counters(Reader::Outside);
    counters.get(kind).copied().unwrap_or(0)
}

fn tokens(runner: &GameRunner, name: &str) -> usize {
    let state = runner.state();
    state
        .battlefield
        .iter()
        .filter(|id| state.objects[*id].name == name)
        .count()
}

/// P0 has `name` and puts two +1/+1 counters on it at once.
fn two_counters_on(name: &str, text: &str) -> (GameRunner, ObjectId, usize) {
    let mut scenario = board();
    let creature = scenario.add_creature_from_oracle(P0, name, 2, 2, text).id();
    let anatomy = spell(&mut scenario, "Expanded Anatomy", false, EXPANDED_ANATOMY);
    let mut runner = scenario.build();
    runner.cast(anatomy).target_object(creature).commit();
    let asked = settle(&mut runner);
    assert_eq!(counters(&runner, creature, &CounterType::Plus1Plus1), 2);
    (runner, creature, asked)
}

#[test]
fn fathom_mage_draws_for_each_counter() {
    let (runner, _, asked) = two_counters_on("Fathom Mage", FATHOM_MAGE);
    assert_eq!((asked, runner.state().players[0].hand.len()), (2, 2));
}

/// Ruling: "its last ability will trigger once for each +1/+1 counter it entered with."
#[test]
fn fathom_mage_draws_for_the_counters_it_enters_with() {
    let mut scenario = board();
    scenario.add_creature_from_oracle(P0, "Arwen, Weaver of Hope", 2, 2, ARWEN);
    let mage = scenario
        .add_creature_to_hand_from_oracle(P0, "Fathom Mage", 1, 1, FATHOM_MAGE)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    runner.cast(mage).commit();
    assert_eq!(settle(&mut runner), 2);
    assert_eq!(runner.state().players[0].hand.len(), 2);
}

#[test]
fn flourishing_defenses_makes_an_elf_for_each_counter() {
    let mut scenario = board();
    scenario.add_enchantment_from_oracle(P0, "Flourishing Defenses", FLOURISHING_DEFENSES);
    let mut dragon = scenario.add_creature(P1, "Test Dragon", 4, 4);
    dragon.with_keyword(Keyword::Flying);
    let dragon = dragon.id();
    let shot = spell(&mut scenario, "Stinging Shot", true, STINGING_SHOT);
    let mut runner = scenario.build();
    runner.cast(shot).target_object(dragon).commit();
    assert_eq!(settle(&mut runner), 3);
    assert_eq!(tokens(&runner, "Elf Warrior"), 3);
}

/// Ruling: "If multiple +1/+1 counters are removed from Protean Hydra at once, its last ability
/// will trigger that many times."
#[test]
fn protean_hydra_grows_back_two_for_each_counter() {
    let mut scenario = board();
    let hydra = scenario
        .add_creature_from_oracle(P0, "Protean Hydra", 0, 0, PROTEAN_HYDRA)
        .with_plus_counters(4)
        .id();
    let shock = spell(&mut scenario, "Shock", true, SHOCK);
    let mut runner = scenario.build();
    runner.cast(shock).target_object(hydra).commit();
    settle(&mut runner);
    assert_eq!(counters(&runner, hydra, &CounterType::Plus1Plus1), 2);
    for _ in 0..40 {
        let state = runner.state();
        if state.phase == Phase::End
            && state.stack.is_empty()
            && state.delayed_triggers.is_empty()
            && matches!(state.waiting_for, WaitingFor::Priority { .. })
        {
            break;
        }
        let action = match runner.state().waiting_for {
            WaitingFor::DeclareAttackers { .. } => GameAction::DeclareAttackers {
                attacks: vec![],
                bands: vec![],
            },
            WaitingFor::OrderTriggers { ref triggers, .. } => GameAction::OrderTriggers {
                order: (0..triggers.len()).collect(),
            },
            _ => GameAction::PassPriority,
        };
        runner.act(action).expect("the turn goes on");
    }
    assert_eq!(runner.state().phase, Phase::End);
    assert_eq!(counters(&runner, hydra, &CounterType::Plus1Plus1), 6);
}

#[test]
fn one_or_more_counters_are_one_trigger() {
    let (runner, _, _) = two_counters_on("Dusk Legion Duelist", DUSK_LEGION_DUELIST);
    assert_eq!(runner.state().players[0].hand.len(), 1);

    let mut scenario = board();
    let ascendancy = scenario
        .add_enchantment_from_oracle(P0, "Simic Ascendancy", SIMIC_ASCENDANCY)
        .id();
    let bears = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let anatomy = spell(&mut scenario, "Expanded Anatomy", false, EXPANDED_ANATOMY);
    let mut runner = scenario.build();
    runner.cast(anatomy).target_object(bears).commit();
    runner.pass_both_players();
    assert_eq!(runner.state().stack.len(), 1);
    settle(&mut runner);
    let growth = CounterType::Generic("growth".to_string());
    assert_eq!(counters(&runner, ascendancy, &growth), 2);
}

/// "This ability triggers only once each turn" holds for counters put on together, too.
#[test]
fn ant_man_makes_one_insect_for_two_counters() {
    let (runner, _, _) = two_counters_on("Ant-Man, Colony Commander", ANT_MAN);
    assert_eq!(tokens(&runner, "Insect"), 1);
}
