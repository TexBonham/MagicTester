//! "Choose two cards in your hand drawn this turn. For each of those cards, pay 4 life or put the
//! card on top of your library." A card that was put back and drawn again is one card, and a card
//! that came back to the hand another way wasn't drawn (CR 400.7).
//!
//! The instruction is printed on a draw step trigger only; it stands on a spell here, so that a
//! test can draw, answer and draw again in one main phase.

use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::ability::{Effect, QuantityExpr, TargetFilter};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const DIVINATION: &str = "Draw two cards.";
const UNSUMMON: &str = "Return target creature to its owner's hand.";

fn main_phase() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario
}

fn divination(scenario: &mut GameScenario) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, "Divination", false, DIVINATION)
        .id()
}

fn choice(scenario: &mut GameScenario) -> ObjectId {
    scenario
        .add_spell_to_hand(P0, "Choice of Drawn Cards", false)
        .with_ability(Effect::ChooseDrawnThisTurnPayOrTopdeck {
            count: QuantityExpr::Fixed { value: 2 },
            life_payment: QuantityExpr::Fixed { value: 4 },
            player: TargetFilter::Controller,
        })
        .id()
}

/// Casts the choice and stops at its prompt: the cards offered, how many, and how many must go back.
fn ask(runner: &mut GameRunner, spell: ObjectId) -> (Vec<ObjectId>, usize, usize) {
    runner.cast(spell).commit();
    for _ in 0..4 {
        if let WaitingFor::DrawnThisTurnTopdeckChoice {
            cards,
            count,
            min_count,
            ..
        } = &runner.state().waiting_for
        {
            return (cards.clone(), *count, *min_count);
        }
        runner.act(GameAction::PassPriority).unwrap();
    }
    panic!("the choice never comes: {:?}", runner.state().waiting_for);
}

#[test]
fn a_card_drawn_again_stands_in_the_choice_once() {
    let mut scenario = main_phase();
    let draws = [(); 2].map(|()| divination(&mut scenario));
    let choices = [(); 2].map(|()| choice(&mut scenario));
    let below = scenario.add_card_to_library_top(P0, "Forest");
    let second = scenario.add_card_to_library_top(P0, "Forest");
    let first = scenario.add_card_to_library_top(P0, "Forest");
    let mut runner = scenario.build();

    runner.cast(draws[0]).resolve();
    let (cards, count, _) = ask(&mut runner, choices[0]);
    assert_eq!((cards, count), (vec![first, second], 2));
    runner
        .act(GameAction::SelectCards {
            cards: vec![first, second],
        })
        .unwrap();
    assert_eq!(
        runner.state().players[0].library,
        [first, second, below].into_iter().collect()
    );

    runner.cast(draws[1]).resolve();
    let (cards, count, min_count) = ask(&mut runner, choices[1]);
    assert_eq!((cards, count, min_count), (vec![first, second], 2, 0));

    // One card named twice is one card: the other still costs 4 life.
    assert!(runner
        .act(GameAction::SelectCards {
            cards: vec![first, first],
        })
        .is_err());
    runner
        .act(GameAction::SelectCards { cards: vec![first] })
        .unwrap();
    assert_eq!(runner.life(P0), 16);
    assert_eq!(runner.state().objects[&first].zone, Zone::Library);
    assert_eq!(runner.state().objects[&second].zone, Zone::Hand);
}

#[test]
fn a_card_that_was_returned_to_the_hand_was_not_drawn() {
    let mut scenario = main_phase();
    let draw = divination(&mut scenario);
    let choice = choice(&mut scenario);
    let unsummon = scenario
        .add_spell_to_hand_from_oracle(P0, "Unsummon", true, UNSUMMON)
        .id();
    let kept = scenario.add_card_to_library_top(P0, "Forest");
    let bear = scenario
        .add_creature_to_library_top(P0, "Grizzly Bears", 2, 2)
        .id();
    let mut runner = scenario.build();

    runner.cast(draw).resolve();
    assert_eq!(runner.state().objects[&bear].zone, Zone::Hand);
    runner.cast(bear).resolve();
    assert_eq!(runner.state().objects[&bear].zone, Zone::Battlefield);
    runner.cast(unsummon).target_object(bear).resolve();
    assert_eq!(runner.state().objects[&bear].zone, Zone::Hand);

    let (cards, count, _) = ask(&mut runner, choice);
    assert_eq!((cards, count), (vec![kept], 1));
}
