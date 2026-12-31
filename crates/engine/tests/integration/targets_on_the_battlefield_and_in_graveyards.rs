//! "Up to three other target creatures from the battlefield and/or creature cards from
//! graveyards": the targets can be of both kinds.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::parser::oracle::parse_oracle_text;
use engine::types::ability::{Effect, TargetFilter, TargetRef};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const ANGEL_OF_SERENITY: &str = "Flying\nWhen this creature enters, you may exile up to three other target creatures from the battlefield and/or creature cards from graveyards.\nWhen this creature leaves the battlefield, return the exiled cards to their owners' hands.";
const SAVIOR_OF_OLLENBOCK: &str = "Training\nWhenever this creature trains, exile up to one other target creature from the battlefield or creature card from a graveyard.\nWhen this creature leaves the battlefield, put the exiled cards onto the battlefield under their owners' control.";
const MURDER: &str = "Destroy target creature.";

/// Resolves the stack; the targets are chosen in the order given, then no more.
fn resolve(runner: &mut GameRunner, mut targets: Vec<ObjectId>, never: &[ObjectId]) {
    for _ in 0..30 {
        let action = match runner.state().waiting_for.clone() {
            WaitingFor::TriggerTargetSelection {
                target_slots,
                selection,
                ..
            } => {
                let legal = if selection.current_legal_targets.is_empty() {
                    &target_slots[selection.current_slot].legal_targets
                } else {
                    &selection.current_legal_targets
                };
                for id in &targets {
                    assert!(
                        legal.contains(&TargetRef::Object(*id)),
                        "{id:?} in {legal:?}"
                    );
                }
                for id in never {
                    assert!(
                        !legal.contains(&TargetRef::Object(*id)),
                        "{id:?} in {legal:?}"
                    );
                }
                let next = (!targets.is_empty()).then(|| targets.remove(0));
                GameAction::ChooseTarget {
                    target: next.map(TargetRef::Object),
                }
            }
            WaitingFor::OptionalEffectChoice { .. } => {
                GameAction::DecideOptionalEffect { accept: true }
            }
            _ if runner.state().stack.is_empty() => {
                assert!(targets.is_empty(), "the targets were never asked for");
                return;
            }
            _ => GameAction::PassPriority,
        };
        runner.act(action).unwrap();
    }
    panic!("the stack never empties");
}

#[test]
fn a_creature_and_two_creature_cards_are_exiled_and_come_back() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let giant = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let theirs = scenario
        .add_creature_to_graveyard(P1, "Goblin Piker", 2, 1)
        .id();
    let mine = scenario
        .add_creature_to_graveyard(P0, "Grizzly Bears", 2, 2)
        .id();
    let shock = scenario.add_spell_to_graveyard(P1, "Shock", true).id();
    let angel = scenario
        .add_creature_to_hand_from_oracle(P0, "Angel of Serenity", 5, 6, ANGEL_OF_SERENITY)
        .id();
    let murder = scenario
        .add_spell_to_hand_from_oracle(P0, "Murder", true, MURDER)
        .id();
    let mut runner = scenario.build();
    runner.cast(angel).commit();
    resolve(&mut runner, vec![giant, theirs, mine], &[angel, shock]);
    let zones =
        |runner: &GameRunner| [giant, theirs, mine].map(|id| runner.state().objects[&id].zone);
    assert_eq!(zones(&runner), [Zone::Exile; 3]);

    runner.cast(murder).target_object(angel).commit();
    resolve(&mut runner, vec![], &[]);
    assert_eq!(runner.state().objects[&angel].zone, Zone::Graveyard);
    assert_eq!(zones(&runner), [Zone::Hand; 3]);
}

/// The creature on the battlefield doesn't come from a graveyard.
#[test]
fn one_target_of_either_kind_has_no_common_origin() {
    let parsed = parse_oracle_text(
        SAVIOR_OF_OLLENBOCK,
        "Savior of Ollenbock",
        &["Training".to_string()],
        &["Creature".to_string()],
        &["Human".to_string(), "Soldier".to_string()],
    );
    let exile = parsed
        .triggers
        .iter()
        .filter_map(|trigger| trigger.execute.as_deref())
        .find_map(|execute| match execute.effect.as_ref() {
            Effect::ChangeZone {
                origin,
                destination: Zone::Exile,
                target,
                ..
            } => Some((*origin, target)),
            _ => None,
        });
    let Some((None, TargetFilter::Or { filters })) = exile else {
        panic!("an exile of either kind: {exile:?}");
    };
    assert_eq!(filters.len(), 2);
}
