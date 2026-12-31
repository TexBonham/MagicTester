//! "Prevent all damage that black and/or red sources would deal to creatures you control": the
//! shield asks for the source and for the recipient.

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const SURGE_OF_SALVATION: &str = "You and permanents you control gain hexproof until end of turn. Prevent all damage that black and/or red sources would deal to creatures you control this turn.";
const LUMINESCE: &str =
    "Prevent all damage that black sources and red sources would deal this turn.";
const PYROCLASM: &str = "Pyroclasm deals 2 damage to each creature.";
const ZEALOT_IL_VEC: &str = "Shadow\nWhenever this creature attacks and isn't blocked, you may have it deal 1 damage to target creature. If you do, prevent all combat damage this creature would deal this turn.";

/// Player 0 casts the shield, then a storm of the color given deals 2 damage to each creature.
/// Which of player 0's Bear and player 1's Piker are still there?
fn after_a_storm(shield: (&str, &str), storm: ManaColor) -> [bool; 2] {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let piker = scenario.add_creature(P1, "Goblin Piker", 2, 1).id();
    let shield = scenario
        .add_spell_to_hand_from_oracle(P0, shield.0, true, shield.1)
        .id();
    let storm = scenario
        .add_spell_to_hand_from_oracle(P0, "Pyroclasm", false, PYROCLASM)
        .with_color(vec![storm])
        .id();
    let mut runner = scenario.build();
    runner.cast(shield).resolve();
    runner.cast(storm).resolve();
    [bear, piker].map(|id| runner.state().objects[&id].zone == Zone::Battlefield)
}

#[test]
fn only_my_creatures_are_kept_and_only_from_the_two_colors() {
    let surge = ("Surge of Salvation", SURGE_OF_SALVATION);
    assert_eq!(after_a_storm(surge, ManaColor::Red), [true, false]);
    assert_eq!(after_a_storm(surge, ManaColor::Black), [true, false]);
    assert_eq!(after_a_storm(surge, ManaColor::Green), [false, false]);
}

#[test]
fn without_recipients_the_two_colors_harm_nobody() {
    let luminesce = ("Luminesce", LUMINESCE);
    assert_eq!(after_a_storm(luminesce, ManaColor::Red), [true, true]);
    assert_eq!(after_a_storm(luminesce, ManaColor::Green), [false, false]);
}

/// Attacks unblocked; a trigger on the way is aimed at the Goblin.
fn attack(runner: &mut GameRunner, attackers: &[ObjectId], goblin: ObjectId) {
    for _ in 0..40 {
        let action = match runner.state().waiting_for.clone() {
            WaitingFor::DeclareAttackers { .. } if runner.state().active_player == P0 => {
                GameAction::DeclareAttackers {
                    attacks: attackers
                        .iter()
                        .map(|id| (*id, AttackTarget::Player(P1)))
                        .collect(),
                    bands: vec![],
                }
            }
            WaitingFor::DeclareBlockers { .. } => GameAction::DeclareBlockers {
                assignments: vec![],
            },
            WaitingFor::OptionalEffectChoice { .. } => {
                GameAction::DecideOptionalEffect { accept: true }
            }
            WaitingFor::TriggerTargetSelection { .. } => GameAction::ChooseTarget {
                target: Some(TargetRef::Object(goblin)),
            },
            _ if runner.state().phase == Phase::PostCombatMain => return,
            _ => GameAction::PassPriority,
        };
        runner.act(action).unwrap();
    }
    panic!("combat never ends: {:?}", runner.state().waiting_for);
}

/// "This creature would deal": the others' combat damage arrives.
#[test]
fn a_creature_that_deals_no_combat_damage_doesnt_stop_the_others() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let zealot = scenario
        .add_creature_from_oracle(P0, "Zealot il-Vec", 1, 1, ZEALOT_IL_VEC)
        .id();
    let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let goblin = scenario.add_creature(P1, "Raging Goblin", 1, 1).id();
    let mut runner = scenario.build();
    let life = runner.life(P1);
    attack(&mut runner, &[zealot, bear], goblin);
    assert_eq!(runner.state().objects[&goblin].zone, Zone::Graveyard);
    assert_eq!(runner.life(P1), life - 2);
}
