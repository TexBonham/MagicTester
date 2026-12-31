//! CR 106.12a: "tapped for mana of the chosen color" leaves out every other color (Gauntlet of
//! Power).

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::ChosenAttribute;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaType};
use engine::types::phase::Phase;
use engine::types::PlayerId;

const GAUNTLET_OF_POWER: &str = "As this artifact enters, choose a color.\nCreatures of the chosen color get +1/+1.\nWhenever a basic land is tapped for mana of the chosen color, its controller adds an additional one mana of that color.";

/// P0 has the Gauntlet with `chosen`. `player` taps a basic land of `color`; returns their
/// black, green and total mana.
fn mana_from(
    chosen: Option<ManaColor>,
    player: PlayerId,
    color: ManaColor,
) -> (usize, usize, usize) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let gauntlet = scenario
        .add_artifact_from_oracle(P0, "Gauntlet of Power", GAUNTLET_OF_POWER)
        .id();
    let land: ObjectId = scenario.add_basic_land(player, color);
    let mut runner: GameRunner = scenario.build();
    if let Some(chosen) = chosen {
        runner
            .state_mut()
            .objects
            .get_mut(&gauntlet)
            .unwrap()
            .chosen_attributes
            .push(ChosenAttribute::Color(chosen));
    }
    if player == P1 {
        runner
            .act(GameAction::PassPriority)
            .expect("P0 passes to P1");
    }
    assert!(matches!(
        runner.state().waiting_for,
        WaitingFor::Priority { player: holder } if holder == player
    ));
    let (_, _, by_object) = engine::ai_support::legal_actions_full(runner.state());
    let tap = by_object[&land]
        .iter()
        .find(|action| matches!(action, GameAction::TapLandForMana { .. }))
        .expect("the land can be tapped for mana")
        .clone();
    runner.act(tap).expect("the land makes mana");
    let pool = &runner.state().players[usize::from(player.0)].mana_pool;
    (
        pool.count_color(ManaType::Black),
        pool.count_color(ManaType::Green),
        pool.total(),
    )
}

#[test]
fn gauntlet_of_power_doubles_only_the_chosen_color() {
    let black = Some(ManaColor::Black);
    assert_eq!(mana_from(black, P0, ManaColor::Black), (2, 0, 2));
    assert_eq!(mana_from(black, P0, ManaColor::Green), (0, 1, 1));
}

/// "Its controller": the lands of every player count.
#[test]
fn gauntlet_of_power_works_for_the_opponents_lands() {
    let black = Some(ManaColor::Black);
    assert_eq!(mana_from(black, P1, ManaColor::Black), (2, 0, 2));
    assert_eq!(mana_from(black, P1, ManaColor::Green), (0, 1, 1));
}

/// Ruling: with no color chosen, the last ability never triggers.
#[test]
fn gauntlet_of_power_without_a_color_adds_nothing() {
    assert_eq!(mana_from(None, P0, ManaColor::Black), (1, 0, 1));
}
