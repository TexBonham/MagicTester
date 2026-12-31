//! CR 508.3e + CR 603.2c: "Whenever one / two or more creatures you control attack a player"
//! triggers once for each attacked player, and each player's attackers are counted alone (Horn
//! of the Mark, Meriadoc Brandybuck, Gornog). Creatures that attack a planeswalker don't count.

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::PlayerId;

const P2: PlayerId = PlayerId(2);

const HORN_OF_THE_MARK: &str = "Whenever two or more creatures you control attack a player, look at the top five cards of your library. You may reveal a creature card from among them and put it into your hand. Put the rest on the bottom of your library in a random order.";
const MERIADOC: &str = "Whenever one or more Halflings you control attack a player, create a Food token. (It's an artifact with \"{2}, {T}, Sacrifice this token: You gain 3 life.\")";
const GORNOG: &str = "Haste\nCowards can't block Warriors.\nWhenever one or more Warriors you control attack a player, target creature that player controls becomes a Coward.\nAttacking Warriors you control get +X/+0, where X is the number of Cowards your opponents control.";

fn table(players: u8) -> GameScenario {
    let mut scenario = GameScenario::new_n_player(players, 42);
    scenario.at_phase(Phase::PreCombatMain);
    scenario
}

/// P0 attacks with one creature of `subtype` for each entry of `attacks`.
fn attack(
    mut scenario: GameScenario,
    subtype: &str,
    attacks: &[AttackTarget],
) -> (GameRunner, Vec<ObjectId>) {
    let attackers: Vec<ObjectId> = attacks
        .iter()
        .map(|_| {
            scenario
                .add_creature(P0, "Test Attacker", 2, 2)
                .with_subtypes(vec![subtype])
                .id()
        })
        .collect();
    let mut runner = scenario.build();
    runner.advance_to_combat();
    let declared: Vec<_> = attackers
        .iter()
        .copied()
        .zip(attacks.iter().copied())
        .collect();
    runner.declare_attackers(&declared).expect("the attack");
    (runner, attackers)
}

/// The triggered abilities that came of the attack, on the stack or waiting to be ordered.
fn triggers(runner: &GameRunner) -> usize {
    match &runner.state().waiting_for {
        WaitingFor::OrderTriggers { triggers, .. } => triggers.len(),
        _ => runner.state().stack.len(),
    }
}

#[test]
fn horn_of_the_mark_counts_each_players_attackers_alone() {
    let [b, c] = [P1, P2].map(AttackTarget::Player);
    for (attacks, expected) in [
        (vec![b, b, c, c], 2),
        (vec![b, b, b, c], 1),
        (vec![b, c], 0),
        (vec![b], 0),
    ] {
        let mut scenario = table(3);
        scenario.add_artifact_from_oracle(P0, "Horn of the Mark", HORN_OF_THE_MARK);
        let (runner, _) = attack(scenario, "Bear", &attacks);
        assert_eq!(triggers(&runner), expected, "{attacks:?}");
    }
}

/// Ruling: "Creatures you control that attack planeswalkers that player controls [...] won't
/// count toward Horn of the Mark's trigger condition."
#[test]
fn horn_of_the_mark_ignores_an_attacked_planeswalker() {
    for (at_the_planeswalker, expected) in [(true, 0), (false, 1)] {
        let mut scenario = table(2);
        scenario.add_artifact_from_oracle(P0, "Horn of the Mark", HORN_OF_THE_MARK);
        let walker = scenario
            .add_planeswalker_from_oracle(
                P1,
                "Test Planeswalker",
                "Jace",
                4,
                "[+1]: You gain 1 life.",
            )
            .id();
        let second = if at_the_planeswalker {
            AttackTarget::Planeswalker(walker)
        } else {
            AttackTarget::Player(P1)
        };
        let (runner, _) = attack(scenario, "Bear", &[AttackTarget::Player(P1), second]);
        assert_eq!(triggers(&runner), expected);
    }
}

#[test]
fn meriadoc_makes_a_food_for_each_attacked_player() {
    let [b, c] = [P1, P2].map(AttackTarget::Player);
    for (attacks, subtype, expected) in [
        (vec![b, c], "Halfling", 2),
        (vec![b, b], "Halfling", 1),
        (vec![b, b, c], "Halfling", 2),
        (vec![b, c], "Bear", 0),
    ] {
        let mut scenario = table(3);
        scenario.add_creature_from_oracle(P0, "Meriadoc Brandybuck", 2, 1, MERIADOC);
        let (mut runner, _) = attack(scenario, subtype, &attacks);
        runner.advance_until_stack_empty();
        let state = runner.state();
        let foods = state
            .battlefield
            .iter()
            .filter(|id| state.objects[*id].name == "Food")
            .count();
        assert_eq!(foods, expected, "{subtype}: {attacks:?}");
    }
}

#[test]
fn gornog_makes_a_coward_of_each_attacked_player() {
    let mut scenario = table(3);
    scenario.add_creature_from_oracle(P0, "Gornog, the Red Reaper", 2, 3, GORNOG);
    let theirs = [P1, P2].map(|player| scenario.add_creature(player, "Hill Giant", 3, 3).id());
    let (mut runner, _) = attack(scenario, "Warrior", &[P1, P2].map(AttackTarget::Player));
    for _ in 0..4 {
        if matches!(
            runner.state().waiting_for,
            WaitingFor::TriggerTargetSelection { .. }
        ) {
            runner.choose_first_legal_target().expect("a target");
        }
        runner.advance_until_stack_empty();
    }
    for giant in theirs {
        assert_eq!(
            runner.state().objects[&giant].card_types.subtypes,
            ["Coward"]
        );
    }
}
