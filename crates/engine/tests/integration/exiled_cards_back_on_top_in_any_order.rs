//! CR 401.4 + CR 608.2c: "look at the exiled cards and put them on top of your library in any
//! order". The player who follows the instruction chooses the order.

use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const SCROLL_RACK: &str = "{1}, {T}: Exile any number of cards from your hand face down. Put that many cards from the top of your library into your hand. Then look at the exiled cards and put them on top of your library in any order.";

fn rack(runner: &mut GameRunner, rack: ObjectId) {
    runner.state_mut().objects.get_mut(&rack).unwrap().tapped = false;
    runner.state_mut().players[0].mana_pool.add(ManaUnit::new(
        ManaType::Colorless,
        ObjectId(0),
        false,
        vec![],
    ));
    runner
        .act(GameAction::ActivateAbility {
            source_id: rack,
            ability_index: 0,
            payment_mode: Default::default(),
        })
        .unwrap();
}

/// Passes priority until P0 is asked to pick cards; returns what is offered.
fn asked(runner: &mut GameRunner) -> Vec<ObjectId> {
    for _ in 0..8 {
        match runner.state().waiting_for.clone() {
            WaitingFor::EffectZoneChoice {
                player: P0, cards, ..
            } => return cards,
            WaitingFor::Priority { .. } => {
                assert!(!runner.state().stack.is_empty(), "nothing was asked");
                runner.act(GameAction::PassPriority).unwrap();
            }
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    panic!("nothing was asked");
}

fn pick(runner: &mut GameRunner, cards: &[ObjectId]) {
    runner
        .act(GameAction::SelectCards {
            cards: cards.to_vec(),
        })
        .unwrap();
}

fn library(runner: &GameRunner) -> Vec<ObjectId> {
    runner.state().players[0].library.iter().copied().collect()
}

#[test]
fn the_exiled_cards_go_back_in_the_chosen_order() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let mut deck = ["Fourth", "Third", "Second", "First"]
        .map(|name| scenario.add_card_to_library_top(P0, name));
    deck.reverse();
    let [a, b, c] = ["Alpha", "Beta", "Gamma"].map(|name| scenario.add_card_to_hand(P0, name));
    let source = scenario
        .add_artifact_from_oracle(P0, "Scroll Rack", SCROLL_RACK)
        .id();
    let mut runner = scenario.build();

    rack(&mut runner, source);
    let mut hand = asked(&mut runner);
    hand.sort();
    assert_eq!(hand, [a, b, c]);
    pick(&mut runner, &[a, b, c]);
    let mut offered = asked(&mut runner);
    offered.sort();
    assert_eq!(offered, [a, b, c], "the order is asked");
    pick(&mut runner, &[c, a, b]);
    assert_eq!(library(&runner), [c, a, b, deck[3]]);
    for card in &deck[..3] {
        assert_eq!(runner.state().objects[card].zone, Zone::Hand);
    }
    assert!(matches!(
        runner.state().waiting_for,
        WaitingFor::Priority { .. }
    ));

    // The next use has nothing to do with the cards of the first one.
    rack(&mut runner, source);
    asked(&mut runner);
    pick(&mut runner, &[deck[0], deck[1]]);
    let mut offered = asked(&mut runner);
    offered.sort();
    let mut expected = vec![deck[0], deck[1]];
    expected.sort();
    assert_eq!(offered, expected);
    pick(&mut runner, &[deck[1], deck[0]]);
    assert_eq!(library(&runner), [deck[1], deck[0], b, deck[3]]);
    let mut hand: Vec<ObjectId> = runner.state().players[0].hand.iter().copied().collect();
    hand.sort();
    let mut expected = vec![deck[2], c, a];
    expected.sort();
    assert_eq!(hand, expected);
}

/// One card, or none, leaves nothing to arrange.
#[test]
fn a_single_card_asks_for_no_order() {
    for count in [0, 1] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let top = scenario.add_card_to_library_top(P0, "First");
        let card = scenario.add_card_to_hand(P0, "Alpha");
        let source = scenario
            .add_artifact_from_oracle(P0, "Scroll Rack", SCROLL_RACK)
            .id();
        let mut runner = scenario.build();
        rack(&mut runner, source);
        asked(&mut runner);
        pick(&mut runner, &[card][..count]);
        assert!(matches!(
            runner.state().waiting_for,
            WaitingFor::Priority { .. }
        ));
        assert_eq!(library(&runner), [[top], [card]][count]);
    }
}
