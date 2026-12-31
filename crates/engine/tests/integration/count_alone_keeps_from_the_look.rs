//! CR 701.20e + CR 608.2c: "Look at the top two cards of your library. Put one into your hand and
//! the other into your graveyard." The bare "one" is one of the cards looked at: the player picks
//! it, and the rest goes where the sentence says.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const UNDERREALM_LICH: &str = "If you would draw a card, instead look at the top three cards of your library, then put one into your hand and the rest into your graveyard.\nPay 4 life: This creature gains indestructible until end of turn. Tap it.";
const CODECRACKER_HOUND: &str = "When this creature enters, look at the top two cards of your library. Put one into your hand and the other into your graveyard.\nWarp {2}{U} (You may cast this card from your hand for its warp cost. Exile this creature at the beginning of the next end step, then you may cast it from exile on a later turn.)";
const DIVINATION: &str = "Draw two cards.";

/// Seven cards on top of P0's library, top card first.
fn library(scenario: &mut GameScenario) -> [ObjectId; 7] {
    let mut ids = ["Seven", "Six", "Five", "Four", "Three", "Two", "One"]
        .map(|name| scenario.add_card_to_library_top(P0, name));
    ids.reverse();
    ids
}

/// Passes priority until a look asks what to take; returns the cards and how many of them.
fn asked(runner: &mut GameRunner) -> (Vec<ObjectId>, usize) {
    for _ in 0..12 {
        match runner.state().waiting_for.clone() {
            WaitingFor::DigChoice {
                player: P0,
                cards,
                keep_count,
                up_to,
                ..
            } => {
                assert!(!up_to, "exactly that many");
                return (cards.to_vec(), keep_count);
            }
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    panic!("the look asked nothing");
}

fn take(runner: &mut GameRunner, card: ObjectId) {
    runner
        .act(GameAction::SelectCards { cards: vec![card] })
        .unwrap();
}

fn zones(runner: &GameRunner, cards: &[ObjectId]) -> Vec<Zone> {
    cards
        .iter()
        .map(|id| runner.state().objects[id].zone)
        .collect()
}

#[test]
fn one_of_two_goes_to_hand_and_the_other_to_the_graveyard() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let cards = library(&mut scenario);
    let hound = scenario
        .add_creature_to_hand_from_oracle(P0, "Codecracker Hound", 2, 1, CODECRACKER_HOUND)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.cast(hound).commit();
    assert_eq!(asked(&mut runner), (cards[..2].to_vec(), 1));
    take(&mut runner, cards[1]);
    assert_eq!(
        zones(&runner, &cards[..3]),
        [Zone::Graveyard, Zone::Hand, Zone::Library]
    );
}

/// Each draw is replaced on its own (Underrealm Lich's ruling): two cards drawn are two looks.
#[test]
fn a_replaced_draw_takes_one_of_three_each_time() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let cards = library(&mut scenario);
    scenario.add_creature_from_oracle(P0, "Underrealm Lich", 4, 3, UNDERREALM_LICH);
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Divination", false, DIVINATION)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.cast(spell).commit();
    assert_eq!(asked(&mut runner), (cards[..3].to_vec(), 1));
    take(&mut runner, cards[2]);
    assert_eq!(asked(&mut runner), (cards[3..6].to_vec(), 1));
    take(&mut runner, cards[3]);
    assert_eq!(
        zones(&runner, &cards),
        [
            Zone::Graveyard,
            Zone::Graveyard,
            Zone::Hand,
            Zone::Hand,
            Zone::Graveyard,
            Zone::Graveyard,
            Zone::Library
        ]
    );
    assert!(matches!(
        runner.state().waiting_for,
        WaitingFor::Priority { .. }
    ));
}

/// The draw of the turn is replaced too, and the turn goes on afterwards.
#[test]
fn the_draw_step_is_replaced_and_the_turn_goes_on() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let cards = library(&mut scenario);
    scenario.with_library_top(P1, &["Island", "Island"]);
    scenario.add_creature_from_oracle(P0, "Underrealm Lich", 4, 3, UNDERREALM_LICH);
    let mut runner = scenario.build();
    for _ in 0..80 {
        match runner.state().waiting_for.clone() {
            WaitingFor::DigChoice { .. } => break,
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            WaitingFor::DeclareAttackers { .. } => {
                runner.declare_attackers(&[]).unwrap();
            }
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    assert_eq!(runner.state().active_player, P0);
    assert_eq!(runner.state().phase, Phase::Draw);
    assert_eq!(asked(&mut runner), (cards[..3].to_vec(), 1));
    take(&mut runner, cards[0]);
    assert_eq!(
        zones(&runner, &cards[..4]),
        [Zone::Hand, Zone::Graveyard, Zone::Graveyard, Zone::Library]
    );
    assert_eq!(
        runner.state().waiting_for,
        WaitingFor::Priority { player: P0 }
    );
    runner.pass_both_players();
    assert_eq!(runner.state().phase, Phase::PreCombatMain);
    assert_eq!(runner.state().active_player, P0);
}
