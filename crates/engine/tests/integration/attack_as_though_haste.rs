//! "Can attack as though it had haste" lets a creature attack in the turn it came; it has no haste,
//! so its {T} abilities still wait. "Can attack your opponents and planeswalkers your opponents
//! control as though ..." says whom (ruling on Frenzied Saddlebrute).

use engine::ai_support::legal_actions;
use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

use crate::support::deck_play::{cast, Answers};

const P2: PlayerId = PlayerId(2);
const INSTILL_ENERGY: &str = "Enchant creature\nEnchanted creature can attack as though it had haste.\n{0}: Untap enchanted creature. Activate only during your turn and only once each turn.";
const HASTY_AURA: &str = "Enchant creature\nEnchanted creature has haste.";
const PINGER: &str = "{T}: This creature deals 1 damage to any target.";
const SADDLEBRUTE: &str = "Haste\nAll creatures can attack your opponents and planeswalkers your opponents control as though those creatures had haste.";
const CHAOS_LORD: &str = "First strike\nAt the beginning of your upkeep, target opponent gains control of this creature if the number of permanents is even.\nThis creature can attack as though it had haste unless it entered this turn.";

/// The creatures that the player whose turn it is may attack with.
fn may_attack(runner: &GameRunner) -> Vec<ObjectId> {
    let mut trial = GameRunner::from_state(runner.state().clone());
    trial.advance_to_combat();
    match &trial.state().waiting_for {
        WaitingFor::DeclareAttackers {
            valid_attacker_ids, ..
        } if trial.state().turn_number == runner.state().turn_number => valid_attacker_ids.clone(),
        _ => vec![],
    }
}

/// Whether this one attack can be declared.
fn can_attack(runner: &GameRunner, attacker: ObjectId, defender: AttackTarget) -> bool {
    let mut trial = GameRunner::from_state(runner.state().clone());
    trial.advance_to_combat();
    matches!(
        trial.state().waiting_for,
        WaitingFor::DeclareAttackers { .. }
    ) && trial.declare_attackers(&[(attacker, defender)]).is_ok()
}

fn can_activate(runner: &GameRunner, source: ObjectId) -> bool {
    legal_actions(runner.state()).iter().any(|action| {
        matches!(action, GameAction::ActivateAbility { source_id, .. } if *source_id == source)
    })
}

fn give_turn(runner: &mut GameRunner, player: PlayerId) {
    let state = runner.state_mut();
    state.active_player = player;
    state.priority_player = player;
    state.waiting_for = WaitingFor::Priority { player };
}

#[test]
fn instill_energy_lets_a_new_creature_attack_but_not_tap() {
    for (name, text, taps) in [
        ("Instill Energy", INSTILL_ENERGY, false),
        ("Hasty Aura", HASTY_AURA, true),
    ] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let sorcerer = scenario
            .add_creature_from_oracle(P0, "Prodigal Sorcerer", 1, 1, PINGER)
            .with_summoning_sickness()
            .id();
        let other = scenario
            .add_creature(P0, "Grizzly Bears", 2, 2)
            .with_summoning_sickness()
            .id();
        let aura = scenario
            .add_enchantment_to_hand_from_oracle(P0, name, "")
            .with_subtypes(vec!["Aura"])
            .from_oracle_text_with_keywords(&["Enchant"], text)
            .with_mana_cost(ManaCost::zero())
            .id();
        let mut runner = scenario.build();
        assert_eq!(may_attack(&runner), []);
        cast(&mut runner, aura, &mut Answers::targeting(&[sorcerer]));
        assert_eq!(may_attack(&runner), [sorcerer], "{name}");
        assert!(can_attack(&runner, sorcerer, AttackTarget::Player(P1)));
        assert!(!can_attack(&runner, other, AttackTarget::Player(P1)));
        assert_eq!(can_activate(&runner, sorcerer), taps, "{name}");
    }
}

#[test]
fn frenzied_saddlebrute_sends_new_creatures_at_its_controllers_opponents() {
    for present in [true, false] {
        let mut scenario = GameScenario::new_n_player(3, 42);
        scenario.at_phase(Phase::PreCombatMain);
        if present {
            scenario.add_creature_from_oracle(P0, "Frenzied Saddlebrute", 5, 4, SADDLEBRUTE);
        }
        let new_bear = |scenario: &mut GameScenario, player| {
            scenario
                .add_creature(player, "Grizzly Bears", 2, 2)
                .with_summoning_sickness()
                .id()
        };
        let mine = new_bear(&mut scenario, P0);
        let theirs = new_bear(&mut scenario, P1);
        let old = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
        let [my_jace, their_jace] = [P0, P2].map(|player| {
            scenario
                .add_planeswalker_from_oracle(
                    player,
                    "Jace Beleren",
                    "Jace",
                    3,
                    "[+2]: Each player draws a card.",
                )
                .id()
        });
        let mut runner = scenario.build();
        assert_eq!(can_attack(&runner, mine, AttackTarget::Player(P1)), present);

        give_turn(&mut runner, P1);
        for (defender, opponent) in [
            (AttackTarget::Player(P2), true),
            (AttackTarget::Planeswalker(their_jace), true),
            (AttackTarget::Player(P0), false),
            (AttackTarget::Planeswalker(my_jace), false),
        ] {
            assert_eq!(
                can_attack(&runner, theirs, defender),
                present && opponent,
                "{defender:?}"
            );
            assert!(can_attack(&runner, old, defender));
        }
    }
}

/// Chaos Lord changes sides in an upkeep and may attack then, but not in the turn it came.
#[test]
fn chaos_lord_waits_only_in_the_turn_it_entered() {
    for new in [true, false] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let lord = scenario
            .add_creature_from_oracle(P0, "Chaos Lord", 7, 7, CHAOS_LORD)
            .with_summoning_sickness()
            .id();
        let mut runner = scenario.build();
        let turn = runner.state().turn_number;
        let entered = if new { turn } else { turn - 1 };
        let state = runner.state_mut();
        state
            .objects
            .get_mut(&lord)
            .unwrap()
            .entered_battlefield_turn = Some(entered);
        assert_eq!(may_attack(&runner).is_empty(), new);
    }
}
