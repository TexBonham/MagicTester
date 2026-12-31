//! CR 608.2c + CR 701.20e: "Look at the top card of your library. If it's a land card, you may
//! reveal it and put it into your hand. If you don't put the card into your hand, you may put it
//! into your graveyard." The last sentence is about the card that was looked at, whether the card
//! didn't fit or the player didn't want it.

use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const SARINTH_STEELSEEKER: &str = "Whenever an artifact you control enters, look at the top card of your library. If it's a land card, you may reveal it and put it into your hand. If you don't put the card into your hand, you may put it into your graveyard.";
const VIVIENS_GRIZZLY: &str = "{3}{G}: Look at the top card of your library. If it's a creature or planeswalker card, you may reveal it and put it into your hand. If you don't put the card into your hand, put it on the bottom of your library.";

/// P0's library: `top` (a land or a creature) above an Island.
fn library(scenario: &mut GameScenario, land: bool) -> [ObjectId; 2] {
    let below = scenario.add_land_to_library_top(P0, "Island").id();
    let top = if land {
        scenario.add_land_to_library_top(P0, "Forest").id()
    } else {
        scenario
            .add_creature_to_library_top(P0, "Hill Giant", 3, 3)
            .id()
    };
    [top, below]
}

/// Lets the stack resolve and gives `answers` to the questions of P0, in this order. Returns how
/// many were asked.
fn answer(runner: &mut GameRunner, answers: &[bool]) -> usize {
    let mut asked = 0;
    for _ in 0..24 {
        match runner.state().waiting_for.clone() {
            WaitingFor::OptionalEffectChoice { player: P0, .. } => {
                let accept = *answers.get(asked).expect("one question too many");
                asked += 1;
                runner
                    .act(GameAction::DecideOptionalEffect { accept })
                    .unwrap();
            }
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return asked,
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    panic!("the stack never emptied");
}

/// An artifact enters while `Sarinth Steelseeker` is out; returns the zones of the two cards.
fn steelseeker(land: bool, answers: &[bool]) -> [Zone; 2] {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let cards = library(&mut scenario, land);
    scenario.add_creature_from_oracle(P0, "Sarinth Steelseeker", 1, 2, SARINTH_STEELSEEKER);
    let artifact = scenario
        .add_artifact_to_hand_from_oracle(P0, "Fountain of Youth", "{2}, {T}: You gain 1 life.")
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.cast(artifact).commit();
    assert_eq!(answer(&mut runner, answers), answers.len());
    assert_eq!(runner.state().players[0].library[0], {
        let [top, below] = cards;
        if runner.state().objects[&top].zone == Zone::Library {
            top
        } else {
            below
        }
    });
    cards.map(|id| runner.state().objects[&id].zone)
}

#[test]
fn a_card_that_does_not_fit_can_go_to_the_graveyard() {
    assert_eq!(
        steelseeker(false, &[true]),
        [Zone::Graveyard, Zone::Library]
    );
    assert_eq!(steelseeker(false, &[false]), [Zone::Library, Zone::Library]);
}

#[test]
fn a_land_that_is_not_taken_can_go_to_the_graveyard() {
    assert_eq!(
        steelseeker(true, &[false, true]),
        [Zone::Graveyard, Zone::Library]
    );
    assert_eq!(
        steelseeker(true, &[false, false]),
        [Zone::Library, Zone::Library]
    );
    // A land in the hand leaves no second question.
    assert_eq!(steelseeker(true, &[true]), [Zone::Hand, Zone::Library]);
}

#[test]
fn a_card_that_is_not_taken_goes_to_the_bottom() {
    for (land, answers, taken) in [
        (true, &[][..], false),
        (false, &[false], false),
        (false, &[true], true),
    ] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        scenario.with_mana_pool(
            P0,
            vec![ManaUnit::new(ManaType::Green, ObjectId(0), false, vec![]); 4],
        );
        let [top, below] = library(&mut scenario, land);
        let grizzly = scenario
            .add_creature_from_oracle(P0, "Vivien's Grizzly", 2, 3, VIVIENS_GRIZZLY)
            .id();
        let mut runner = scenario.build();
        runner
            .act(GameAction::ActivateAbility {
                source_id: grizzly,
                ability_index: 0,
                payment_mode: Default::default(),
            })
            .unwrap();
        assert_eq!(answer(&mut runner, answers), answers.len());
        let library: Vec<ObjectId> = runner.state().players[0].library.iter().copied().collect();
        if taken {
            assert_eq!(library, [below]);
            assert_eq!(runner.state().objects[&top].zone, Zone::Hand);
        } else {
            assert_eq!(library, [below, top]);
        }
    }
}
