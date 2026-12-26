//! `hand_card_status`: why a card in hand isn't being played, in its owner's main
//! phase with an empty stack.

use engine::game::casting::can_play_land_now;
use engine::game::hand_card::{hand_card_status, HandCardStatus};
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::shared_card_db;

/// P0's main phase with untapped `lands` and `name` in hand.
fn holding(name: &str, lands: &[ManaColor]) -> Option<(GameScenario, ObjectId)> {
    let db = shared_card_db()?;
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for &color in lands {
        scenario.add_basic_land(P0, color);
    }
    let card = scenario.add_real_card(P0, name, Zone::Hand, db);
    Some((scenario, card))
}

fn status(runner: &GameRunner, card: ObjectId) -> HandCardStatus {
    hand_card_status(runner.state(), P0, card)
}

#[test]
fn a_creature_waits_for_its_mana() {
    use ManaColor::{Green, White};
    for (lands, expected) in [
        (vec![Green, White], HandCardStatus::Playable),
        (vec![Green], HandCardStatus::CannotPay),
        // Enough mana, but none of it green.
        (vec![White, White], HandCardStatus::CannotPay),
        (vec![], HandCardStatus::CannotPay),
    ] {
        let Some((scenario, bears)) = holding("Grizzly Bears", &lands) else {
            return;
        };
        assert_eq!(status(&scenario.build(), bears), expected, "{lands:?}");
    }
}

/// The rules allow an X of 0, for which these do nothing or die at once.
#[test]
fn a_spell_with_x_waits_for_an_x_of_one() {
    use ManaColor::Black;
    for (name, enough) in [
        ("Walking Ballista", 2),
        ("Exsanguinate", 3),
        ("Torment of Hailfire", 3),
    ] {
        for (lands, expected) in [
            (enough, HandCardStatus::Playable),
            (enough - 1, HandCardStatus::CannotPay),
            (0, HandCardStatus::CannotPay),
        ] {
            let Some((scenario, card)) = holding(name, &vec![Black; lands]) else {
                return;
            };
            assert_eq!(status(&scenario.build(), card), expected, "{name}, {lands}");
        }
    }
    // Its X is also how many creatures it takes.
    let Some((mut scenario, control)) = holding("Mass Manipulation", &[ManaColor::Blue; 6]) else {
        return;
    };
    scenario.add_vanilla(P1, 2, 2);
    assert_eq!(status(&scenario.build(), control), HandCardStatus::Playable);
}

#[test]
fn lands_that_are_tapped_do_not_count() {
    let Some((scenario, bears)) = holding("Grizzly Bears", &[ManaColor::Green; 2]) else {
        return;
    };
    let mut runner = scenario.build();
    let land = runner.state().battlefield[0];
    runner.state_mut().objects.get_mut(&land).unwrap().tapped = true;
    assert_eq!(status(&runner, bears), HandCardStatus::CannotPay);
}

#[test]
fn the_most_expensive_creature_only_lacks_mana() {
    let Some((scenario, emrakul)) = holding("Emrakul, the Aeons Torn", &[ManaColor::Green; 3])
    else {
        return;
    };
    assert_eq!(
        status(&scenario.build(), emrakul),
        HandCardStatus::CannotPay
    );
}

#[test]
fn a_counterspell_needs_a_spell_whatever_the_mana() {
    for lands in [vec![ManaColor::Blue; 2], vec![]] {
        let Some((scenario, counterspell)) = holding("Counterspell", &lands) else {
            return;
        };
        assert_eq!(
            status(&scenario.build(), counterspell),
            HandCardStatus::NoLegalUse,
            "{lands:?}"
        );
    }
}

#[test]
fn a_removal_spell_needs_a_creature_of_anyone() {
    for (creature_of, lands, expected) in [
        (None, 1, HandCardStatus::NoLegalUse),
        (Some(P1), 1, HandCardStatus::Playable),
        (Some(P0), 1, HandCardStatus::Playable),
        (Some(P1), 0, HandCardStatus::CannotPay),
    ] {
        let lands = vec![ManaColor::White; lands];
        let Some((mut scenario, swords)) = holding("Swords to Plowshares", &lands) else {
            return;
        };
        if let Some(player) = creature_of {
            scenario.add_vanilla(player, 2, 2);
        }
        assert_eq!(
            status(&scenario.build(), swords),
            expected,
            "{creature_of:?} {lands:?}"
        );
    }
}

/// A plain land, a land with a land on its back, and a spell with a land on its back.
#[test]
fn a_land_waits_for_the_next_turn_once_one_is_played() {
    for (name, as_a_spell) in [
        ("Plains", HandCardStatus::NoLegalUse),
        ("Branchloft Pathway", HandCardStatus::NoLegalUse),
        // Its spell side is still there, for {2}{G}.
        ("Bala Ged Recovery", HandCardStatus::CannotPay),
    ] {
        let Some((mut scenario, land)) = holding(name, &[]) else {
            return;
        };
        // For Bala Ged Recovery to return.
        scenario.with_graveyard(P0, &["Forest"]);
        let mut runner = scenario.build();
        assert!(can_play_land_now(runner.state(), P0, land), "{name}");
        runner.state_mut().lands_played_this_turn = 1;
        assert!(!can_play_land_now(runner.state(), P0, land), "{name}");
        assert_eq!(status(&runner, land), as_a_spell, "{name}");
    }
}
