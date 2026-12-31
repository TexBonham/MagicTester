//! CR 601.2d: "Distribute three +1/+1 counters among one, two, or three target creatures" and
//! "deals 3 damage divided as you choose among one, two, or three targets" on a planeswalker. The
//! player divides the amount as the loyalty ability is activated, as with any other ability; each
//! target gets its share, not the whole amount.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;

const AJANI: &str = "[+1]: Distribute three +1/+1 counters among one, two, or three target creatures you control.\n[+1]: Look at the top four cards of your library. You may reveal an Aura, creature, or planeswalker card from among them and put it into your hand. Put the rest on the bottom of your library in any order.\n[−8]: You gain 100 life.";
const RAL: &str = "[+1]: Draw a card.\n[−2]: Ral deals 3 damage divided as you choose among one, two, or three targets.\n[−7]: Draw seven cards. Ral deals 7 damage to each creature your opponents control.";
const SAMUT: &str = "[+1]: Up to one target creature gains double strike until end of turn.\n[−2]: Samut deals 2 damage divided as you choose among one or two targets.\n[−7]: Search your library for up to two creature and/or planeswalker cards, put them onto the battlefield, then shuffle.";

fn loyalty(runner: &GameRunner, walker: ObjectId) -> u32 {
    runner.state().objects[&walker]
        .loyalty(Reader::Outside)
        .unwrap_or(0)
}

fn activate(runner: &mut GameRunner, walker: ObjectId, index: usize, targets: Vec<TargetRef>) {
    runner
        .act(GameAction::ActivateAbility {
            source_id: walker,
            ability_index: index,
            payment_mode: CastPaymentMode::Auto,
        })
        .unwrap();
    assert!(
        matches!(
            runner.state().waiting_for,
            WaitingFor::TargetSelection { player: P0, .. }
        ),
        "{:?}",
        runner.state().waiting_for
    );
    runner.act(GameAction::SelectTargets { targets }).unwrap();
}

/// Divides as given; the walker's loyalty changes only afterwards.
fn divide(runner: &mut GameRunner, total: u32, distribution: Vec<(TargetRef, u32)>) {
    assert!(
        matches!(
            &runner.state().waiting_for,
            WaitingFor::DistributeAmong { player: P0, total: asked, .. } if *asked == total
        ),
        "the division is asked: {:?}",
        runner.state().waiting_for
    );
    runner
        .act(GameAction::DistributeAmong { distribution })
        .unwrap();
}

#[test]
fn three_counters_are_shared_out_in_all() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let ajani = scenario
        .add_planeswalker_from_oracle(P0, "Ajani, Mentor of Heroes", "Ajani", 4, AJANI)
        .id();
    let [first, second, third] =
        ["Bear", "Elk", "Ox"].map(|name| scenario.add_creature(P0, name, 2, 2).id());
    let mut runner = scenario.build();
    let object = TargetRef::Object;

    activate(&mut runner, ajani, 0, vec![object(first), object(second)]);
    divide(
        &mut runner,
        3,
        vec![(object(first), 2), (object(second), 1)],
    );
    assert_eq!(loyalty(&runner, ajani), 5);
    runner.advance_until_stack_empty();
    let counters = [first, second, third].map(|id| {
        runner.state().objects[&id]
            .counters(Reader::Outside)
            .get(&CounterType::Plus1Plus1)
            .copied()
            .unwrap_or(0)
    });
    assert_eq!(counters, [2, 1, 0]);
}

#[test]
fn divided_damage_is_the_printed_amount_in_all() {
    for (name, subtype, text, total, shares) in [
        ("Ral, Caller of Storms", "Ral", RAL, 3, [2, 1]),
        ("Samut, the Tested", "Samut", SAMUT, 2, [1, 1]),
    ] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let walker = scenario
            .add_planeswalker_from_oracle(P0, name, subtype, 4, text)
            .id();
        let wall = scenario.add_creature(P1, "Wall", 0, 8).id();
        let mut runner = scenario.build();

        activate(
            &mut runner,
            walker,
            1,
            vec![TargetRef::Object(wall), TargetRef::Player(P1)],
        );
        divide(
            &mut runner,
            total,
            vec![
                (TargetRef::Object(wall), shares[0]),
                (TargetRef::Player(P1), shares[1]),
            ],
        );
        assert_eq!(loyalty(&runner, walker), 2, "{name}");
        runner.advance_until_stack_empty();
        assert_eq!(
            runner.state().objects[&wall].damage_marked(Reader::Outside),
            shares[0],
            "{name}"
        );
        assert_eq!(runner.life(P1), 20 - shares[1] as i32, "{name}");
    }
}

/// With one target there is nothing to divide: it gets everything.
#[test]
fn a_single_target_gets_everything() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let samut = scenario
        .add_planeswalker_from_oracle(P0, "Samut, the Tested", "Samut", 4, SAMUT)
        .id();
    let mut runner = scenario.build();
    activate(&mut runner, samut, 1, vec![TargetRef::Player(P1)]);
    if matches!(
        runner.state().waiting_for,
        WaitingFor::DistributeAmong { .. }
    ) {
        divide(&mut runner, 2, vec![(TargetRef::Player(P1), 2)]);
    }
    runner.advance_until_stack_empty();
    assert_eq!(runner.life(P1), 18);
    assert_eq!(loyalty(&runner, samut), 2);
}
