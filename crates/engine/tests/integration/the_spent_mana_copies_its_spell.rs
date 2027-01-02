//! CR 106.6 + CR 603.2: "When that mana is spent to cast an instant or sorcery spell, copy that
//! spell and you may choose new targets for the copy." The card is still in the hand as the mana is
//! spent; the spell that is copied is what it becomes on the stack.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, ManaChoice, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard, ManaType};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const PRIMAL_WELLSPRING: &str = "{T}: Add one mana of any color. When that mana is spent to cast an instant or sorcery spell, copy that spell and you may choose new targets for the copy.";
const PYROMANCERS_GOGGLES: &str = "{T}: Add {R}. When that mana is spent to cast a red instant or sorcery spell, copy that spell and you may choose new targets for the copy.";
const RAISE_THE_ALARM: &str = "Create two 1/1 white Soldier creature tokens.";
const SHOCK: &str = "Shock deals 2 damage to any target.";
const CANCEL: &str = "Counter target spell.";

fn one(shard: ManaCostShard) -> ManaCost {
    ManaCost::Cost {
        shards: vec![shard],
        generic: 0,
    }
}

fn tap_for(runner: &mut GameRunner, source: ObjectId, color: ManaType) {
    runner
        .act(GameAction::ActivateAbility {
            source_id: source,
            ability_index: 0,
            payment_mode: CastPaymentMode::Auto,
        })
        .unwrap();
    if matches!(
        runner.state().waiting_for,
        WaitingFor::ChooseManaColor { .. }
    ) {
        runner
            .act(GameAction::ChooseManaColor {
                choice: ManaChoice::SingleColor(color),
                count: 1,
            })
            .unwrap();
    }
}

/// Passes priority until the stack is empty; a copy keeps its targets.
fn settle(runner: &mut GameRunner) {
    for _ in 0..30 {
        let action = match &runner.state().waiting_for {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return,
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::CopyRetarget { .. } => GameAction::KeepAllCopyTargets,
            other => panic!("unexpected prompt {other:?}"),
        };
        runner.act(action).unwrap();
    }
    panic!("the stack never emptied");
}

fn shock_from_the_goggles() -> (GameScenario, ObjectId, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let goggles = scenario
        .add_artifact_from_oracle(P0, "Pyromancer's Goggles", PYROMANCERS_GOGGLES)
        .id();
    let shock = scenario
        .add_spell_to_hand_from_oracle(P0, "Shock", true, SHOCK)
        .with_mana_cost(one(ManaCostShard::Red))
        .with_color(vec![ManaColor::Red])
        .id();
    (scenario, goggles, shock)
}

#[test]
fn an_instant_cast_with_the_wellspring_is_copied() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let land = scenario
        .add_land_from_oracle(P0, "Primal Wellspring", PRIMAL_WELLSPRING)
        .id();
    let alarm = scenario
        .add_spell_to_hand_from_oracle(P0, "Raise the Alarm", true, RAISE_THE_ALARM)
        .with_mana_cost(one(ManaCostShard::White))
        .id();
    let mut runner = scenario.build();
    tap_for(&mut runner, land, ManaType::White);
    runner.cast(alarm).commit();
    settle(&mut runner);
    let state = runner.state();
    let soldiers = state
        .battlefield
        .iter()
        .filter(|id| state.objects[id].name == "Soldier")
        .count();
    assert_eq!(soldiers, 4, "two from the spell, two from its copy");
}

#[test]
fn a_red_instant_cast_with_the_goggles_is_copied() {
    let (scenario, goggles, shock) = shock_from_the_goggles();
    let mut runner = scenario.build();
    tap_for(&mut runner, goggles, ManaType::Red);
    runner.cast(shock).target_player(P1).commit();
    settle(&mut runner);
    assert_eq!(runner.life(P1), 16);
}

/// "A copy is created even if the spell cast with the red mana produced by Pyromancer's Goggles has
/// been countered" (its ruling).
#[test]
fn a_countered_spell_is_still_copied() {
    let (mut scenario, goggles, shock) = shock_from_the_goggles();
    let counter = scenario
        .add_spell_to_hand_from_oracle(P1, "Cancel", true, CANCEL)
        .id();
    let mut runner = scenario.build();
    tap_for(&mut runner, goggles, ManaType::Red);
    runner.cast(shock).target_player(P1).commit();
    assert_eq!(runner.state().stack.len(), 2, "the spell and the trigger");
    runner.act(GameAction::PassPriority).unwrap();
    runner.cast(counter).target_object(shock).commit();
    runner.pass_both_players();
    assert_eq!(runner.state().objects[&shock].zone, Zone::Graveyard);
    assert_eq!(runner.life(P1), 20);
    settle(&mut runner);
    assert_eq!(runner.life(P1), 18, "only the copy deals its damage");
}

#[test]
fn a_spell_of_another_color_is_not_copied_by_the_goggles() {
    let (mut scenario, goggles, _) = shock_from_the_goggles();
    let alarm = scenario
        .add_spell_to_hand_from_oracle(P0, "Raise the Alarm", true, RAISE_THE_ALARM)
        .with_mana_cost(ManaCost::generic(1))
        .with_color(vec![ManaColor::White])
        .id();
    let mut runner = scenario.build();
    tap_for(&mut runner, goggles, ManaType::Red);
    runner.cast(alarm).commit();
    assert_eq!(runner.state().stack.len(), 1);
}
