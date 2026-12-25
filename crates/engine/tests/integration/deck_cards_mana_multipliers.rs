//! Automatic payment beside cards that multiply mana: Mana Reflection ("If you
//! tap a permanent for mana, it produces twice as much of that mana instead."),
//! Nyxbloom Ancient (three times as much), Virtue of Strength (three times, basic
//! lands only). The payment knows what a source will really add and taps no more
//! of them than the cost needs.
//!
//! Automatic payment beside such a card and Signets at once is compared with
//! every other way to pay in `deck_cards_signet_payment`.
//!
//! The cards are the real ones from the shared fixture. Every payment is the
//! automatic one, offered by `legal_actions` and carried out by `apply`.

use engine::ai_support::legal_actions;
use engine::game::preview::preview_auto_payment_sources;
use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::shared_card_db;

/// What a payment did: the sources it tapped and the mana it left floating.
#[derive(Debug, PartialEq, Eq)]
struct Paid {
    tapped: Vec<&'static str>,
    floating: usize,
}

/// Casts `spell` with automatic payment from `sources`, beside `others`. The
/// listing offers it, the preview names the sources that are then tapped, and
/// the spell is on the stack without another question.
fn cast(others: &[&'static str], sources: &[&'static str], spell: &str) -> Option<Paid> {
    let db = shared_card_db()?;
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for name in others {
        scenario.add_real_card(P0, name, Zone::Battlefield, db);
    }
    let sources: Vec<(ObjectId, &'static str)> = sources
        .iter()
        .map(|&name| {
            (
                scenario.add_real_card(P0, name, Zone::Battlefield, db),
                name,
            )
        })
        .collect();
    let spell = scenario.add_real_card(P0, spell, Zone::Hand, db);
    let mut runner: GameRunner = scenario.build();
    let action = GameAction::CastSpell {
        object_id: spell,
        card_id: runner.state().objects[&spell].card_id,
        targets: vec![],
        payment_mode: CastPaymentMode::Auto,
    };
    assert!(
        legal_actions(runner.state()).iter().any(
            |offer| matches!(offer, GameAction::CastSpell { object_id, .. } if *object_id == spell)
        ),
        "the spell is offered from {sources:?} beside {others:?}"
    );
    let mut previewed = preview_auto_payment_sources(runner.state(), P0, &action)
        .expect("an offered spell has a preview");
    previewed.sort_unstable();

    let after = runner.act(action).expect("an offered spell can be cast");
    let state = runner.state();
    assert!(
        matches!(after.waiting_for, WaitingFor::Priority { .. })
            && state.objects[&spell].zone == Zone::Stack,
        "the spell is paid without asking the player: {:?}",
        after.waiting_for
    );
    let (mut tapped, names): (Vec<ObjectId>, Vec<&'static str>) = sources
        .into_iter()
        .filter(|(id, _)| state.objects[id].tapped)
        .unzip();
    tapped.sort_unstable();
    assert_eq!(previewed, tapped, "the preview names what the payment taps");
    Some(Paid {
        tapped: names,
        floating: state.players[0].mana_pool.total(),
    })
}

/// Craw Wurm costs {4}{G}{G}. How many of eight Forests it takes: the numbers are
/// what the engine makes of one, two and mixed multipliers.
#[test]
fn a_six_mana_spell_taps_no_more_forests_than_the_multiplier_leaves_necessary() {
    for (multipliers, forests, floating) in [
        (&[][..], 6, 0),
        (&["Mana Reflection"], 3, 0),
        (&["Nyxbloom Ancient"], 2, 0),
        (&["Virtue of Strength"], 2, 0),
        // Two times two, two times three and three times three for each Forest.
        (&["Mana Reflection", "Mana Reflection"], 2, 2),
        (&["Mana Reflection", "Nyxbloom Ancient"], 1, 0),
        (&["Nyxbloom Ancient", "Virtue of Strength"], 1, 3),
    ] {
        let Some(paid) = cast(multipliers, &["Forest"; 8], "Craw Wurm") else {
            return;
        };
        assert_eq!(
            paid,
            Paid {
                tapped: vec!["Forest"; forests],
                floating
            },
            "beside {multipliers:?}"
        );
    }
}

/// Virtue of Strength counts for basic lands only, so an Elvish Mystic still adds
/// one mana. Two Forests make six.
#[test]
fn a_multiplier_for_basic_lands_leaves_the_creatures_untapped() {
    let sources = ["Elvish Mystic", "Elvish Mystic", "Forest", "Forest"];
    let Some(paid) = cast(&["Virtue of Strength"], &sources, "Craw Wurm") else {
        return;
    };
    assert_eq!(paid.tapped, ["Forest", "Forest"]);
}

/// A Signet beside Mana Reflection turns {1} into {G}{G}{W}{W}. Serra Angel's
/// {3}{W}{W} takes two sources: one of a Forest's two green mana pays for the
/// Signet, and the other makes five with the Signet's four.
#[test]
fn a_signet_adds_multiplied_mana_and_costs_as_much_as_before() {
    let sources = ["Forest", "Forest", "Selesnya Signet", "Azorius Signet"];
    let Some(paid) = cast(&["Mana Reflection"], &sources, "Serra Angel") else {
        return;
    };
    assert_eq!(
        paid,
        Paid {
            tapped: vec!["Forest", "Selesnya Signet"],
            floating: 0
        }
    );
}
