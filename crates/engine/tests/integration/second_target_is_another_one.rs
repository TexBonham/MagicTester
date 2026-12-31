//! "Two target creatures", "a second target creature", "a third target": never the same one twice.

use engine::game::casting::can_cast_object_now;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;

const SWITCHEROO: &str = "Exchange control of two target creatures.";
const POLITICAL_TRICKERY: &str = "Exchange control of target land you control and target land an opponent controls. (This effect lasts indefinitely.)";
const SOUL_CONDUIT: &str = "{6}, {T}: Two target players exchange life totals.";
const DAGHATAR: &str = "Vigilance\nDaghatar enters with four +1/+1 counters on it.\n{1}{B/G}{B/G}: Move a +1/+1 counter from target creature onto a second target creature.";
const CONE_OF_FLAME: &str = "Cone of Flame deals 1 damage to any target, 2 damage to another target, and 3 damage to a third target.";

/// The targets that the open prompt offers for the slot it asks for.
fn offered(runner: &GameRunner) -> Vec<TargetRef> {
    let WaitingFor::TargetSelection { selection, .. } = &runner.state().waiting_for else {
        panic!("a target is chosen, got {:?}", runner.state().waiting_for);
    };
    selection.current_legal_targets.clone()
}

fn choose(runner: &mut GameRunner, target: TargetRef) {
    runner
        .act(GameAction::ChooseTarget {
            target: Some(target),
        })
        .expect("a legal target");
}

fn cast(runner: &mut GameRunner, spell: ObjectId) {
    let card_id = runner.state().objects[&spell].card_id;
    runner
        .act(GameAction::CastSpell {
            object_id: spell,
            card_id,
            targets: vec![],
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("the spell can be cast");
}

#[test]
fn control_of_two_different_creatures() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Switcheroo", false, SWITCHEROO)
        .id();
    scenario.add_creature(P0, "Grizzly Bears", 2, 2);
    let runner = scenario.build();
    assert!(
        !can_cast_object_now(runner.state(), P0, spell),
        "one creature isn't two targets"
    );

    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Switcheroo", false, SWITCHEROO)
        .id();
    let mine = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let [first, second] =
        ["Air Elemental", "Hill Giant"].map(|name| scenario.add_creature(P1, name, 4, 4).id());
    let mut runner = scenario.build();
    cast(&mut runner, spell);
    choose(&mut runner, TargetRef::Object(mine));
    assert_eq!(
        offered(&runner),
        [TargetRef::Object(first), TargetRef::Object(second)]
    );
    choose(&mut runner, TargetRef::Object(second));
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().objects[&mine].controller, P1);
    assert_eq!(runner.state().objects[&second].controller, P0);
}

/// Two instances of the word "target" stay two choices of their own.
#[test]
fn one_target_on_each_side() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Political Trickery", false, POLITICAL_TRICKERY)
        .id();
    let mine = scenario.add_basic_land(P0, ManaColor::Blue);
    let theirs = scenario.add_basic_land(P1, ManaColor::Red);
    let mut runner = scenario.build();
    let outcome = runner.cast(spell).target_objects(&[mine, theirs]).resolve();
    outcome.assert_controls(P1, mine);
    outcome.assert_controls(P0, theirs);
}

#[test]
fn life_totals_of_two_different_players() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let conduit = scenario
        .add_artifact_from_oracle(P0, "Soul Conduit", SOUL_CONDUIT)
        .id();
    for _ in 0..6 {
        scenario.add_basic_land(P0, ManaColor::White);
    }
    scenario.with_life(P0, 5);
    let mut runner = scenario.build();
    runner
        .act(GameAction::ActivateAbility {
            source_id: conduit,
            ability_index: 0,
            payment_mode: CastPaymentMode::Auto,
        })
        .unwrap();
    choose(&mut runner, TargetRef::Player(P0));
    if let WaitingFor::TargetSelection { .. } = runner.state().waiting_for {
        assert_eq!(offered(&runner), [TargetRef::Player(P1)]);
        choose(&mut runner, TargetRef::Player(P1));
    }
    runner.advance_until_stack_empty();
    assert_eq!((runner.life(P0), runner.life(P1)), (20, 5));
}

#[test]
fn a_counter_goes_onto_another_creature() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let daghatar = scenario
        .add_creature_from_oracle(P0, "Daghatar the Adamant", 0, 0, DAGHATAR)
        .with_plus_counters(4)
        .id();
    let [bear, giant] =
        ["Grizzly Bears", "Hill Giant"].map(|name| scenario.add_creature(P0, name, 3, 3).id());
    for _ in 0..3 {
        scenario.add_basic_land(P0, ManaColor::Green);
    }
    let mut runner = scenario.build();
    runner
        .act(GameAction::ActivateAbility {
            source_id: daghatar,
            ability_index: 0,
            payment_mode: CastPaymentMode::Auto,
        })
        .unwrap();
    choose(&mut runner, TargetRef::Object(daghatar));
    assert_eq!(
        offered(&runner),
        [TargetRef::Object(bear), TargetRef::Object(giant)]
    );
    choose(&mut runner, TargetRef::Object(bear));
    runner.advance_until_stack_empty();
    let counters = |id: ObjectId| {
        runner.state().objects[&id]
            .counters(engine::game::object_reads::Reader::Outside)
            .get(&CounterType::Plus1Plus1)
            .copied()
            .unwrap_or(0)
    };
    assert_eq!((counters(daghatar), counters(bear)), (3, 1));
}

#[test]
fn three_different_targets_of_one_spell() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let cone = scenario
        .add_spell_to_hand_from_oracle(P0, "Cone of Flame", false, CONE_OF_FLAME)
        .id();
    let wall = scenario.add_creature(P1, "Wall of Stone", 0, 8).id();
    let mut runner = scenario.build();
    cast(&mut runner, cone);
    let mut left = offered(&runner);
    for target in [TargetRef::Player(P1), TargetRef::Object(wall)] {
        choose(&mut runner, target.clone());
        left.retain(|other| *other != target);
        if left.len() > 1 {
            assert_eq!(offered(&runner), left);
        }
    }
    // Only P0 is left; a single legal target may be taken without a question.
    if let WaitingFor::TargetSelection { .. } = &runner.state().waiting_for {
        assert_eq!(offered(&runner), [TargetRef::Player(P0)]);
        choose(&mut runner, TargetRef::Player(P0));
    }
    let life = runner.life(P0);
    runner.advance_until_stack_empty();
    assert_eq!(runner.life(P0), life - 3);
}
