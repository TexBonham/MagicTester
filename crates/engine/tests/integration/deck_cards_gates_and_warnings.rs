//! Cards of the five Commander decks, each played with its whole text: the faulty cards around
//! Gates (Talon Gates of Madara, Planar Nexus, Gate Colossus), the two cards that share Gate
//! Colossus' fault (Sproutback Trudge; Syrix, Carrier of the Flame), and the cards that the app
//! warned about although they work (Omnath, Locus of All; The Wandering Minstrel; Moment's Peace;
//! Ugin, the Spirit Dragon; Sylvan Primordial; Mana Reflection).

use std::collections::{BTreeMap, BTreeSet};

use engine::game::combat::AttackTarget;
use engine::game::coverage::card_face_coverage;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::confirmed_misparse::ConfirmedMisparses;
use engine::types::counter::CounterType;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::ManaType::{self, Black, Blue, Colorless, Green, Red, White};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

use crate::support::deck_play::{
    activate, can_cast, cast, library, mana_pool, pass_until, play_land, power_toughness, settle,
    tap_for_mana, tapped, zone, Answers, Table,
};
use crate::support::shared_card_db;

const P2: PlayerId = PlayerId(2);

const NONBASIC_LAND_TYPES: [&str; 12] = [
    "Cave",
    "Desert",
    "Gate",
    "Lair",
    "Locus",
    "Mine",
    "Planet",
    "Power-Plant",
    "Sphere",
    "Tower",
    "Town",
    "Urza's",
];

fn subtypes(runner: &GameRunner, id: ObjectId) -> BTreeSet<&str> {
    runner.state().objects[&id]
        .card_types
        .subtypes
        .iter()
        .map(String::as_str)
        .collect()
}

fn named(runner: &GameRunner, name: &str) -> ObjectId {
    runner
        .state()
        .battlefield
        .iter()
        .copied()
        .find(|id| runner.state().objects[id].name == name)
        .unwrap_or_else(|| panic!("{name} is on the battlefield"))
}

/// Attacks player 1 with `attackers` and returns the creatures that may block.
fn attack(runner: &mut GameRunner, attackers: &[ObjectId]) -> Vec<ObjectId> {
    runner.advance_to_combat();
    let attacks: Vec<_> = attackers
        .iter()
        .map(|&attacker| (attacker, AttackTarget::Player(P1)))
        .collect();
    runner.declare_attackers(&attacks).expect("a legal attack");
    settle(runner, &mut Answers::default());
    for _ in 0..4 {
        if let WaitingFor::DeclareBlockers {
            valid_blocker_ids, ..
        } = &runner.state().waiting_for
        {
            return valid_blocker_ids.clone();
        }
        runner.pass_both_players();
    }
    panic!("no block prompt: {:?}", runner.state().waiting_for);
}

// ------------------------------------------------------------------ warnings

/// None of these cards is warned about: the parse is complete and no row calls it wrong.
#[test]
fn played_cards_carry_no_warning() {
    let db = shared_card_db().expect("the fixture loads");
    for name in [
        "Gate Colossus",
        "Mana Reflection",
        "Moment's Peace",
        "Omnath, Locus of All",
        "Planar Nexus",
        "Sproutback Trudge",
        "Sylvan Primordial",
        "Talon Gates of Madara",
        "The Wandering Minstrel",
        "Ugin, the Spirit Dragon",
    ] {
        let face = db.get_face_by_name(name).expect(name);
        let coverage = card_face_coverage(face);
        assert!(
            coverage.is_supported(),
            "{name}: {:?}",
            coverage.gap_handlers()
        );
        assert_eq!(face.metadata.confirmed_misparse, None, "{name}");
        assert!(
            ConfirmedMisparses::committed()
                .get(&name.to_lowercase())
                .is_none(),
            "{name}"
        );
    }
}

// ----------------------------------------------------- Talon Gates of Madara

#[test]
fn talon_gates_phases_out_only_a_chosen_target() {
    for take in [false, true] {
        let mut table = Table::new(2);
        let gates = table.hand(P0, "Talon Gates of Madara");
        let mine = table.battlefield(P0, "Grizzly Bears");
        let theirs = table.battlefield(P1, "Craw Wurm");
        let mut runner = table.start();
        let targets = if take { vec![theirs] } else { vec![] };
        let mut answers = Answers::targeting(&targets);
        play_land(&mut runner, gates, &mut answers);
        assert_eq!(answers.count("TriggerTargetSelection"), 1);
        let out = |id: ObjectId| runner.state().objects[&id].is_phased_out();
        assert!(!out(mine), "target chosen: {take}");
        assert_eq!(out(theirs), take);
    }
}

#[test]
fn talon_gates_makes_mana_and_comes_from_the_hand_for_four() {
    let mut table = Table::new(2);
    let gates = table.battlefield(P0, "Talon Gates of Madara");
    let other = table.hand(P0, "Talon Gates of Madara");
    let bear = table.battlefield(P0, "Grizzly Bears");
    table.mana(P0, &[(Colorless, 5)]);
    let mut runner = table.start();

    // {1}, {T}: one mana of any color.
    activate(
        &mut runner,
        gates,
        1,
        &mut Answers {
            mana: vec![Blue],
            ..Default::default()
        },
    );
    assert!(tapped(&runner, gates));
    assert_eq!(
        mana_pool(&runner, P0),
        BTreeMap::from([(Blue, 1), (Colorless, 4)])
    );

    // {4}: from the hand onto the battlefield, where its first ability triggers.
    let mut answers = Answers::targeting(&[bear]);
    activate(&mut runner, other, 2, &mut answers);
    assert_eq!(zone(&runner, other), Zone::Battlefield);
    assert!(runner.state().objects[&bear].is_phased_out());
    assert_eq!(mana_pool(&runner, P0), BTreeMap::from([(Blue, 1)]));

    // {T}: {C}.
    tap_for_mana(&mut runner, other, Some(Colorless));
    assert_eq!(
        mana_pool(&runner, P0),
        BTreeMap::from([(Blue, 1), (Colorless, 1)])
    );
}

// -------------------------------------------------------------- Planar Nexus

#[test]
fn planar_nexus_is_every_nonbasic_land_type_in_every_zone() {
    let mut table = Table::new(2);
    let everywhere: Vec<_> = [
        Zone::Battlefield,
        Zone::Hand,
        Zone::Library,
        Zone::Graveyard,
        Zone::Exile,
    ]
    .into_iter()
    .map(|zone| (zone, table.add(P0, "Planar Nexus", zone)))
    .collect();
    let runner = table.start();
    for (zone, nexus) in everywhere {
        assert_eq!(
            subtypes(&runner, nexus),
            BTreeSet::from(NONBASIC_LAND_TYPES),
            "{zone:?}"
        );
    }
}

#[test]
fn planar_nexus_is_a_gate_a_town_and_each_urza_land() {
    // Gatebreaker Ram gets +1/+1 for each Gate you control.
    let mut table = Table::new(2);
    let ram = table.battlefield(P0, "Gatebreaker Ram");
    let nexus = table.hand(P0, "Planar Nexus");
    let mut runner = table.start();
    assert_eq!(power_toughness(&runner, ram), (2, 2));
    play_land(&mut runner, nexus, &mut Answers::default());
    assert_eq!(power_toughness(&runner, ram), (3, 3));

    // It stands in for both other Urza's lands (ruling).
    for (land, mana) in [
        ("Urza's Mine", 2),
        ("Urza's Power Plant", 2),
        ("Urza's Tower", 3),
    ] {
        for with_nexus in [false, true] {
            let mut table = Table::new(2);
            let land_id = table.battlefield(P0, land);
            if with_nexus {
                table.battlefield(P0, "Planar Nexus");
            }
            let mut runner = table.start();
            tap_for_mana(&mut runner, land_id, None);
            assert_eq!(
                mana_pool(&runner, P0),
                BTreeMap::from([(Colorless, if with_nexus { mana } else { 1 })]),
                "{land}, Planar Nexus: {with_nexus}"
            );
        }
    }

    // The Wandering Minstrel counts it as the fifth Town.
    let mut table = Table::new(2);
    table.battlefield(P0, "The Wandering Minstrel");
    table.battlefield(P0, "Planar Nexus");
    for _ in 0..4 {
        table.battlefield(P0, "Capital City");
    }
    let mut runner = table.start();
    pass_until(&mut runner, Phase::BeginCombat, &mut Answers::default());
    settle(&mut runner, &mut Answers::default());
    named(&runner, "Elemental");
}

#[test]
fn planar_nexus_is_found_as_a_gate_card() {
    let mut table = Table::new(2);
    let spell = table.hand(P0, "Open the Gates");
    let cards = table.library(
        P0,
        &["Urza's Tower", "Planar Nexus", "Island", "Grizzly Bears"],
    );
    table.mana(P0, &[(Green, 1)]);
    let mut runner = table.start();
    let mut answers = Answers::picking(&[cards[1]]);
    cast(&mut runner, spell, &mut answers);
    let search = answers
        .asked
        .iter()
        .find(|asked| asked.prompt == "SearchChoice")
        .expect("the library is searched");
    // A basic land card or a Gate card: not the Tower.
    assert_eq!(
        BTreeSet::from_iter(search.offered.iter().copied()),
        BTreeSet::from([cards[1], cards[2]])
    );
    assert_eq!(zone(&runner, cards[1]), Zone::Hand);
}

#[test]
fn planar_nexus_makes_colorless_or_any_color() {
    let mut table = Table::new(2);
    let first = table.battlefield(P0, "Planar Nexus");
    let second = table.battlefield(P0, "Planar Nexus");
    let mut runner = table.start();
    tap_for_mana(&mut runner, first, Some(Colorless));
    assert_eq!(mana_pool(&runner, P0), BTreeMap::from([(Colorless, 1)]));
    // {1}, {T}: one mana of any color. No nonbasic land type gives it another ability.
    activate(
        &mut runner,
        second,
        1,
        &mut Answers {
            mana: vec![Red],
            ..Default::default()
        },
    );
    assert_eq!(mana_pool(&runner, P0), BTreeMap::from([(Red, 1)]));
}

/// Its types are its own characteristic, so an effect that sets its land type replaces them.
#[test]
fn planar_nexus_under_blood_moon_is_only_a_mountain() {
    let mut table = Table::new(2);
    let nexus = table.battlefield(P0, "Planar Nexus");
    let ram = table.battlefield(P0, "Gatebreaker Ram");
    table.battlefield(P1, "Blood Moon");
    let mut runner = table.start();
    assert_eq!(subtypes(&runner, nexus), BTreeSet::from(["Mountain"]));
    assert_eq!(power_toughness(&runner, ram), (2, 2));
    tap_for_mana(&mut runner, nexus, Some(Red));
    assert_eq!(mana_pool(&runner, P0), BTreeMap::from([(Red, 1)]));
}

// ------------------------------------------------------------- Gate Colossus

#[test]
fn gate_colossus_may_go_from_the_graveyard_on_top_when_a_gate_enters() {
    for (land, accept) in [
        ("Azorius Guildgate", true),
        ("Azorius Guildgate", false),
        ("Planar Nexus", true),
    ] {
        let mut table = Table::new(2);
        let colossus = table.add(P0, "Gate Colossus", Zone::Graveyard);
        table.library(P0, &["Island"]);
        let gate = table.hand(P0, land);
        let mut runner = table.start();
        let mut answers = Answers {
            accept,
            ..Default::default()
        };
        play_land(&mut runner, gate, &mut answers);
        assert_eq!(answers.count("OptionalEffectChoice"), 1, "{land}");
        assert_eq!(
            zone(&runner, colossus),
            if accept {
                Zone::Library
            } else {
                Zone::Graveyard
            }
        );
        assert_eq!(library(&runner, P0).first() == Some(&colossus), accept);
    }
}

#[test]
fn gate_colossus_triggers_only_in_the_graveyard_and_for_your_gates() {
    // On the battlefield, in the hand or in exile a Gate does nothing for it.
    for from in [Zone::Battlefield, Zone::Hand, Zone::Exile] {
        let mut table = Table::new(2);
        let colossus = table.add(P0, "Gate Colossus", from);
        table.library(P0, &["Island"]);
        let gate = table.hand(P0, "Azorius Guildgate");
        let mut runner = table.start();
        let mut answers = Answers::yes();
        play_land(&mut runner, gate, &mut answers);
        assert_eq!(answers.count("OptionalEffectChoice"), 0, "{from:?}");
        assert_eq!(zone(&runner, colossus), from);
    }
    // Neither does a land without the type, or an opponent's Gate.
    for (owner, land) in [(P0, "Forest"), (P1, "Azorius Guildgate")] {
        let mut table = Table::new(2);
        let colossus = table.add(owner, "Gate Colossus", Zone::Graveyard);
        let land_id = table.hand(P0, land);
        let mut runner = table.start();
        let mut answers = Answers::yes();
        play_land(&mut runner, land_id, &mut answers);
        assert_eq!(zone(&runner, land_id), Zone::Battlefield);
        assert_eq!(answers.count("OptionalEffectChoice"), 0, "{land}");
        assert_eq!(zone(&runner, colossus), Zone::Graveyard);
    }
}

/// "From your graveyard": returned to the battlefield in response, it stays there.
#[test]
fn gate_colossus_that_left_the_graveyard_stays_where_it_is() {
    let mut table = Table::new(2);
    let colossus = table.add(P0, "Gate Colossus", Zone::Graveyard);
    let island = table.library(P0, &["Island"]);
    let gate = table.hand(P0, "Azorius Guildgate");
    let recovery = table.hand(P0, "Miraculous Recovery");
    table.mana(P0, &[(White, 5)]);
    let mut runner = table.start();
    let card_id = runner.state().objects[&gate].card_id;
    runner
        .act(GameAction::PlayLand {
            object_id: gate,
            card_id,
        })
        .expect("the Gate is played");
    assert_eq!(runner.state().stack.len(), 1, "the trigger waits");
    let mut answers = Answers {
        accept: true,
        ..Answers::targeting(&[colossus])
    };
    cast(&mut runner, recovery, &mut answers);
    assert_eq!(zone(&runner, recovery), Zone::Graveyard);
    assert_eq!(zone(&runner, colossus), Zone::Battlefield);
    assert_eq!(power_toughness(&runner, colossus), (9, 9));
    assert_eq!(library(&runner, P0), island);
}

#[test]
fn gate_colossus_costs_less_for_gates_and_small_creatures_cannot_block_it() {
    let mut table = Table::new(2);
    let colossus = table.hand(P0, "Gate Colossus");
    for _ in 0..2 {
        table.battlefield(P0, "Azorius Guildgate");
    }
    table.battlefield(P0, "Planar Nexus");
    table.mana(P0, &[(White, 5)]);
    let mut runner = table.start();
    cast(&mut runner, colossus, &mut Answers::default());
    assert_eq!(zone(&runner, colossus), Zone::Battlefield);
    assert_eq!(mana_pool(&runner, P0), BTreeMap::new());

    let mut table = Table::new(2);
    let colossus = table.battlefield(P0, "Gate Colossus");
    table.battlefield(P1, "Grizzly Bears");
    let giant = table.battlefield(P1, "Hill Giant");
    let mut runner = table.start();
    assert_eq!(attack(&mut runner, &[colossus]), [giant]);
}

// ------------------------------- Sproutback Trudge; Syrix, Carrier of the Flame

/// Player 0 gains `life` in the main phase and reaches the end step with `forests` lands to
/// pay with and Sproutback Trudge in `from`.
fn trudge_at_end_step(
    from: Zone,
    life: bool,
    forests: usize,
    accept: bool,
) -> (GameRunner, ObjectId, Answers) {
    let mut table = Table::new(2);
    let trudge = table.add(P0, "Sproutback Trudge", from);
    let nourish = table.hand(P0, "Nourish");
    for _ in 0..forests {
        table.battlefield(P0, "Forest");
    }
    table.mana(P0, &[(Green, 2)]);
    let mut runner = table.start();
    if life {
        cast(&mut runner, nourish, &mut Answers::default());
        assert_eq!(runner.life(P0), 26);
    }
    let mut answers = Answers {
        accept,
        ..Default::default()
    };
    pass_until(&mut runner, Phase::End, &mut answers);
    settle(&mut runner, &mut answers);
    (runner, trudge, answers)
}

#[test]
fn sproutback_trudge_may_be_cast_from_the_graveyard_at_your_end_step() {
    // {7}{G}{G} less the six life gained: {1}{G}{G}, from three Forests.
    let (runner, trudge, answers) = trudge_at_end_step(Zone::Graveyard, true, 3, true);
    assert_eq!(
        answers.count("GraveyardPaidCastChoice"),
        1,
        "{:?}",
        answers.asked
    );
    assert_eq!(zone(&runner, trudge), Zone::Battlefield);
    assert_eq!(power_toughness(&runner, trudge), (9, 7));
    assert!(runner
        .state()
        .battlefield
        .iter()
        .all(|id| runner.state().objects[id].name != "Forest" || tapped(&runner, *id)));

    let (runner, trudge, _) = trudge_at_end_step(Zone::Graveyard, true, 3, false);
    assert_eq!(zone(&runner, trudge), Zone::Graveyard);
}

#[test]
fn sproutback_trudge_needs_life_gained_and_the_graveyard() {
    for (from, life) in [
        (Zone::Graveyard, false),
        (Zone::Battlefield, true),
        (Zone::Hand, true),
    ] {
        let (runner, trudge, answers) = trudge_at_end_step(from, life, 9, true);
        assert_eq!(answers.asked, [], "{from:?}, life gained: {life}");
        assert_eq!(zone(&runner, trudge), from);
    }
}

#[test]
fn sproutback_trudge_costs_less_for_life_gained() {
    let mut table = Table::new(2);
    let trudge = table.hand(P0, "Sproutback Trudge");
    let nourish = table.hand(P0, "Nourish");
    table.mana(P0, &[(Green, 5)]);
    let mut runner = table.start();
    assert!(!can_cast(&runner, trudge));
    cast(&mut runner, nourish, &mut Answers::default());
    cast(&mut runner, trudge, &mut Answers::default());
    assert_eq!(zone(&runner, trudge), Zone::Battlefield);
    assert_eq!(mana_pool(&runner, P0), BTreeMap::new());
    assert!(runner.state().objects[&trudge].has_keyword(&Keyword::Trample));
}

#[test]
fn syrix_may_be_cast_from_the_graveyard_when_another_phoenix_dies() {
    for (from, accept, cast_it) in [
        (Zone::Graveyard, true, true),
        (Zone::Graveyard, false, false),
        (Zone::Battlefield, true, false),
    ] {
        let mut table = Table::new(2);
        let syrix = table.add(P0, "Syrix, Carrier of the Flame", from);
        let phoenix = table.battlefield(P0, "Flamewake Phoenix");
        let shock = table.hand(P0, "Shock");
        table.mana(P0, &[(Red, 4), (Black, 1)]);
        let mut runner = table.start();
        let mut answers = Answers {
            accept,
            ..Answers::targeting(&[phoenix])
        };
        cast(&mut runner, shock, &mut answers);
        assert_eq!(zone(&runner, phoenix), Zone::Graveyard);
        assert_eq!(
            answers.count("GraveyardPaidCastChoice"),
            usize::from(from == Zone::Graveyard && accept),
            "{from:?}: {:?}",
            answers.asked
        );
        assert_eq!(
            zone(&runner, syrix),
            if cast_it { Zone::Battlefield } else { from }
        );
        // Its cost is paid: {2}{B}{R}.
        let left: usize = mana_pool(&runner, P0).values().sum();
        assert_eq!(left, if cast_it { 0 } else { 4 });
    }
}

/// It must be in the graveyard already when the other Phoenix dies (ruling).
#[test]
fn syrix_dying_with_another_phoenix_is_not_cast() {
    let mut table = Table::new(2);
    let syrix = table.battlefield(P0, "Syrix, Carrier of the Flame");
    let phoenix = table.battlefield(P0, "Flamewake Phoenix");
    let wrath = table.hand(P0, "Day of Judgment");
    // {2}{W}{W} for the sweeper; {2}{B}{R} for Syrix would be left.
    table.mana(P0, &[(White, 4), (Red, 3), (Black, 3)]);
    let mut runner = table.start();
    let mut answers = Answers::yes();
    cast(&mut runner, wrath, &mut answers);
    assert_eq!(zone(&runner, phoenix), Zone::Graveyard);
    assert_eq!(zone(&runner, syrix), Zone::Graveyard);
    assert_eq!(answers.asked, []);
    assert_eq!(mana_pool(&runner, P0).values().sum::<usize>(), 6);
}

// ------------------------------------------------------ Omnath, Locus of All

/// Player 0 draws a Forest for the turn and reaches the first main phase with `top` on top.
fn omnath_looks_at(top: &str, answers: &mut Answers) -> (GameRunner, ObjectId) {
    let mut table = Table::new(2);
    table.scenario.at_phase(Phase::Upkeep);
    table.battlefield(P0, "Omnath, Locus of All");
    let cards = table.library(P0, &["Forest", top, "Island"]);
    let mut runner = table.start();
    pass_until(&mut runner, Phase::PreCombatMain, answers);
    settle(&mut runner, answers);
    assert_eq!(zone(&runner, cards[0]), Zone::Hand);
    (runner, cards[1])
}

#[test]
fn omnath_adds_three_mana_for_a_card_with_three_colored_symbols() {
    for (top, mana) in [
        // {R}{R}{R}; {R/G}{R/G}{R/G}; {5}{U}{R}{G}: any combination of its colors.
        ("Ball Lightning", vec![Red, Red, Red]),
        ("Boggart Ram-Gang", vec![Red, Green, Red]),
        ("Maelstrom Wanderer", vec![Blue, Red, Green]),
        ("Maelstrom Wanderer", vec![Green, Green, Blue]),
    ] {
        let mut answers = Answers {
            mana: mana.clone(),
            ..Answers::yes()
        };
        let (runner, card) = omnath_looks_at(top, &mut answers);
        assert_eq!(answers.count("OptionalEffectChoice"), 1, "{top}");
        assert_eq!(zone(&runner, card), Zone::Hand, "{top}");
        let mut wanted: BTreeMap<ManaType, usize> = BTreeMap::new();
        for kind in mana {
            *wanted.entry(kind).or_default() += 1;
        }
        assert_eq!(mana_pool(&runner, P0), wanted, "{top}");
    }
}

#[test]
fn omnath_puts_the_card_into_the_hand_without_mana_otherwise() {
    // {1}{G/W}{G/W}; {3}{C}{C}{C}, whose symbols aren't colored; a land.
    for top in ["Kitchen Finks", "Echoes of Eternity", "Forest"] {
        let mut answers = Answers::yes();
        let (runner, card) = omnath_looks_at(top, &mut answers);
        assert_eq!(answers.count("OptionalEffectChoice"), 0, "{top}");
        assert_eq!(zone(&runner, card), Zone::Hand, "{top}");
        assert_eq!(mana_pool(&runner, P0), BTreeMap::new(), "{top}");
    }
    let mut answers = Answers::default();
    let (runner, card) = omnath_looks_at("Ball Lightning", &mut answers);
    assert_eq!(answers.count("OptionalEffectChoice"), 1);
    assert_eq!(zone(&runner, card), Zone::Hand);
    assert_eq!(mana_pool(&runner, P0), BTreeMap::new());
}

#[test]
fn omnath_turns_unspent_mana_black() {
    for (with_omnath, left) in [
        (true, BTreeMap::from([(Black, 3)])),
        (false, BTreeMap::new()),
    ] {
        let mut table = Table::new(2);
        if with_omnath {
            table.battlefield(P0, "Omnath, Locus of All");
        }
        table.mana(P0, &[(Red, 2), (Green, 1)]);
        let mut runner = table.start();
        pass_until(&mut runner, Phase::PostCombatMain, &mut Answers::default());
        assert_eq!(mana_pool(&runner, P0), left);
    }
}

// ----------------------------------------------------- The Wandering Minstrel

const MINSTREL: &str = "The Wandering Minstrel";

/// Player 0 plays `land` beside a Minstrel of `owner`. `first` is the replacement effect to apply
/// first: 0 the Minstrel's, 1 the land's own.
fn minstrel_land(owner: PlayerId, land: &str, first: usize) -> (GameRunner, ObjectId, Answers) {
    let mut table = Table::new(2);
    table.battlefield(owner, MINSTREL);
    let land = table.hand(P0, land);
    let mut runner = table.start();
    let mut answers = Answers {
        replacement: first,
        ..Default::default()
    };
    play_land(&mut runner, land, &mut answers);
    assert_eq!(zone(&runner, land), Zone::Battlefield);
    (runner, land, answers)
}

#[test]
fn minstrel_lets_your_lands_enter_untapped() {
    // The player orders the two effects, so a tapped land may enter either way (ruling).
    for (first, enters_tapped) in [(0, true), (1, false)] {
        let (runner, land, answers) = minstrel_land(P0, "Azorius Guildgate", first);
        assert_eq!(answers.count("ReplacementChoice"), 1);
        assert_eq!(tapped(&runner, land), enters_tapped);
    }
    // A shock land without paying life.
    let (runner, land, _) = minstrel_land(P0, "Breeding Pool", 1);
    assert!(!tapped(&runner, land));
    assert_eq!(runner.life(P0), 20);
    // An opponent's Minstrel does nothing for you.
    let (runner, land, answers) = minstrel_land(P1, "Azorius Guildgate", 1);
    assert_eq!(answers.count("ReplacementChoice"), 0);
    assert!(tapped(&runner, land));
}

/// Put onto the battlefield tapped by an effect, it always enters untapped (ruling).
#[test]
fn minstrel_untaps_a_land_that_an_effect_puts_onto_the_battlefield_tapped() {
    for with_minstrel in [true, false] {
        let mut table = Table::new(2);
        if with_minstrel {
            table.battlefield(P0, MINSTREL);
        }
        let farseek = table.hand(P0, "Farseek");
        let cards = table.library(P0, &["Island", "Grizzly Bears"]);
        table.mana(P0, &[(Green, 2)]);
        let mut runner = table.start();
        cast(&mut runner, farseek, &mut Answers::picking(&cards[..1]));
        assert_eq!(zone(&runner, cards[0]), Zone::Battlefield);
        assert_eq!(tapped(&runner, cards[0]), !with_minstrel);
    }
}

#[test]
fn minstrel_counts_towns() {
    for towns in [4usize, 5] {
        let mut table = Table::new(2);
        let minstrel = table.battlefield(P0, MINSTREL);
        for _ in 0..towns {
            table.battlefield(P0, "Capital City");
        }
        table.battlefield(P0, "Forest");
        let bear = table.battlefield(P0, "Grizzly Bears");
        let theirs = table.battlefield(P1, "Grizzly Bears");
        table.mana(
            P0,
            &[
                (White, 1),
                (Blue, 1),
                (Black, 1),
                (Red, 1),
                (Green, 1),
                (Colorless, 3),
            ],
        );
        let mut runner = table.start();
        activate(&mut runner, minstrel, 0, &mut Answers::default());
        let size = 2 + i32::try_from(towns).unwrap();
        assert_eq!(power_toughness(&runner, bear), (size, size));
        assert_eq!(power_toughness(&runner, minstrel), (1, 3));
        assert_eq!(power_toughness(&runner, theirs), (2, 2));

        let before = runner.state().battlefield.len();
        pass_until(&mut runner, Phase::BeginCombat, &mut Answers::default());
        settle(&mut runner, &mut Answers::default());
        let made = runner.state().battlefield.len() - before;
        assert_eq!(made, usize::from(towns == 5), "{towns} Towns");
        if made == 1 {
            let token = named(&runner, "Elemental");
            let object = &runner.state().objects[&token];
            assert!(object.is_token);
            assert_eq!(object.color.len(), 5);
            assert!(subtypes(&runner, token).contains("Elemental"));
            assert_eq!(power_toughness(&runner, token), (2, 2));
        }
    }
}

// ------------------------------------------------------------ Moment's Peace

#[test]
fn moments_peace_prevents_all_combat_damage_from_hand_and_from_the_graveyard() {
    // {1}{G}; flashback {2}{G}, then it is exiled.
    for (from, mana, after) in [
        (Zone::Hand, 2, Zone::Graveyard),
        (Zone::Graveyard, 3, Zone::Exile),
    ] {
        let mut table = Table::new(2);
        let peace = table.add(P0, "Moment's Peace", from);
        let blocked = table.battlefield(P0, "Craw Wurm");
        let unblocked = table.battlefield(P0, "Hill Giant");
        let blocker = table.battlefield(P1, "Hill Giant");
        table.mana(P0, &[(Green, mana)]);
        let mut runner = table.start();
        cast(&mut runner, peace, &mut Answers::default());
        assert_eq!(zone(&runner, peace), after);
        assert_eq!(mana_pool(&runner, P0), BTreeMap::new());

        assert_eq!(attack(&mut runner, &[blocked, unblocked]), [blocker]);
        runner.declare_blockers(&[(blocker, blocked)]).unwrap();
        pass_until(&mut runner, Phase::PostCombatMain, &mut Answers::default());
        assert_eq!(runner.life(P1), 20);
        assert_eq!(zone(&runner, blocker), Zone::Battlefield);
    }
}

// --------------------------------------------------- Ugin, the Spirit Dragon

const UGIN: &str = "Ugin, the Spirit Dragon";

fn loyalty(runner: &GameRunner, id: ObjectId) -> Option<u32> {
    runner.state().objects[&id].loyalty(Reader::Outside)
}

#[test]
fn ugin_deals_three_damage_to_any_target() {
    for at_creature in [false, true] {
        let mut table = Table::new(2);
        let ugin = table.battlefield(P0, UGIN);
        let giant = table.battlefield(P1, "Hill Giant");
        let mut runner = table.start();
        let target = if at_creature {
            TargetRef::Object(giant)
        } else {
            TargetRef::Player(P1)
        };
        activate(
            &mut runner,
            ugin,
            0,
            &mut Answers {
                targets: vec![target],
                ..Default::default()
            },
        );
        assert_eq!(loyalty(&runner, ugin), Some(9));
        assert_eq!(runner.life(P1), if at_creature { 20 } else { 17 });
        assert_eq!(
            zone(&runner, giant),
            if at_creature {
                Zone::Graveyard
            } else {
                Zone::Battlefield
            }
        );
    }
}

#[test]
fn ugin_exiles_each_colored_permanent_with_mana_value_x_or_less() {
    let mut table = Table::new(2);
    let ugin = table.battlefield(P0, UGIN);
    let exiled = [
        table.battlefield(P0, "Llanowar Elves"),
        table.battlefield(P1, "Grizzly Bears"),
        table.battlefield(P1, "Blood Moon"),
    ];
    let stays = [
        ugin,
        table.battlefield(P1, "Hill Giant"), // mana value 4
        table.battlefield(P1, "Sol Ring"),   // colorless
        table.battlefield(P1, "Island"),
    ];
    let mut runner = table.start();
    let mut answers = Answers {
        x: 3,
        ..Default::default()
    };
    activate(&mut runner, ugin, 1, &mut answers);
    assert_eq!(answers.count("ChooseXValue"), 1);
    assert_eq!(loyalty(&runner, ugin), Some(4));
    assert_eq!(exiled.map(|id| zone(&runner, id)), [Zone::Exile; 3]);
    assert_eq!(stays.map(|id| zone(&runner, id)), [Zone::Battlefield; 4]);
}

#[test]
fn ugin_gains_seven_draws_seven_and_puts_down_up_to_seven_permanents() {
    let mut table = Table::new(2);
    let ugin = table.battlefield(P0, UGIN);
    table.scenario.with_counter(ugin, CounterType::Loyalty, 10);
    let shock = table.hand(P0, "Shock");
    let put = ["Grizzly Bears", "Sol Ring", "Island"].map(|name| table.hand(P0, name));
    let drawn = table.library(P0, &["Forest"; 8]);
    let mut runner = table.start();
    let before = loyalty(&runner, ugin).expect("a planeswalker");
    assert!(before >= 10, "enough loyalty, got {before}");
    let mut answers = Answers::picking(&put);
    activate(&mut runner, ugin, 2, &mut answers);
    assert_eq!(runner.life(P0), 27);
    assert!(drawn[..7].iter().all(|id| zone(&runner, *id) == Zone::Hand));
    assert_eq!(zone(&runner, drawn[7]), Zone::Library);
    assert_eq!(put.map(|id| zone(&runner, id)), [Zone::Battlefield; 3]);
    // The cards just drawn may be put down too, an instant may not.
    let offered = &answers.asked.last().expect("a choice of cards").offered;
    assert!(offered.contains(&drawn[0]) && !offered.contains(&shock));
    assert_eq!(zone(&runner, shock), Zone::Hand);
}

// --------------------------------------------------------- Sylvan Primordial

#[test]
fn sylvan_primordial_destroys_one_permanent_of_each_opponent() {
    let mut table = Table::new(3);
    let primordial = table.hand(P0, "Sylvan Primordial");
    let ring = table.battlefield(P1, "Sol Ring");
    let island = table.battlefield(P1, "Island");
    table.battlefield(P1, "Grizzly Bears");
    let stone = table.battlefield(P2, "Mind Stone");
    table.battlefield(P0, "Swamp");
    let cards = table.library(P0, &["Island", "Forest", "Tropical Island", "Forest"]);
    table.mana(P0, &[(Green, 7)]);
    let mut runner = table.start();
    let mut answers = Answers {
        picks: vec![cards[1], cards[2], cards[3]],
        ..Answers::targeting(&[ring, stone])
    };
    cast(&mut runner, primordial, &mut answers);

    // One slot for each opponent, with that player's noncreature permanents only.
    let slots: BTreeSet<BTreeSet<ObjectId>> = answers
        .asked
        .iter()
        .filter(|asked| asked.prompt == "TriggerTargetSelection")
        .map(|asked| asked.offered.iter().copied().collect())
        .collect();
    assert_eq!(
        slots,
        BTreeSet::from([BTreeSet::from([ring, island]), BTreeSet::from([stone])])
    );
    assert_eq!(zone(&runner, ring), Zone::Graveyard);
    assert_eq!(zone(&runner, stone), Zone::Graveyard);
    assert_eq!(zone(&runner, island), Zone::Battlefield);

    // Two were destroyed: up to two Forest cards, a dual land among them, enter tapped.
    let search = answers
        .asked
        .iter()
        .find(|asked| asked.prompt == "SearchChoice")
        .expect("one search");
    assert_eq!(
        BTreeSet::from_iter(search.offered.iter().copied()),
        BTreeSet::from([cards[1], cards[2], cards[3]])
    );
    assert_eq!(answers.count("SearchChoice"), 1);
    for forest in &cards[1..3] {
        assert_eq!(zone(&runner, *forest), Zone::Battlefield);
        assert!(tapped(&runner, *forest));
    }
    assert_eq!(zone(&runner, cards[3]), Zone::Library);
}

/// A permanent that isn't destroyed gives no Forest (ruling).
#[test]
fn sylvan_primordial_counts_only_destroyed_permanents() {
    let mut table = Table::new(3);
    let primordial = table.hand(P0, "Sylvan Primordial");
    let relic = table.battlefield(P1, "Darksteel Relic");
    let ring = table.battlefield(P2, "Sol Ring");
    let cards = table.library(P0, &["Forest", "Forest"]);
    table.mana(P0, &[(Green, 7)]);
    let mut runner = table.start();
    let mut answers = Answers {
        picks: cards.clone(),
        ..Answers::targeting(&[relic, ring])
    };
    cast(&mut runner, primordial, &mut answers);
    assert_eq!(zone(&runner, relic), Zone::Battlefield);
    assert_eq!(zone(&runner, ring), Zone::Graveyard);
    let found = cards
        .iter()
        .filter(|id| zone(&runner, **id) == Zone::Battlefield)
        .count();
    assert_eq!(found, 1);
}

#[test]
fn sylvan_primordial_has_reach() {
    let mut table = Table::new(2);
    let flier = table.battlefield(P0, "Air Elemental");
    let primordial = table.battlefield(P1, "Sylvan Primordial");
    table.battlefield(P1, "Hill Giant");
    let mut runner = table.start();
    assert_eq!(attack(&mut runner, &[flier]), [primordial]);
}

// ----------------------------------------------------------- Mana Reflection

const REFLECTION: &str = "Mana Reflection";

#[test]
fn mana_reflection_doubles_the_mana_of_a_permanent_you_tap() {
    for (source, colour, amount) in [
        ("Forest", Green, 2usize),
        ("Tropical Island", Blue, 2),
        ("Tropical Island", Green, 2),
        ("Sol Ring", Colorless, 4),
        ("Llanowar Elves", Green, 2),
        ("Lotus Petal", White, 2),
    ] {
        let mut table = Table::new(2);
        table.battlefield(P0, REFLECTION);
        let source_id = table.battlefield(P0, source);
        let mut runner = table.start();
        tap_for_mana(&mut runner, source_id, Some(colour));
        assert_eq!(
            mana_pool(&runner, P0),
            BTreeMap::from([(colour, amount)]),
            "{source}"
        );
    }
    // Two of them: four times as much (ruling).
    let mut table = Table::new(2);
    table.battlefield(P0, REFLECTION);
    table.battlefield(P0, REFLECTION);
    let forest = table.battlefield(P0, "Forest");
    let mut runner = table.start();
    tap_for_mana(&mut runner, forest, Some(Green));
    assert_eq!(mana_pool(&runner, P0), BTreeMap::from([(Green, 4)]));
}

#[test]
fn mana_reflection_leaves_other_mana_alone() {
    // An opponent's Reflection.
    let mut table = Table::new(2);
    table.battlefield(P1, REFLECTION);
    let forest = table.battlefield(P0, "Forest");
    let mut runner = table.start();
    tap_for_mana(&mut runner, forest, Some(Green));
    assert_eq!(mana_pool(&runner, P0), BTreeMap::from([(Green, 1)]));

    // A mana ability without {T}: Ashnod's Altar.
    let mut table = Table::new(2);
    table.battlefield(P0, REFLECTION);
    let altar = table.battlefield(P0, "Ashnod's Altar");
    let bear = table.battlefield(P0, "Grizzly Bears");
    let mut runner = table.start();
    activate(&mut runner, altar, 0, &mut Answers::picking(&[bear]));
    assert_eq!(zone(&runner, bear), Zone::Graveyard);
    assert_eq!(mana_pool(&runner, P0), BTreeMap::from([(Colorless, 2)]));

    // Mana from an ability that triggers on the tapping: Wild Growth (ruling).
    let mut table = Table::new(2);
    table.battlefield(P0, REFLECTION);
    let forest = table.battlefield(P0, "Forest");
    let growth = table.hand(P0, "Wild Growth");
    table.mana(P0, &[(Green, 1)]);
    let mut runner = table.start();
    cast(&mut runner, growth, &mut Answers::targeting(&[forest]));
    tap_for_mana(&mut runner, forest, Some(Green));
    assert_eq!(mana_pool(&runner, P0), BTreeMap::from([(Green, 3)]));
}
