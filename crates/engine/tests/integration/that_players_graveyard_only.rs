//! "That player's graveyard" is the graveyard of the player the text named before: the one dealt
//! combat damage, or the declared opponent (CR 400.3: a graveyard holds only its owner's cards).

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const INK_EYES: &str = "Ninjutsu {3}{B}{B} ({3}{B}{B}, Return an unblocked attacker you control to hand: Put this card onto the battlefield from your hand tapped and attacking.)\nWhenever Ink-Eyes deals combat damage to a player, you may put target creature card from that player's graveyard onto the battlefield under your control.\n{1}{B}: Regenerate Ink-Eyes.";
const SKULLSNATCHER: &str = "Ninjutsu {B} ({B}, Return an unblocked attacker you control to hand: Put this card onto the battlefield from your hand tapped and attacking.)\nWhenever this creature deals combat damage to a player, exile up to two target cards from that player's graveyard.";
const FIRE_NATION_SALVAGERS: &str = "Menace\nWhen this creature enters, put a +1/+1 counter on target creature or Vehicle you control.\nWhenever one or more creatures you control with counters on them deal combat damage to a player, put target creature or Vehicle card from that player's graveyard onto the battlefield under your control.";
const GRASPING_TENTACLES: &str = "Target opponent mills eight cards. You may put an artifact card from that player's graveyard onto the battlefield under your control.";

const P2: PlayerId = PlayerId(2);

/// Three players, each with two creature cards in the graveyard.
fn table() -> (GameScenario, [[ObjectId; 2]; 3]) {
    let mut scenario = GameScenario::new_n_player(3, 42);
    scenario.at_phase(Phase::PreCombatMain);
    let graveyards = [P0, P1, P2].map(|player| {
        ["Woodland Changeling", "Centaur Courser"]
            .map(|name| scenario.add_creature_to_graveyard(player, name, 2, 2).id())
    });
    (scenario, graveyards)
}

/// Player 0 attacks player 1 with this creature alone, up to the prompt for the trigger's targets.
fn offered_after_damage(runner: &mut GameRunner, attacker: ObjectId) -> Vec<TargetRef> {
    for _ in 0..40 {
        let action = match &runner.state().waiting_for {
            WaitingFor::TriggerTargetSelection {
                target_slots,
                selection,
                ..
            } => return target_slots[selection.current_slot].legal_targets.clone(),
            WaitingFor::DeclareAttackers { .. } => GameAction::DeclareAttackers {
                attacks: vec![(attacker, AttackTarget::Player(P1))],
                bands: vec![],
            },
            WaitingFor::DeclareBlockers { .. } => GameAction::DeclareBlockers {
                assignments: vec![],
            },
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            other => panic!("unexpected prompt {other:?}"),
        };
        runner.act(action).expect("combat goes on");
    }
    panic!("the trigger never asks for a target");
}

fn cards(ids: &[ObjectId]) -> Vec<TargetRef> {
    ids.iter().copied().map(TargetRef::Object).collect()
}

fn settle(runner: &mut GameRunner) {
    for _ in 0..20 {
        let action = match &runner.state().waiting_for {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return,
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::OptionalEffectChoice { .. } => {
                GameAction::DecideOptionalEffect { accept: true }
            }
            other => panic!("unexpected prompt {other:?}"),
        };
        runner.act(action).expect("the trigger resolves");
    }
}

#[test]
fn a_creature_is_taken_from_the_damaged_players_graveyard() {
    let (mut scenario, graveyards) = table();
    let ink_eyes = scenario
        .add_creature_from_oracle(P0, "Ink-Eyes, Servant of Oni", 5, 4, INK_EYES)
        .id();
    let mut runner = scenario.build();
    let offered = offered_after_damage(&mut runner, ink_eyes);
    assert_eq!(offered, cards(&graveyards[1]));
    runner
        .act(GameAction::ChooseTarget {
            target: Some(TargetRef::Object(graveyards[1][0])),
        })
        .unwrap();
    settle(&mut runner);
    let taken = &runner.state().objects[&graveyards[1][0]];
    assert_eq!((taken.zone, taken.controller), (Zone::Battlefield, P0));
}

#[test]
fn up_to_two_cards_are_exiled_from_that_graveyard_alone() {
    let (mut scenario, graveyards) = table();
    let skullsnatcher = scenario
        .add_creature_from_oracle(P0, "Skullsnatcher", 2, 1, SKULLSNATCHER)
        .id();
    let mut runner = scenario.build();
    let offered = offered_after_damage(&mut runner, skullsnatcher);
    assert_eq!(offered, cards(&graveyards[1]));
}

/// The trigger of a group, and a list of two kinds of card.
#[test]
fn a_creature_or_vehicle_is_taken_from_that_graveyard_alone() {
    let (mut scenario, graveyards) = table();
    let salvagers = scenario
        .add_creature_from_oracle(P0, "Fire Nation Salvagers", 4, 4, FIRE_NATION_SALVAGERS)
        .id();
    scenario.with_counter(salvagers, CounterType::Plus1Plus1, 1);
    let mut runner = scenario.build();
    let offered = offered_after_damage(&mut runner, salvagers);
    assert_eq!(offered, cards(&graveyards[1]));
}

#[test]
fn an_artifact_is_taken_from_the_declared_opponents_graveyard() {
    let mut scenario = GameScenario::new_n_player(3, 42);
    scenario.at_phase(Phase::PreCombatMain);
    let artifacts = [P0, P1, P2].map(|player| {
        ["Ornithopter", "Rod of Ruin"]
            .map(|name| scenario.add_artifact_to_graveyard(player, name).id())
    });
    scenario.with_library_top(P2, &["Plains"; 9]);
    let tentacles = scenario
        .add_spell_to_hand_from_oracle(P0, "Grasping Tentacles", false, GRASPING_TENTACLES)
        .id();
    let mut runner = scenario.build();
    runner.cast(tentacles).target_player(P2).commit();
    for _ in 0..8 {
        let action = match &runner.state().waiting_for {
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::OptionalEffectChoice { .. } => {
                GameAction::DecideOptionalEffect { accept: true }
            }
            _ => break,
        };
        runner.act(action).unwrap();
    }
    let WaitingFor::EffectZoneChoice { cards, .. } = &runner.state().waiting_for else {
        panic!("the artifact is chosen: {:?}", runner.state().waiting_for);
    };
    let mut offered = cards.clone();
    offered.sort_unstable();
    assert_eq!(offered, artifacts[2]);
    runner
        .act(GameAction::SelectCards {
            cards: vec![artifacts[2][1]],
        })
        .unwrap();
    let taken = &runner.state().objects[&artifacts[2][1]];
    assert_eq!((taken.zone, taken.controller), (Zone::Battlefield, P0));
}
