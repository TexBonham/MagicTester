//! "Counter target spell with mana value X", "destroy target artifact with mana value X": the X
//! that is announced has to give a legal target, so the ability is offered only while there is
//! such an X, and the prompt offers only these.

use engine::game::casting::{can_activate_ability_now, can_cast_object_now};
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const KOZILEK: &str = "When you cast this spell, if you have fewer than seven cards in hand, draw cards equal to the difference.\nMenace\nDiscard a card with mana value X: Counter target spell with mana value X.";
const GORILLA_SHAMAN: &str = "{X}{X}{1}: Destroy target noncreature artifact with mana value X.";
const SORIN: &str = "During your turn, creatures and planeswalkers you control have lifelink.\n[+2]: Sorin deals 1 damage to target player or planeswalker.\n[−X]: Return target creature card with mana value X from your graveyard to the battlefield. That creature is a Vampire in addition to its other types.";
const ARYEL: &str = "Vigilance\n{2}{W}, {T}: Create a 2/2 white Knight creature token with vigilance.\n{B}, {T}, Tap X untapped Knights you control: Destroy target creature with power X or less.";
const RESONANCE_TECHNICIAN: &str = "Flying\nWhen this creature enters, you may discard a card. If you do, investigate twice.\n{T}, Tap X untapped artifacts you control: Copy target instant or sorcery spell you control with mana value X. You may choose new targets for the copy.";
const SPELL_BURST: &str = "Buyback {3} (You may pay an additional {3} as you cast this spell. If you do, put this card into your hand as it resolves.)\nCounter target spell with mana value X.";

fn activate(runner: &mut GameRunner, source: ObjectId, ability_index: usize) {
    runner
        .act(GameAction::ActivateAbility {
            source_id: source,
            ability_index,
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("the ability can be activated");
}

/// The values the open prompt offers.
fn offered_x(runner: &GameRunner) -> Vec<u32> {
    let WaitingFor::ChooseXValue {
        min, max, refused, ..
    } = &runner.state().waiting_for
    else {
        panic!("X is announced, got {:?}", runner.state().waiting_for);
    };
    (*min..=*max).filter(|x| !refused.contains(x)).collect()
}

/// P0 has cast a spell of mana value 4, which is on the stack; P0 has priority.
fn with_a_four_drop_on_the_stack(mut scenario: GameScenario) -> (GameRunner, ObjectId) {
    let giant = scenario
        .add_creature_to_hand(P0, "Hill Giant", 3, 3)
        .with_mana_cost(ManaCost::generic(4))
        .id();
    let colorless = ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]);
    scenario.with_mana_pool(P0, vec![colorless; 4]);
    let mut runner = scenario.build();
    runner.cast(giant).commit();
    (runner, giant)
}

#[test]
fn kozilek_needs_a_spell_and_a_card_of_the_same_mana_value() {
    let board = |scenario: &mut GameScenario| {
        scenario.at_phase(Phase::PreCombatMain);
        for mana_value in [2, 4] {
            scenario
                .add_spell_to_hand(P0, "Divination", false)
                .with_mana_cost(ManaCost::generic(mana_value));
        }
        scenario
            .add_creature_from_oracle(P0, "Kozilek, the Great Distortion", 12, 12, KOZILEK)
            .id()
    };
    let mut scenario = GameScenario::new();
    let kozilek = board(&mut scenario);
    let runner = scenario.build();
    assert!(
        !can_activate_ability_now(runner.state(), P0, kozilek, 0),
        "there is no spell to counter"
    );

    let mut scenario = GameScenario::new();
    let kozilek = board(&mut scenario);
    let (mut runner, _) = with_a_four_drop_on_the_stack(scenario);
    assert!(can_activate_ability_now(runner.state(), P0, kozilek, 0));
    activate(&mut runner, kozilek, 0);
    assert_eq!(offered_x(&runner), [4]);
}

#[test]
fn gorilla_shaman_offers_the_mana_values_of_the_artifacts_it_can_pay_for() {
    let shaman_with = |lands: usize| {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        for mana_value in [1, 3, 6] {
            scenario
                .add_artifact_from_oracle(P1, "Ornament", "")
                .with_mana_cost(ManaCost::generic(mana_value));
        }
        for _ in 0..lands {
            scenario.add_basic_land(P0, ManaColor::Red);
        }
        let shaman = scenario
            .add_creature_from_oracle(P0, "Gorilla Shaman", 1, 1, GORILLA_SHAMAN)
            .id();
        (scenario.build(), shaman)
    };
    let (runner, shaman) = shaman_with(2);
    assert!(
        !can_activate_ability_now(runner.state(), P0, shaman, 0),
        "X = 1 costs three mana, and no artifact has mana value 0"
    );
    let (mut runner, shaman) = shaman_with(8);
    activate(&mut runner, shaman, 0);
    assert_eq!(
        offered_x(&runner),
        [1, 3],
        "2 has no target, 6 costs thirteen"
    );
}

#[test]
fn sorin_offers_the_mana_values_in_the_graveyard() {
    let sorin_with = |mana_values: &[u32]| {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        for &mana_value in mana_values {
            scenario
                .add_creature_to_graveyard(P0, "Hill Giant", 3, 3)
                .with_mana_cost(ManaCost::generic(mana_value));
        }
        let sorin = scenario
            .add_planeswalker_from_oracle(P0, "Sorin, Vengeful Bloodlord", "Sorin", 6, SORIN)
            .id();
        (scenario.build(), sorin)
    };
    let (runner, sorin) = sorin_with(&[7]);
    assert!(
        !can_activate_ability_now(runner.state(), P0, sorin, 1),
        "seven loyalty can't be paid"
    );
    let (mut runner, sorin) = sorin_with(&[3, 7]);
    activate(&mut runner, sorin, 1);
    assert_eq!(offered_x(&runner), [3]);
}

/// The Knights are Aryel's X, and she is tapped for the {T} herself.
#[test]
fn aryel_needs_as_many_other_knights_as_the_weakest_creature_has_power() {
    let aryel_with = |knights: usize| {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        scenario.add_creature(P1, "Hill Giant", 3, 3);
        for _ in 0..knights {
            scenario
                .add_creature(P0, "Knight of Malice", 3, 3)
                .with_subtypes(vec!["Knight"]);
        }
        scenario.with_mana_pool(
            P0,
            vec![ManaUnit::new(ManaType::Black, ObjectId(0), false, vec![])],
        );
        let aryel = scenario
            .add_creature_from_oracle(P0, "Aryel, Knight of Windgrace", 4, 4, ARYEL)
            .with_subtypes(vec!["Human", "Knight"])
            .id();
        (scenario.build(), aryel)
    };
    let (runner, aryel) = aryel_with(2);
    assert!(
        !can_activate_ability_now(runner.state(), P0, aryel, 1),
        "X = 2 reaches nothing, and there is no third Knight to tap"
    );
    let (mut runner, aryel) = aryel_with(3);
    assert!(can_activate_ability_now(runner.state(), P0, aryel, 1));
    activate(&mut runner, aryel, 1);
    assert_eq!(offered_x(&runner), [3]);
}

#[test]
fn resonance_technician_needs_as_many_artifacts_as_the_spell_has_mana_value() {
    for artifacts in [1, 2] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        for _ in 0..artifacts {
            scenario.add_artifact_from_oracle(P0, "Ornament", "");
        }
        let technician = scenario
            .add_creature_from_oracle(P0, "Resonance Technician", 4, 4, RESONANCE_TECHNICIAN)
            .id();
        let spell = scenario
            .add_spell_to_hand_from_oracle(P0, "Quick Study", true, "Draw two cards.")
            .with_mana_cost(ManaCost::generic(2))
            .id();
        let colorless = ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]);
        scenario.with_mana_pool(P0, vec![colorless; 2]);
        let mut runner = scenario.build();
        runner.cast(spell).commit();
        assert_eq!(
            can_activate_ability_now(runner.state(), P0, technician, 0),
            artifacts == 2,
            "{artifacts} artifacts for a spell of mana value 2"
        );
        if artifacts == 2 {
            activate(&mut runner, technician, 0);
            assert_eq!(offered_x(&runner), [2]);
        }
    }
}

#[test]
fn a_spell_that_counters_mana_value_x_needs_a_spell_on_the_stack() {
    let burst_in = |scenario: &mut GameScenario| {
        scenario.at_phase(Phase::PreCombatMain);
        for _ in 0..6 {
            scenario.add_basic_land(P0, ManaColor::Blue);
        }
        scenario
            .add_spell_to_hand_from_oracle(P0, "Spell Burst", true, SPELL_BURST)
            .with_mana_cost(ManaCost::Cost {
                shards: vec![
                    engine::types::mana::ManaCostShard::X,
                    engine::types::mana::ManaCostShard::Blue,
                ],
                generic: 0,
            })
            .id()
    };
    let mut scenario = GameScenario::new();
    let burst = burst_in(&mut scenario);
    let runner = scenario.build();
    assert!(!can_cast_object_now(runner.state(), P0, burst));

    let mut scenario = GameScenario::new();
    let burst = burst_in(&mut scenario);
    let (mut runner, giant) = with_a_four_drop_on_the_stack(scenario);
    assert!(can_cast_object_now(runner.state(), P0, burst));
    let outcome = runner.cast(burst).x(4).target_object(giant).resolve();
    assert_eq!(outcome.zone_of(giant), Zone::Graveyard);
}
