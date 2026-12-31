//! CR 607.2a + CR 406.6: "When this creature leaves the battlefield, return the exiled cards to
//! their owners' hands." The cards are the ones the creature's own enters ability exiled, however
//! many they are, though the two abilities resolve far apart.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const ANGEL_OF_SERENITY: &str = "Flying\nWhen this creature enters, you may exile up to three other target creatures from the battlefield and/or creature cards from graveyards.\nWhen this creature leaves the battlefield, return the exiled cards to their owners' hands.";
const WORMFANG_BEHEMOTH: &str = "When this creature enters, exile all cards from your hand.\nWhen this creature leaves the battlefield, return the exiled cards to their owner's hand.";
const HYPNOX: &str = "Flying\nWhen this creature enters, if you cast it from your hand, exile all cards from target opponent's hand.\nWhen this creature leaves the battlefield, return the exiled cards to their owner's hand.";
const REALM_RAZER: &str = "When this creature enters, exile all lands.\nWhen this creature leaves the battlefield, return the exiled cards to the battlefield tapped under their owners' control.";
const MURDER: &str = "Destroy target creature.";
const SUDDEN_DISAPPEARANCE: &str = "Exile all nonland permanents target player controls. Return the exiled cards to the battlefield under their owner's control at the beginning of the next end step.";

/// Passes priority, says yes, and aims a trigger at `targets`, until the stack is empty.
fn settle(runner: &mut GameRunner, targets: &[ObjectId]) {
    for _ in 0..32 {
        match runner.state().waiting_for.clone() {
            WaitingFor::TriggerTargetSelection { .. } => {
                runner
                    .act(GameAction::SelectTargets {
                        targets: targets.iter().copied().map(TargetRef::Object).collect(),
                    })
                    .unwrap();
            }
            WaitingFor::OptionalEffectChoice { player: P0, .. } => {
                runner
                    .act(GameAction::DecideOptionalEffect { accept: true })
                    .unwrap();
            }
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return,
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    panic!("the stack never emptied");
}

fn zones<const N: usize>(runner: &GameRunner, cards: [ObjectId; N]) -> [Zone; N] {
    cards.map(|id| runner.state().objects[&id].zone)
}

#[test]
fn angel_of_serenity_returns_all_three() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let theirs = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let mine = scenario.add_creature(P0, "Hover Barrier", 0, 6).id();
    let corpse = scenario.add_creature(P1, "Walking Corpse", 2, 2).id();
    let left = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
    let angel = scenario
        .add_creature_to_hand_from_oracle(P0, "Angel of Serenity", 5, 6, ANGEL_OF_SERENITY)
        .with_mana_cost(ManaCost::zero())
        .id();
    let murder = scenario
        .add_spell_to_hand_from_oracle(P0, "Murder", true, MURDER)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    let taken = [theirs, mine, corpse];
    runner.cast(angel).commit();
    settle(&mut runner, &taken);
    assert_eq!(zones(&runner, taken), [Zone::Exile; 3]);

    runner.cast(murder).target_object(angel).commit();
    settle(&mut runner, &[]);
    assert_eq!(zones(&runner, taken), [Zone::Hand; 3]);
    assert!(runner.state().players[0].hand.contains(&mine));
    assert!(runner.state().players[1].hand.contains(&theirs));
    assert!(runner.state().players[1].hand.contains(&corpse));
    assert_eq!(zones(&runner, [left]), [Zone::Battlefield]);
}

/// Cards another source exiled stay where they are.
#[test]
fn only_the_cards_of_this_creature_come_back() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let stranger = scenario
        .add_creature_to_exile(P0, "Runeclaw Bear", 2, 2)
        .id();
    let held = ["Forest", "Island"].map(|name| scenario.add_card_to_hand(P0, name));
    let altar = scenario
        .add_artifact_from_oracle(P0, "Altar", "{0}: Destroy target creature.")
        .id();
    let behemoth = scenario
        .add_creature_to_hand_from_oracle(P0, "Wormfang Behemoth", 5, 5, WORMFANG_BEHEMOTH)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.cast(behemoth).commit();
    settle(&mut runner, &[]);
    assert_eq!(zones(&runner, held), [Zone::Exile; 2]);

    runner.activate(altar, 0).target_object(behemoth).resolve();
    settle(&mut runner, &[]);
    assert_eq!(zones(&runner, [behemoth]), [Zone::Graveyard]);
    assert_eq!(zones(&runner, held), [Zone::Hand; 2]);
    assert_eq!(zones(&runner, [stranger]), [Zone::Exile]);
}

#[test]
fn a_whole_hand_comes_back_to_its_owner() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let held = ["Forest", "Island", "Swamp"].map(|name| scenario.add_card_to_hand(P1, name));
    let altar = scenario
        .add_artifact_from_oracle(P0, "Altar", "{0}: Destroy target creature.")
        .id();
    let hypnox = scenario
        .add_creature_to_hand_from_oracle(P0, "Hypnox", 8, 8, HYPNOX)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.cast(hypnox).target_player(P1).commit();
    settle(&mut runner, &[]);
    assert_eq!(zones(&runner, held), [Zone::Exile; 3]);
    runner.activate(altar, 0).target_object(hypnox).resolve();
    settle(&mut runner, &[]);
    assert_eq!(zones(&runner, held), [Zone::Hand; 3]);
    assert_eq!(runner.state().players[1].hand.len(), 3);
}

#[test]
fn the_lands_come_back_tapped() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let lands = [P0, P0, P1].map(|player| scenario.add_land(player, "Forest").id());
    let altar = scenario
        .add_artifact_from_oracle(P0, "Altar", "{0}: Destroy target creature.")
        .id();
    let razer = scenario
        .add_creature_to_hand_from_oracle(P0, "Realm Razer", 4, 2, REALM_RAZER)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.cast(razer).commit();
    settle(&mut runner, &[]);
    assert_eq!(zones(&runner, lands), [Zone::Exile; 3]);
    runner.activate(altar, 0).target_object(razer).resolve();
    settle(&mut runner, &[]);
    assert_eq!(zones(&runner, lands), [Zone::Battlefield; 3]);
    assert_eq!(
        lands.map(|id| runner.state().objects[&id].tapped),
        [true; 3]
    );
    assert_eq!(runner.state().objects[&lands[2]].controller, P1);
}

/// The counterpart: one ability that exiles and returns keeps its own set.
#[test]
fn an_ability_that_exiles_and_returns_is_not_changed() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_card_to_library_top(P0, "Forest");
    let theirs =
        ["Hill Giant", "Grizzly Bears"].map(|name| scenario.add_creature(P1, name, 2, 2).id());
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Sudden Disappearance", false, SUDDEN_DISAPPEARANCE)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.cast(spell).target_player(P1).commit();
    settle(&mut runner, &[]);
    assert_eq!(zones(&runner, theirs), [Zone::Exile; 2]);
    runner.advance_to_end_step();
    settle(&mut runner, &[]);
    assert_eq!(zones(&runner, theirs), [Zone::Battlefield; 2]);
}
