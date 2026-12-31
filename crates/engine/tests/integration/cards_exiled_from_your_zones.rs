//! CR 400.3: "Whenever one or more cards are put into exile from your library and/or your
//! graveyard" doesn't look at the zones of other players (Laelia, the Blade Reforged; Rakshasa
//! Vizier). "From graveyards" means all of them (Ketramose, the New Dawn).

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::PlayerId;

const LAELIA: &str = "Haste\nWhenever Laelia attacks, exile the top card of your library. You may play that card this turn.\nWhenever one or more cards are put into exile from your library and/or your graveyard, put a +1/+1 counter on Laelia.";
const RAKSHASA_VIZIER: &str = "Whenever one or more cards are put into exile from your graveyard, put that many +1/+1 counters on this creature.";
const KETRAMOSE: &str = "Menace, lifelink, indestructible\nKetramose can't attack or block unless there are seven or more cards in exile.\nWhenever one or more cards are put into exile from graveyards and/or the battlefield during your turn, you draw a card and lose 1 life.";
const ANGEL_OF_FINALITY: &str =
    "Flying\nWhen this creature enters, exile target player's graveyard.";

/// P0 has the creature `name` and casts Angel of Finality for the graveyard of `target`, which
/// holds three cards as the other one does.
fn angel(name: &str, text: &str, target: PlayerId) -> (GameRunner, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Library Card"; 4]);
        scenario.with_graveyard(player, &["Graveyard Card"; 3]);
    }
    let creature = scenario.add_creature_from_oracle(P0, name, 4, 4, text).id();
    let angel = scenario
        .add_creature_to_hand_from_oracle(P0, "Angel of Finality", 3, 4, ANGEL_OF_FINALITY)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    runner.cast(angel).commit();
    runner.resolve_top();
    assert!(matches!(
        runner.state().waiting_for,
        WaitingFor::TriggerTargetSelection { .. }
    ));
    runner
        .act(GameAction::ChooseTarget {
            target: Some(TargetRef::Player(target)),
        })
        .expect("the graveyard's player");
    runner.advance_until_stack_empty();
    let graveyards = [P0, P1].map(|player| {
        runner.state().players[usize::from(player.0)]
            .graveyard
            .len()
    });
    let expected = [P0, P1].map(|player| if player == target { 0 } else { 3 });
    assert_eq!(graveyards, expected);
    (runner, creature)
}

fn counters(name: &str, text: &str, target: PlayerId) -> u32 {
    let (runner, creature) = angel(name, text, target);
    runner.state().objects[&creature]
        .counters(Reader::Outside)
        .get(&CounterType::Plus1Plus1)
        .copied()
        .unwrap_or(0)
}

#[test]
fn laelia_grows_once_for_her_controllers_graveyard() {
    assert_eq!(counters("Laelia, the Blade Reforged", LAELIA, P1), 0);
    assert_eq!(counters("Laelia, the Blade Reforged", LAELIA, P0), 1);
}

#[test]
fn rakshasa_vizier_counts_the_cards_of_its_controllers_graveyard() {
    assert_eq!(counters("Rakshasa Vizier", RAKSHASA_VIZIER, P1), 0);
    assert_eq!(counters("Rakshasa Vizier", RAKSHASA_VIZIER, P0), 3);
}

#[test]
fn ketramose_sees_every_graveyard() {
    for target in [P0, P1] {
        let (runner, _) = angel("Ketramose, the New Dawn", KETRAMOSE, target);
        assert_eq!(runner.state().players[0].hand.len(), 1, "{target:?}");
        assert_eq!(runner.life(P0), 19);
    }
}
