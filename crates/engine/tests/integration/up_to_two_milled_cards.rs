//! CR 608.2d: "Mill four cards. You may put up to two creature and/or land cards from among the
//! milled cards into your hand." The player takes as many of them as the card says, not one.

use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const SMUGGLERS_SURPRISE: &str = "Spree (Choose one or more additional costs.)\n+ {2} — Mill four cards. You may put up to two creature and/or land cards from among the milled cards into your hand.\n+ {4}{G} — You may put up to two creature cards from your hand onto the battlefield.\n+ {1} — Creatures you control with power 4 or greater gain hexproof and indestructible until end of turn.";
const SILVAN_RALLY: &str = "Mill four cards, then put up to two land cards from among them into your hand. (Then exile this card. You may cast the creature later from exile.)";
const TRANSWARP_HUB: &str = "When this Spacecraft enters, mill five cards. You may put up to two artifact cards from among them into your hand.";
const TERRA: &str = "When Terra enters, mill five cards. Put up to one enchantment card milled this way into your hand.";

/// Two lands, two artifact creatures and a creature, top card first.
fn library(scenario: &mut GameScenario) -> Vec<ObjectId> {
    let mut ids: Vec<ObjectId> = ["Hill Giant", "Ornithopter", "Memnite", "Forest", "Island"]
        .map(|name| match name {
            "Forest" | "Island" => scenario.add_land_to_library_top(P0, name).id(),
            "Hill Giant" => scenario.add_creature_to_library_top(P0, name, 3, 3).id(),
            _ => scenario
                .add_creature_to_library_top(P0, name, 1, 1)
                .as_artifact_creature()
                .id(),
        })
        .to_vec();
    ids.reverse();
    ids
}

/// Passes priority until the pick from the milled cards is open, and returns what it offers.
fn offered(runner: &mut GameRunner) -> (Vec<ObjectId>, usize, usize) {
    for _ in 0..8 {
        match runner.state().waiting_for.clone() {
            WaitingFor::EffectZoneChoice {
                player: P0,
                cards,
                count,
                min_count,
                ..
            } => return (cards, min_count, count),
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    panic!("no pick from the milled cards");
}

fn zones(runner: &GameRunner, cards: &[ObjectId]) -> Vec<Zone> {
    cards
        .iter()
        .map(|id| runner.state().objects[id].zone)
        .collect()
}

#[test]
fn two_of_the_milled_cards_can_be_taken() {
    // [Island, Forest, Memnite, Ornithopter, Hill Giant]: which are offered, which are taken.
    for (name, text, fitting, taken) in [
        (
            "Smuggler's Surprise",
            SMUGGLERS_SURPRISE,
            vec![0, 1, 2, 3],
            [1, 3],
        ),
        ("Silvan Rally", SILVAN_RALLY, vec![0, 1], [0, 1]),
        ("Transwarp Hub", TRANSWARP_HUB, vec![2, 3], [2, 3]),
    ] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain).with_mana_pool(
            P0,
            vec![ManaUnit::new(ManaType::Green, ObjectId(0), false, vec![]); 3],
        );
        let pile = library(&mut scenario);
        let spell = if name == "Transwarp Hub" {
            scenario
                .add_artifact_to_hand_from_oracle(P0, name, text)
                .with_mana_cost(ManaCost::zero())
                .id()
        } else {
            scenario
                .add_spell_to_hand_from_oracle(P0, name, name == "Smuggler's Surprise", text)
                .with_mana_cost(ManaCost::zero())
                .id()
        };
        let mut runner = scenario.build();
        if name == "Smuggler's Surprise" {
            runner.cast(spell).modes(&[0]).commit();
        } else {
            runner.cast(spell).commit();
        }

        let (mut cards, min, max) = offered(&mut runner);
        cards.sort();
        let mut fitting: Vec<ObjectId> = fitting.into_iter().map(|i| pile[i]).collect();
        fitting.sort();
        assert_eq!(cards, fitting, "{name}");
        assert_eq!((min, max), (0, 2), "{name}: up to two");
        let taken = taken.map(|i| pile[i]);
        runner
            .act(GameAction::SelectCards {
                cards: taken.to_vec(),
            })
            .unwrap();
        assert_eq!(zones(&runner, &taken), [Zone::Hand; 2], "{name}");
        assert_eq!(runner.state().players[0].hand.len(), 2, "{name}");
        assert!(matches!(
            runner.state().waiting_for,
            WaitingFor::Priority { .. }
        ));
    }
}

/// "Up to one" is still at most one.
#[test]
fn up_to_one_stays_one() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let pile = ["Pacifism", "Glorious Anthem"].map(|name| {
        scenario
            .add_creature_to_library_top(P0, name, 1, 1)
            .as_enchantment()
            .id()
    });
    let terra = scenario
        .add_creature_to_hand_from_oracle(P0, "Terra, Magical Adept", 4, 2, TERRA)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.cast(terra).commit();
    let (cards, min, max) = offered(&mut runner);
    assert_eq!((cards.len(), min, max), (2, 0, 1));
    runner
        .act(GameAction::SelectCards {
            cards: vec![pile[0]],
        })
        .unwrap();
    assert_eq!(zones(&runner, &pile), [Zone::Hand, Zone::Graveyard]);
}
