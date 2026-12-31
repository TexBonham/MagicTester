//! "Whenever one or more creatures you control deal combat damage to a player, … that player
//! controls", "at the beginning of each player's upkeep, … the number of cards in their hand":
//! the player of the event. Nobody is asked for a player, and none becomes a target.

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::events::GameEvent;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

const P2: PlayerId = PlayerId(2);
const NATURES_WILL: &str = "Whenever one or more creatures you control deal combat damage to a player, tap all lands that player controls and untap all lands you control.";
const ALELA: &str = "Flying\nWhenever you cast your first spell during each opponent's turn, create a 1/1 black Faerie Rogue creature token with flying.\nWhenever one or more Faeries you control deal combat damage to a player, goad target creature that player controls.";
const DREAMBORN_MUSE: &str = "At the beginning of each player's upkeep, that player mills X cards, where X is the number of cards in their hand.";
const IRON_MAIDEN: &str = "At the beginning of each opponent's upkeep, this artifact deals X damage to that player, where X is the number of cards in their hand minus 4.";
const MINDBREAKER: &str = "Whenever this creature attacks, defending player mills half their library, rounded up.\nUnearth {1}{U}{U}{U} ({1}{U}{U}{U}: Return this card from your graveyard to the battlefield. It gains haste. Exile it at the beginning of the next end step or if it would leave the battlefield. Unearth only as a sorcery.)";
const NOETIC_SCALES: &str = "At the beginning of each player's upkeep, return to its owner's hand each creature that player controls with power greater than the number of cards in their hand.";
const SATYR_FIREDANCER: &str = "Whenever an instant or sorcery spell you control deals damage to an opponent, this creature deals that much damage to target creature that player controls.";
const SUDDEN_IMPACT: &str = "Sudden Impact deals damage to target player equal to the number of cards in that player's hand.";
const LAVA_SPIKE: &str = "Lava Spike deals 3 damage to target player or planeswalker.";

fn libraries(scenario: &mut GameScenario, players: &[PlayerId], cards: usize) {
    for &player in players {
        scenario.with_library_top(player, &vec!["Plains"; cards]);
    }
}

/// The attack of `attacker` on P1 goes through; the trigger is on the stack or has resolved.
fn hit(runner: &mut GameRunner, attacker: ObjectId) -> Vec<GameEvent> {
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(attacker, AttackTarget::Player(P1))])
        .unwrap();
    let mut events = Vec::new();
    for _ in 0..20 {
        match runner.state().waiting_for {
            WaitingFor::Priority { .. } if runner.state().phase == Phase::PostCombatMain => break,
            WaitingFor::Priority { .. } => {
                events.extend(runner.act(GameAction::PassPriority).unwrap().events);
            }
            WaitingFor::DeclareBlockers { .. } => {
                events.extend(runner.declare_blockers(&[]).unwrap().events);
            }
            _ => break,
        }
    }
    events
}

fn player_was_targeted(events: &[GameEvent]) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            GameEvent::BecomesTarget {
                target: TargetRef::Player(_),
                ..
            }
        )
    })
}

#[test]
fn natures_will_taps_the_lands_of_the_damaged_player_without_a_question() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::BeginCombat);
    libraries(&mut scenario, &[P0, P1], 4);
    scenario.add_enchantment_from_oracle(P0, "Nature's Will", NATURES_WILL);
    let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let mine = scenario.add_basic_land(P0, ManaColor::Green);
    let theirs = scenario.add_basic_land(P1, ManaColor::Green);
    let mut runner = scenario.build();
    runner.state_mut().objects.get_mut(&mine).unwrap().tapped = true;
    let events = hit(&mut runner, bear);
    runner.advance_until_stack_empty();
    assert!(!player_was_targeted(&events));
    assert!(runner.state().objects[&theirs].tapped);
    assert!(!runner.state().objects[&mine].tapped);
}

#[test]
fn alela_targets_the_creature_and_not_the_player() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::BeginCombat);
    libraries(&mut scenario, &[P0, P1], 4);
    let alela = scenario
        .add_creature_from_oracle(P0, "Alela, Cunning Conqueror", 2, 4, ALELA)
        .with_subtypes(vec!["Faerie", "Warlock"])
        .id();
    let mine = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let [first, second] =
        ["Hill Giant", "Ogre"].map(|name| scenario.add_creature(P1, name, 3, 3).id());
    let mut runner = scenario.build();
    hit(&mut runner, alela);
    let WaitingFor::TriggerTargetSelection { selection, .. } = &runner.state().waiting_for else {
        panic!("the creature is a target: {:?}", runner.state().waiting_for);
    };
    assert_eq!(
        selection.current_legal_targets,
        [TargetRef::Object(first), TargetRef::Object(second)]
    );
    let events = runner
        .act(GameAction::ChooseTarget {
            target: Some(TargetRef::Object(second)),
        })
        .unwrap()
        .events;
    assert!(!player_was_targeted(&events));
    runner.advance_until_stack_empty();
    assert!(!runner.state().objects[&second].goaded_by.is_empty());
    assert!(runner.state().objects[&mine].goaded_by.is_empty());
}

fn to_upkeep_of(runner: &mut GameRunner, player: PlayerId) {
    for _ in 0..200 {
        let state = runner.state();
        if state.active_player == player && state.phase == Phase::Draw {
            return;
        }
        match state.waiting_for {
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            WaitingFor::DeclareAttackers { .. } => {
                runner.declare_attackers(&[]).unwrap();
            }
            _ => panic!("nothing is asked: {:?}", state.waiting_for),
        }
    }
    panic!("the upkeep never came");
}

#[test]
fn in_each_upkeep_the_hand_of_that_player_counts() {
    let mut scenario = GameScenario::new_n_player(3, 7);
    scenario.at_phase(Phase::End);
    libraries(&mut scenario, &[P0, P1, P2], 30);
    scenario.add_creature_from_oracle(P0, "Dreamborn Muse", 2, 2, DREAMBORN_MUSE);
    scenario.with_cards_in_hand(P0, &["Swamp"; 1]);
    scenario.with_cards_in_hand(P1, &["Swamp"; 3]);
    scenario.with_cards_in_hand(P2, &["Swamp"; 5]);
    let mut runner = scenario.build();
    for (player, milled) in [(P1, 3), (P2, 5)] {
        to_upkeep_of(&mut runner, player);
        assert_eq!(
            runner.state().graveyard_of(player).len(),
            milled,
            "{player:?}"
        );
    }
}

#[test]
fn iron_maiden_counts_the_hand_of_the_player_whose_upkeep_it_is() {
    let mut scenario = GameScenario::new_n_player(3, 7);
    scenario.at_phase(Phase::End);
    libraries(&mut scenario, &[P0, P1, P2], 30);
    scenario.add_artifact_from_oracle(P0, "Iron Maiden", IRON_MAIDEN);
    scenario.with_cards_in_hand(P1, &["Swamp"; 5]);
    scenario.with_cards_in_hand(P2, &["Swamp"; 7]);
    let mut runner = scenario.build();
    let life = runner.life(P1);
    to_upkeep_of(&mut runner, P1);
    assert_eq!((runner.life(P1), runner.life(P2)), (life - 1, life));
    to_upkeep_of(&mut runner, P2);
    assert_eq!((runner.life(P1), runner.life(P2)), (life - 1, life - 3));
}

#[test]
fn creatures_are_compared_with_the_hand_of_their_controller() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::End);
    libraries(&mut scenario, &[P0, P1], 20);
    scenario.add_artifact_from_oracle(P0, "Noetic Scales", NOETIC_SCALES);
    scenario.with_cards_in_hand(P1, &["Swamp"; 2]);
    let small = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
    let big = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let mut runner = scenario.build();
    to_upkeep_of(&mut runner, P1);
    assert!(runner.state().battlefield.contains(&small));
    assert!(!runner.state().battlefield.contains(&big));
}

#[test]
fn the_defending_player_mills_half_of_its_own_library() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::BeginCombat);
    libraries(&mut scenario, &[P0], 20);
    libraries(&mut scenario, &[P1], 9);
    let mindbreaker = scenario
        .add_creature_from_oracle(P0, "Terisian Mindbreaker", 6, 4, MINDBREAKER)
        .id();
    let mut runner = scenario.build();
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(mindbreaker, AttackTarget::Player(P1))])
        .unwrap();
    assert!(
        matches!(runner.state().waiting_for, WaitingFor::Priority { .. }),
        "no player is chosen: {:?}",
        runner.state().waiting_for
    );
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().graveyard_of(P1).len(), 5);
    assert_eq!(runner.state().graveyard_of(P0).len(), 0);
}

#[test]
fn the_firedancer_hurts_a_creature_of_the_damaged_opponent() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_creature_from_oracle(P0, "Satyr Firedancer", 1, 1, SATYR_FIREDANCER);
    let giant = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let spike = scenario
        .add_spell_to_hand_from_oracle(P0, "Lava Spike", false, LAVA_SPIKE)
        .id();
    let mut runner = scenario.build();
    runner.cast(spike).target_player(P1).resolve();
    if let WaitingFor::TriggerTargetSelection { selection, .. } = &runner.state().waiting_for {
        assert_eq!(selection.current_legal_targets, [TargetRef::Object(giant)]);
        runner
            .act(GameAction::ChooseTarget {
                target: Some(TargetRef::Object(giant)),
            })
            .unwrap();
    }
    runner.advance_until_stack_empty();
    assert!(!runner.state().battlefield.contains(&giant));
}

/// A spell that targets a player still counts the hand of that player.
#[test]
fn sudden_impact_counts_the_hand_of_its_target() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let impact = scenario
        .add_spell_to_hand_from_oracle(P0, "Sudden Impact", true, SUDDEN_IMPACT)
        .id();
    scenario.with_cards_in_hand(P1, &["Swamp"; 4]);
    let mut runner = scenario.build();
    let outcome = runner.cast(impact).target_player(P1).resolve();
    outcome.assert_life_delta(P1, -4);
}
