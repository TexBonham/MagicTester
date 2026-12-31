//! CR 508.3e: "Whenever a player attacks you with one or more creatures" asks who is attacked, and
//! "that many" counts the creatures that attack you (Struggle for Project Purity).

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::ChosenAttribute;
use engine::types::game_state::WaitingFor;
use engine::types::phase::Phase;
use engine::types::player::{PlayerCounterKind, PlayerId};

const STRUGGLE_FOR_PROJECT_PURITY: &str = "As this enchantment enters, choose Brotherhood or Enclave.\n• Brotherhood — At the beginning of your upkeep, each opponent draws a card. You draw a card for each card drawn this way.\n• Enclave — Whenever a player attacks you with one or more creatures, that player gets twice that many rad counters.";
const P2: PlayerId = PlayerId(2);

fn rad(runner: &GameRunner, player: PlayerId) -> u32 {
    runner.state().players[usize::from(player.0)].player_counter(&PlayerCounterKind::Rad)
}

/// P0 has the enchantment with Enclave chosen. `attacker` attacks once with a creature for each
/// entry of `attacked`. Returns the rad counters of the three players.
fn rad_after_an_attack(attacker: PlayerId, attacked: &[PlayerId]) -> [u32; 3] {
    let mut scenario = GameScenario::new_n_player(3, 42);
    scenario.at_phase(Phase::PreCombatMain);
    let purity = scenario
        .add_enchantment_from_oracle(
            P0,
            "Struggle for Project Purity",
            STRUGGLE_FOR_PROJECT_PURITY,
        )
        .id();
    let attacks: Vec<_> = attacked
        .iter()
        .map(|player| {
            let creature = scenario.add_creature(attacker, "Grizzly Bears", 2, 2).id();
            (creature, AttackTarget::Player(*player))
        })
        .collect();
    let mut runner = scenario.build();
    let state = runner.state_mut();
    state
        .objects
        .get_mut(&purity)
        .unwrap()
        .chosen_attributes
        .push(ChosenAttribute::Label("Enclave".to_string()));
    state.active_player = attacker;
    state.priority_player = attacker;
    state.waiting_for = WaitingFor::Priority { player: attacker };
    runner.advance_to_combat();
    runner.declare_attackers(&attacks).expect("they attack");
    runner.advance_until_stack_empty();
    [P0, P1, P2].map(|player| rad(&runner, player))
}

#[test]
fn enclave_counts_the_creatures_that_attack_you() {
    assert_eq!(rad_after_an_attack(P1, &[P0]), [0, 2, 0]);
    assert_eq!(rad_after_an_attack(P1, &[P0, P0]), [0, 4, 0]);
    assert_eq!(rad_after_an_attack(P1, &[P0, P2, P0]), [0, 4, 0]);
    assert_eq!(rad_after_an_attack(P2, &[P1, P0]), [0, 0, 2]);
}

#[test]
fn enclave_ignores_attacks_on_other_players() {
    assert_eq!(rad_after_an_attack(P0, &[P1, P2]), [0, 0, 0]);
    assert_eq!(rad_after_an_attack(P1, &[P2, P2]), [0, 0, 0]);
}
