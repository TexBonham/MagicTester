//! CR 614.1c: "As this land enters, choose a basic land type. Then you may pay 2 life. If you don't,
//! it enters tapped" taps the land as it enters, not afterwards: Amulet of Vigor sees it, and it
//! doesn't become tapped (Lifetap).

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;

const MULTIVERSAL_PASSAGE: &str = "As this land enters, choose a basic land type. Then you may pay 2 life. If you don't, it enters tapped.\nThis land is the chosen type.";
const AMULET_OF_VIGOR: &str = "Whenever a permanent you control enters tapped, untap it.";
const LIFETAP: &str = "Whenever a Forest an opponent controls becomes tapped, you gain 1 life.";

/// P0 plays the land as a Forest and pays 2 life or not.
fn passage(pays: bool) -> (GameRunner, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_artifact_from_oracle(P0, "Amulet of Vigor", AMULET_OF_VIGOR);
    scenario.add_enchantment_from_oracle(P1, "Lifetap", LIFETAP);
    let land = scenario
        .add_land_to_hand(P0, "Multiversal Passage")
        .from_oracle_text(MULTIVERSAL_PASSAGE)
        .id();
    let mut runner = scenario.build();
    let card_id = runner.state().objects[&land].card_id;
    runner
        .act(GameAction::PlayLand {
            object_id: land,
            card_id,
        })
        .expect("P0 plays the land");
    for _ in 0..2 {
        let action = match &runner.state().waiting_for {
            WaitingFor::ReplacementChoice { .. } => GameAction::ChooseReplacement {
                index: usize::from(!pays),
            },
            WaitingFor::NamedChoice { .. } => GameAction::ChooseOption {
                choice: "Forest".to_string(),
            },
            other => panic!("unexpected prompt: {other:?}"),
        };
        runner.act(action).expect("P0 answers");
    }
    let subtypes = &runner.state().objects[&land].card_types.subtypes;
    assert!(subtypes.iter().any(|subtype| subtype == "Forest"));
    (runner, land)
}

#[test]
fn it_enters_tapped_when_no_life_is_paid() {
    let (mut runner, land) = passage(false);
    assert_eq!(runner.life(P0), 20);
    assert!(runner.state().objects[&land].tapped);
    assert_eq!(
        runner.state().stack.len(),
        1,
        "only Amulet of Vigor triggers"
    );
    runner.advance_until_stack_empty();
    assert!(!runner.state().objects[&land].tapped);
    assert_eq!(runner.life(P1), 20);
    // Lifetap works: it sees the Forest tapped for mana.
    let (_, _, grouped) = engine::ai_support::legal_actions_full(runner.state());
    let tap = grouped[&land]
        .iter()
        .find(|action| matches!(action, GameAction::TapLandForMana { .. }))
        .cloned()
        .expect("the Forest has a mana ability");
    runner.act(tap).expect("P0 taps the Forest");
    runner.advance_until_stack_empty();
    assert_eq!(runner.life(P1), 21);
}

#[test]
fn it_enters_untapped_for_two_life() {
    let (runner, land) = passage(true);
    assert_eq!(runner.life(P0), 18);
    assert!(!runner.state().objects[&land].tapped);
    assert!(runner.state().stack.is_empty());
}
