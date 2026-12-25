//! Automatic payment beside cards that multiply mana: Mana Reflection ("If you
//! tap a permanent for mana, it produces twice as much of that mana instead."),
//! Nyxbloom Ancient (three times as much), Virtue of Strength (three times, basic
//! lands only). The payment knows what a source will really add and taps no more
//! of them than the cost needs.
//!
//! The same for cards that add mana when a permanent is tapped for mana (Zendikar
//! Resurgent, Mirari's Wake, Crypt Ghast, Badgermole Cub), and for the largest X that
//! is offered beside all of them.
//!
//! Automatic payment beside such a card and Signets at once is compared with
//! every other way to pay in `deck_cards_signet_payment`.
//!
//! The cards are the real ones from the shared fixture. Every payment is the
//! automatic one, offered by `legal_actions` and carried out by `apply`.

use engine::ai_support::legal_actions;
use engine::database::card_db::CardDatabase;
use engine::game::effects::attach::attach_to;
use engine::game::game_object::AttachTarget;
use engine::game::preview::preview_auto_payment_sources;
use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::game::zones::move_to_zone;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::triggers::TriggerMode;
use engine::types::zones::Zone;

use crate::support::shared_card_db;

type Names = &'static [&'static str];

/// What a payment did: the sources it tapped and the mana it left floating.
#[derive(Debug, PartialEq, Eq)]
struct Paid {
    tapped: Vec<&'static str>,
    floating: usize,
}

/// `spell` in hand, `others` and `sources` on the battlefield, and the action that
/// casts the spell with automatic payment. A source's name with a plus is a permanent
/// and the Aura on it.
fn board(
    db: &CardDatabase,
    others: &[&'static str],
    sources: &[&'static str],
    spell: &str,
) -> (GameRunner, Vec<(ObjectId, &'static str)>, GameAction) {
    board_in(GameScenario::new(), db, others, sources, spell)
}

/// [`board`] with what `scenario` holds already.
fn board_in(
    mut scenario: GameScenario,
    db: &CardDatabase,
    others: &[&'static str],
    sources: &[&'static str],
    spell: &str,
) -> (GameRunner, Vec<(ObjectId, &'static str)>, GameAction) {
    scenario.at_phase(Phase::PreCombatMain);
    for name in others {
        scenario.add_real_card(P0, name, Zone::Battlefield, db);
    }
    let mut attached = Vec::new();
    let sources = sources
        .iter()
        .map(|&entry| {
            let (permanent, aura) = entry
                .split_once('+')
                .map_or((entry, None), |(permanent, aura)| (permanent, Some(aura)));
            let source = scenario.add_real_card(P0, permanent, Zone::Battlefield, db);
            if let Some(aura) = aura {
                attached.push((scenario.add_real_card(P0, aura, Zone::Hand, db), source));
            }
            (source, entry)
        })
        .collect();
    let spell = scenario.add_real_card(P0, spell, Zone::Hand, db);
    let mut runner = scenario.build();
    for (aura, permanent) in attached {
        move_to_zone(runner.state_mut(), aura, Zone::Battlefield, &mut Vec::new());
        attach_to(runner.state_mut(), aura, permanent);
    }
    let action = GameAction::CastSpell {
        object_id: spell,
        card_id: runner.state().objects[&spell].card_id,
        targets: vec![],
        payment_mode: CastPaymentMode::Auto,
    };
    (runner, sources, action)
}

/// Casts `spell` with automatic payment from `sources`, beside `others`. The
/// listing offers it, the preview names the sources that are then tapped, and
/// the spell is on the stack without another question.
fn cast(others: &[&'static str], sources: &[&'static str], spell: &str) -> Option<Paid> {
    let db = shared_card_db()?;
    let (mut runner, sources, action) = board(db, others, sources, spell);
    let GameAction::CastSpell {
        object_id: spell, ..
    } = action
    else {
        unreachable!("the action casts the spell")
    };
    assert!(
        legal_actions(runner.state()).iter().any(
            |offer| matches!(offer, GameAction::CastSpell { object_id, .. } if *object_id == spell)
        ),
        "the spell is offered from {sources:?} beside {others:?}"
    );
    let (mut previewed, add_mana): (Vec<ObjectId>, Vec<ObjectId>) =
        preview_auto_payment_sources(runner.state(), P0, &action)
            .expect("an offered spell has a preview")
            .into_iter()
            .partition(|id| sources.iter().any(|(source, _)| source == id));
    previewed.sort_unstable();
    // A permanent that adds mana to another's tap is named as well, and nothing else.
    for id in add_mana {
        let permanent = &runner.state().objects[&id];
        let is_beside = others.contains(&permanent.name.as_str())
            || sources
                .iter()
                .any(|(source, _)| permanent.attached_to == Some(AttachTarget::Object(*source)));
        let mut triggers = permanent.trigger_definitions.iter_all();
        assert!(
            is_beside && triggers.any(|entry| entry.definition().mode == TriggerMode::TapsForMana),
            "the preview names {} from {sources:?} beside {others:?}",
            permanent.name
        );
    }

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

/// Casts a spell with {X} in its cost beside `others` and announces `choose` of the
/// largest X on offer. The largest X, and whether the spell was then paid without
/// another question; the error when X isn't accepted.
fn cast_for_x(
    db: &CardDatabase,
    others: &[&'static str],
    sources: &[&'static str],
    spell: &str,
    choose: impl Fn(u32) -> u32,
) -> (u32, Result<bool, String>) {
    let (mut runner, _, action) = board(db, others, sources, spell);
    let asked = runner.act(action).expect("the spell can be cast");
    let WaitingFor::ChooseXValue { min, max, .. } = asked.waiting_for else {
        panic!("X is announced first: {:?}", asked.waiting_for);
    };
    assert_eq!(min, 0, "X = 0 is always possible");
    let paid = runner
        .act(GameAction::ChooseX { value: choose(max) })
        .map(|after| matches!(after.waiting_for, WaitingFor::Priority { .. }))
        .map_err(|error| format!("{error:?}"));
    (max, paid)
}

/// The largest X on offer is the largest that can be paid: it counts all the mana
/// that each source adds, and a multiplier only for the sources that it names.
#[test]
fn the_largest_x_counts_all_the_mana_that_the_sources_add() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let rows: &[(Names, Names, &str, u32)] = &[
        // Genesis Wave costs {X}{G}{G}{G}.
        (&[], &["Forest"; 8], "Genesis Wave", 5),
        (&["Mana Reflection"], &["Forest"; 8], "Genesis Wave", 13),
        (&["Nyxbloom Ancient"], &["Forest"; 8], "Genesis Wave", 21),
        // Two basic lands make six mana, two creatures two.
        (
            &["Virtue of Strength"],
            &["Forest", "Forest", "Elvish Mystic", "Elvish Mystic"],
            "Genesis Wave",
            5,
        ),
        // One of a Forest's mana pays for the Signet, which adds four.
        (
            &["Mana Reflection"],
            &["Forest", "Forest", "Selesnya Signet"],
            "Genesis Wave",
            4,
        ),
        // {X}{X}
        (&["Mana Reflection"], &["Forest"; 3], "Walking Ballista", 3),
        (&["Nyxbloom Ancient"], &["Forest"], "Walking Ballista", 1),
        // {X}{G}{U}
        (
            &["Mana Reflection"],
            &["Forest", "Island", "Sol Ring"],
            "Hydroid Krasis",
            6,
        ),
        // Triggered mana abilities: for lands, for Swamps ({X}{B}{B}), for both at once.
        (
            &["Zendikar Resurgent"],
            &["Forest", "Forest", "Forest", "Elvish Mystic"],
            "Genesis Wave",
            4,
        ),
        (
            &["Crypt Ghast"],
            &["Swamp", "Swamp", "Wastes"],
            "Exsanguinate",
            3,
        ),
        (
            &["Zendikar Resurgent", "Mana Reflection"],
            &["Forest", "Forest"],
            "Genesis Wave",
            3,
        ),
        // Forsaken Monument: "Whenever you tap a permanent for {C}, add an additional
        // {C}." Nothing for green mana, and nothing for the Brushland that has to give {G}.
        (
            &["Forsaken Monument"],
            &["Forest", "Forest", "Forest", "Forest"],
            "Genesis Wave",
            1,
        ),
        (
            &["Forsaken Monument"],
            &["Forest", "Forest", "Forest", "Wastes", "Sol Ring"],
            "Genesis Wave",
            5,
        ),
        (
            &["Forsaken Monument"],
            &["Forest", "Forest", "Brushland", "Brushland"],
            "Genesis Wave",
            2,
        ),
        // Regal Behemoth: "... while you're the monarch, add an additional one mana of
        // any color." Nobody is.
        (
            &["Regal Behemoth"],
            &["Forest", "Forest", "Forest", "Forest"],
            "Genesis Wave",
            1,
        ),
    ];
    for &(others, sources, spell, largest) in rows {
        let board = format!("{spell} from {sources:?} beside {others:?}");
        let (max, paid) = cast_for_x(db, others, sources, spell, |max| max);
        assert_eq!((max, paid), (largest, Ok(true)), "{board}");
        let (_, zero) = cast_for_x(db, others, sources, spell, |_| 0);
        assert_eq!(zero, Ok(true), "X = 0 for {board}");
        let (_, more) = cast_for_x(db, others, sources, spell, |max| max + 1);
        assert!(more.is_err(), "one more is refused for {board}");
    }
}

/// Skeletal Scrying: "As an additional cost to cast this spell, exile X cards from your
/// graveyard." Eight mana beside Mana Reflection don't make X larger than the graveyard.
#[test]
fn a_graveyard_limits_x_however_much_mana_there_is() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let mut scenario = GameScenario::new();
    for name in ["Forest", "Island"] {
        scenario.add_real_card(P0, name, Zone::Graveyard, db);
    }
    let swamps = ["Swamp"; 4];
    let (mut runner, _, action) = board_in(
        scenario,
        db,
        &["Mana Reflection"],
        &swamps,
        "Skeletal Scrying",
    );
    let asked = runner.act(action).expect("the spell can be cast");
    let WaitingFor::ChooseXValue { max, .. } = asked.waiting_for else {
        panic!("X is announced first: {:?}", asked.waiting_for);
    };
    assert_eq!(max, 2);
}

/// Beside Zendikar Resurgent or Mirari's Wake a land adds two mana of one type. Which
/// type a land with several gives depends on what the others can give, whatever
/// their order on the battlefield.
#[test]
fn a_land_that_adds_a_second_mana_gives_the_color_that_the_others_lack() {
    if shared_card_db().is_none() {
        return;
    }
    let rows: &[(&str, Names, usize)] = &[
        // {G}{W}
        ("Watchwolf", &["Savannah", "Plains"], 2),
        ("Watchwolf", &["Plains", "Savannah"], 2),
        // {1}{G}{W}
        ("Loxodon Smiter", &["Savannah", "Plains"], 1),
        // {G}{G}{W}: {G}{G} and {W}{W}, although {W}{W} would be of use twice.
        ("Congregation at Dawn", &["Savannah", "Plains"], 1),
        // {G}{W}{U}
        ("Angus Mackenzie", &["Tundra", "Savannah", "Plains"], 3),
    ];
    for others in [&["Zendikar Resurgent"][..], &["Mirari's Wake"]] {
        for &(spell, sources, floating) in rows {
            let Some(paid) = cast(others, sources, spell) else {
                return;
            };
            let tapped = sources.to_vec();
            assert_eq!(paid, Paid { tapped, floating }, "{spell} beside {others:?}");
        }
    }
}

/// Fertile Ground: "Whenever enchanted land is tapped for mana, its controller adds an
/// additional one mana of any color." The color is the one that no other source gives.
#[test]
fn the_color_that_an_aura_adds_is_the_one_that_the_others_lack() {
    // {G}{W}{U}: a Pilgrim gives {W} only, so the Aura's mana has to be {U}.
    for (others, sources, floating) in [
        (
            &[][..],
            &["Avacyn's Pilgrim", "Forest+Fertile Ground"][..],
            0,
        ),
        (
            &["Mirari's Wake"],
            &["Avacyn's Pilgrim", "Forest+Fertile Ground"],
            1,
        ),
        (&["Mirari's Wake"], &["Plains", "Forest+Fertile Ground"], 2),
    ] {
        let Some(paid) = cast(others, sources, "Angus Mackenzie") else {
            return;
        };
        let tapped = sources.to_vec();
        assert_eq!(paid, Paid { tapped, floating }, "beside {others:?}");
    }
}

/// Mana from a trigger saves a tap: Badgermole Cub adds {G} when a creature is tapped for
/// mana, Crypt Ghast {B} for a Swamp, and Zendikar Resurgent one more for a land. A
/// source that the card doesn't name adds what it always did.
#[test]
fn mana_from_a_trigger_counts_for_the_sources_that_the_card_names() {
    let rows: &[(Names, Names, &str, Names, usize)] = &[
        // {1}{G}
        (
            &["Badgermole Cub"],
            &["Elvish Mystic", "Elvish Mystic"],
            "Grizzly Bears",
            &["Elvish Mystic"],
            0,
        ),
        (
            &["Badgermole Cub"],
            &["Forest", "Forest"],
            "Grizzly Bears",
            &["Forest", "Forest"],
            0,
        ),
        (
            &["Zendikar Resurgent"],
            &["Forest", "Forest"],
            "Grizzly Bears",
            &["Forest"],
            0,
        ),
        // {1}{B}
        (
            &["Crypt Ghast"],
            &["Swamp", "Swamp"],
            "Walking Corpse",
            &["Swamp"],
            0,
        ),
        (
            &["Crypt Ghast"],
            &["Forest", "Swamp", "Forest"],
            "Walking Corpse",
            &["Swamp"],
            0,
        ),
        // {4}{G}{G}: three Forests with two mana each.
        (
            &["Mirari's Wake"],
            &["Forest"; 5],
            "Craw Wurm",
            &["Forest"; 3],
            0,
        ),
    ];
    for &(others, sources, spell, tapped, floating) in rows {
        let Some(paid) = cast(others, sources, spell) else {
            return;
        };
        let tapped = tapped.to_vec();
        assert_eq!(paid, Paid { tapped, floating }, "{spell} beside {others:?}");
    }
}
