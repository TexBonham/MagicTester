//! Cards that look at the top of a library, each played with its text: Turntimber Symbiosis,
//! Explore the Vastlands, and cards that share a fault with them. "Put the rest on the bottom"
//! means the looked-at cards that nobody took, also when something else happens in between; "a
//! land card and/or an instant or sorcery card" is one of each kind at most.

use std::collections::BTreeSet;

use engine::ai_support::legal_actions;
use engine::game::combat::AttackTarget;
use engine::game::coverage::card_face_coverage;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, P0, P1};
use engine::game::visibility::filter_state_for_viewer;
use engine::types::ability::{AbilityKind, TargetRef};
use engine::types::actions::GameAction;
use engine::types::confirmed_misparse::ConfirmedMisparses;
use engine::types::counter::CounterType;
use engine::types::events::GameEvent;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::ManaType::{Black, Blue, Colorless, Green, Red, White};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

use crate::support::deck_play::{
    activate, cast, cast_until, library, pass_until, play_land, power_toughness, reloaded, settle,
    settle_until, tapped, zone, Answers, Table,
};
use crate::support::shared_card_db;

const P2: PlayerId = PlayerId(2);

/// The library is now `untouched`, and under it, in any order, the `looked` cards without `taken`.
fn assert_rest_on_the_bottom(
    runner: &GameRunner,
    player: PlayerId,
    looked: &[ObjectId],
    taken: &[ObjectId],
    untouched: &[ObjectId],
) {
    let now = library(runner, player);
    let (top, bottom) = now.split_at(untouched.len());
    assert_eq!(top, untouched, "the cards below the look are on top now");
    let left: BTreeSet<ObjectId> = looked
        .iter()
        .copied()
        .filter(|card| !taken.contains(card))
        .collect();
    assert_eq!(bottom.iter().copied().collect::<BTreeSet<_>>(), left);
    assert_eq!(bottom.len(), left.len());
}

fn has(runner: &GameRunner, id: ObjectId, keywords: &[Keyword]) -> bool {
    keywords
        .iter()
        .all(|keyword| runner.state().objects[&id].has_keyword(keyword))
}

fn plus_counters(runner: &GameRunner, id: ObjectId) -> u32 {
    runner.state().objects[&id]
        .counters(Reader::Outside)
        .get(&CounterType::Plus1Plus1)
        .copied()
        .unwrap_or(0)
}

/// Whether the game refuses these cards as the answer to its question.
fn refuses(runner: &GameRunner, cards: &[ObjectId]) -> bool {
    let mut trial = GameRunner::from_state(runner.state().clone());
    trial
        .act(GameAction::SelectCards {
            cards: cards.to_vec(),
        })
        .is_err()
}

/// The answers that the engine lists for a bot; the game accepts each of them.
fn listed_answers(runner: &GameRunner) -> Vec<Vec<ObjectId>> {
    let listed: Vec<Vec<ObjectId>> = legal_actions(runner.state())
        .into_iter()
        .map(|action| match action {
            GameAction::SelectCards { cards } => cards,
            other => panic!("not an answer to a look: {other:?}"),
        })
        .collect();
    for cards in &listed {
        assert!(!refuses(runner, cards), "{cards:?} is listed but refused");
    }
    listed
}

/// Player 0 attacks player 1 with these creatures and what triggers is resolved.
fn attack(runner: &mut GameRunner, attackers: &[ObjectId], answers: &mut Answers) {
    runner.advance_to_combat();
    let attacks: Vec<_> = attackers
        .iter()
        .map(|&attacker| (attacker, AttackTarget::Player(P1)))
        .collect();
    runner.declare_attackers(&attacks).expect("a legal attack");
    settle(runner, answers);
}

/// None of these cards is warned about: the parse is complete and no row calls it wrong.
#[test]
fn played_cards_carry_no_warning() {
    let db = shared_card_db().expect("the fixture loads");
    for name in [
        "Armored Skyhunter",
        "Benefaction of Rhonas",
        "Break Out",
        "Clone Shell",
        "Explore the Vastlands",
        "Gift of the Gargantuan",
        "Harper Recruiter",
        "In the Presence of Ages",
        "Kaalia, Zenith Seeker",
        "Ojer Kaslem, Deepest Growth",
        "Relentless Pursuit",
        "Temple of Cultivation",
        "Three Tree Battalion",
        "Turntimber Symbiosis",
        "Turntimber, Serpentine Wood",
        "Wandering Archaic",
        "Whiskervale Forerunner",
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

// ------------------------------------------------------ Turntimber Symbiosis

/// Seven cards, the second of them `creature`, and two more below them.
fn turntimber_table(creature: &str, board: &[&str]) -> (GameRunner, ObjectId, Vec<ObjectId>) {
    let mut table = Table::new(2);
    let spell = table.hand(P0, "Turntimber Symbiosis");
    for name in board {
        table.battlefield(P0, name);
    }
    let cards = table.library(
        P0,
        &[
            "Island", creature, "Swamp", "Shock", "Plains", "Forest", "Sol Ring", "Mountain",
            "Wastes",
        ],
    );
    table.mana(P0, &[(Green, 7)]);
    (table.start(), spell, cards)
}

#[test]
fn turntimber_symbiosis_gives_counters_to_a_creature_of_mana_value_three_or_less() {
    for (creature, counters, size) in [
        ("Grizzly Bears", 3, (5, 5)),
        ("Centaur Courser", 3, (6, 6)),
        ("Hill Giant", 0, (3, 3)),
        ("Craw Wurm", 0, (6, 4)),
        // X is 0 in the library, so its mana value is 0.
        ("Walking Ballista", 3, (3, 3)),
    ] {
        let (mut runner, spell, cards) = turntimber_table(creature, &[]);
        let mut answers = Answers::picking(&cards[1..2]);
        cast(&mut runner, spell, &mut answers);
        assert_eq!(zone(&runner, cards[1]), Zone::Battlefield, "{creature}");
        assert_eq!(plus_counters(&runner, cards[1]), counters, "{creature}");
        assert_eq!(power_toughness(&runner, cards[1]), size, "{creature}");
        assert_rest_on_the_bottom(&runner, P0, &cards[..7], &cards[1..2], &cards[7..]);
        // One question, and only the creature may be taken.
        assert_eq!(answers.asked.len(), 1, "{:?}", answers.asked);
        assert_eq!(answers.asked[0].offered, cards[1..2]);
    }
}

/// The card's mana value counts, not that of the creature it enters as a copy of.
#[test]
fn turntimber_symbiosis_reads_the_mana_value_in_the_library() {
    for (creature, copied, counters) in [
        ("Phantasmal Image", "Craw Wurm", 3),
        ("Clone", "Grizzly Bears", 0),
    ] {
        let (mut runner, spell, cards) = turntimber_table(creature, &[copied]);
        let copied = runner.state().battlefield[0];
        let mut answers = Answers {
            accept: true,
            ..Answers::picking(&[cards[1], copied])
        };
        cast(&mut runner, spell, &mut answers);
        assert_eq!(answers.count("CopyTargetChoice"), 1, "{:?}", answers.asked);
        assert_eq!(
            runner.state().objects[&cards[1]].name,
            runner.state().objects[&copied].name
        );
        assert_eq!(plus_counters(&runner, cards[1]), counters, "{creature}");
        assert_rest_on_the_bottom(&runner, P0, &cards[..7], &cards[1..2], &cards[7..]);
    }
}

#[test]
fn turntimber_symbiosis_may_take_nothing() {
    let (mut runner, spell, cards) = turntimber_table("Grizzly Bears", &[]);
    cast(&mut runner, spell, &mut Answers::default());
    assert_rest_on_the_bottom(&runner, P0, &cards[..7], &[], &cards[7..]);
    assert!(runner.state().battlefield.is_empty());
}

/// In the middle of the question the game can be saved, read again and gone back to; a bot is
/// offered only answers that the game accepts; and nobody else learns what the player sees.
#[test]
fn turntimber_symbiosis_can_be_saved_undone_and_answered_by_a_bot() {
    let (mut runner, spell, cards) = turntimber_table("Grizzly Bears", &[]);
    cast_until(&mut runner, spell, "DigChoice", &mut Answers::default());
    let mut before = reloaded(&runner);
    assert_eq!(before.state().waiting_for, runner.state().waiting_for);

    let listed = listed_answers(&runner);
    assert_eq!(listed.len(), 2);
    assert!(listed.contains(&vec![]) && listed.contains(&cards[1..2].to_vec()));

    // Player 1 sees that seven cards are looked at, not which, nor which would get counters.
    let seen = filter_state_for_viewer(runner.state(), P1);
    let prompt = serde_json::to_value(&seen.waiting_for).expect("the prompt is sent");
    assert_eq!(prompt["data"]["cards"], serde_json::json!(vec![0; 7]));
    assert_eq!(prompt["data"]["selectable_cards"], prompt["data"]["cards"]);
    assert_eq!(prompt["data"].get("card_entry_counters"), None);

    // Take nothing, go back, and take the creature after all.
    settle(&mut runner, &mut Answers::default());
    assert_eq!(zone(&runner, cards[1]), Zone::Library);
    settle(&mut before, &mut Answers::picking(&cards[1..2]));
    assert_eq!(plus_counters(&before, cards[1]), 3);
    assert_rest_on_the_bottom(&before, P0, &cards[..7], &cards[1..2], &cards[7..]);
}

#[test]
fn turntimber_serpentine_wood_enters_for_three_life_or_tapped() {
    for (replacement, life, enters_tapped) in [(0, 17, false), (1, 20, true)] {
        let mut table = Table::new(2);
        let card = table.hand(P0, "Turntimber Symbiosis");
        let mut runner = table.start();
        let mut answers = Answers {
            back_face: true,
            replacement,
            ..Default::default()
        };
        play_land(&mut runner, card, &mut answers);
        assert_eq!(zone(&runner, card), Zone::Battlefield);
        assert_eq!(runner.life(P0), life);
        assert_eq!(tapped(&runner, card), enters_tapped);
    }
}

// ----------------------------------------------------- Explore the Vastlands

/// Three players with five cards to look at and one more below them.
fn vastlands_table() -> (GameRunner, ObjectId, [Vec<ObjectId>; 3]) {
    let mut table = Table::new(3);
    let card = table.hand(P0, "Wandering Archaic");
    let libraries = [
        table.library(
            P0,
            &[
                "Forest",
                "Shock",
                "Grizzly Bears",
                "Island",
                "Divination",
                "Swamp",
            ],
        ),
        table.library(
            P1,
            &[
                "Craw Wurm",
                "Divination",
                "Mountain",
                "Lightning Bolt",
                "Sol Ring",
                "Swamp",
            ],
        ),
        table.library(
            P2,
            &[
                "Plains",
                "Craw Wurm",
                "Grizzly Bears",
                "Sol Ring",
                "Wastes",
                "Shock",
            ],
        ),
    ];
    table.mana(P0, &[(Colorless, 3)]);
    (table.start(), card, libraries)
}

fn vastlands(picks: &[ObjectId]) -> Answers {
    Answers {
        back_face: true,
        ..Answers::picking(picks)
    }
}

#[test]
fn explore_the_vastlands_lets_each_player_take_a_land_and_an_instant_or_sorcery() {
    let (mut runner, card, [mine, second, third]) = vastlands_table();
    // Player 0 takes both, player 1 only a sorcery, player 2 nothing.
    let mut answers = vastlands(&[mine[0], mine[4], second[1]]);
    cast(&mut runner, card, &mut answers);
    let looks: Vec<_> = answers
        .asked
        .iter()
        .filter(|asked| asked.prompt == "DigChoice")
        .map(|asked| (asked.player, asked.offered.clone()))
        .collect();
    assert_eq!(
        looks,
        [
            (P0, vec![mine[0], mine[1], mine[3], mine[4]]),
            (P1, vec![second[1], second[2], second[3]]),
            (P2, vec![third[0], third[4]]),
        ]
    );
    for (player, cards, taken) in [
        (P0, &mine, vec![mine[0], mine[4]]),
        (P1, &second, vec![second[1]]),
        (P2, &third, vec![]),
    ] {
        for card in &taken {
            assert_eq!(zone(&runner, *card), Zone::Hand);
        }
        let hand = &runner.state().players[usize::from(player.0)].hand;
        assert_eq!(hand.len(), taken.len());
        assert_rest_on_the_bottom(&runner, player, &cards[..5], &taken, &cards[5..]);
        assert_eq!(runner.life(player), 23);
    }
}

#[test]
fn explore_the_vastlands_refuses_two_cards_of_one_kind() {
    let (mut runner, card, [mine, second, third]) = vastlands_table();
    cast_until(&mut runner, card, "DigChoice", &mut vastlands(&[]));
    let [forest, shock, _, island, divination, _] = mine[..] else {
        unreachable!()
    };
    // Two lands; an instant and a sorcery; both and one more.
    assert!(refuses(&runner, &[forest, island]));
    assert!(refuses(&runner, &[shock, divination]));
    assert!(refuses(&runner, &[forest, shock, divination]));
    for pair in [
        [forest, shock],
        [shock, forest],
        [forest, divination],
        [divination, island],
    ] {
        assert!(!refuses(&runner, &pair));
    }
    // Nothing, each of the four cards, each land with each spell.
    assert_eq!(listed_answers(&runner).len(), 1 + 4 + 4);

    // Saved and read again in the middle of the second player's question.
    settle_until(&mut runner, "DigChoice", &mut vastlands(&[]));
    runner
        .act(GameAction::SelectCards {
            cards: vec![forest, shock],
        })
        .expect("one of each kind");
    assert_eq!(runner.state().waiting_for.acting_player(), Some(P1));
    let mut again = reloaded(&runner);
    assert!(refuses(&again, &[second[1], second[3]]));
    settle(&mut again, &mut vastlands(&[second[2], second[3]]));
    for card in [forest, shock, second[2], second[3]] {
        assert_eq!(zone(&again, card), Zone::Hand);
    }
    assert_rest_on_the_bottom(&again, P1, &second[..5], &second[2..4], &second[5..]);
    assert_rest_on_the_bottom(&again, P2, &third[..5], &[], &third[5..]);
}

// --------------------------------------- "a creature card and/or a land card"

/// How the card gets to its look.
#[derive(Clone, Copy)]
enum Look {
    Cast,
    /// Its loyalty ability with this number.
    Loyalty(usize),
    Attack,
}

/// The library is `looked` and a Wastes below. Plays the card up to its question.
fn at_the_look(card: &str, look: Look, looked: &[&str]) -> (GameRunner, Vec<ObjectId>) {
    let mut table = Table::new(2);
    let id = match look {
        Look::Cast => table.hand(P0, card),
        Look::Loyalty(_) | Look::Attack => table.battlefield(P0, card),
    };
    let mut names = looked.to_vec();
    names.push("Wastes");
    let cards = table.library(P0, &names);
    table.mana(P0, &[(Green, 5), (Red, 2), (White, 2), (Black, 2)]);
    let mut runner = table.start();
    let mut answers = Answers::default();
    match look {
        Look::Cast => cast_until(&mut runner, id, "DigChoice", &mut answers),
        Look::Loyalty(index) => {
            runner
                .act(GameAction::ActivateAbility {
                    source_id: id,
                    ability_index: index,
                    payment_mode: CastPaymentMode::Auto,
                })
                .expect("the loyalty ability is activated");
            settle_until(&mut runner, "DigChoice", &mut answers);
        }
        Look::Attack => {
            runner.advance_to_combat();
            runner
                .declare_attackers(&[(id, AttackTarget::Player(P1))])
                .expect("a legal attack");
            for _ in 0..20 {
                if runner.waiting_for_kind() == "DigChoice" {
                    break;
                }
                runner.pass_both_players();
            }
            assert_eq!(runner.waiting_for_kind(), "DigChoice");
        }
    }
    (runner, cards)
}

/// One card of each kind may be taken, and never two of one kind.
#[test]
fn one_card_of_each_kind_may_be_taken() {
    let creature_or_land = ["Grizzly Bears", "Forest", "Craw Wurm", "Island"];
    for (card, look, looked, kept, rest) in [
        (
            "Relentless Pursuit",
            Look::Cast,
            &creature_or_land[..],
            Zone::Hand,
            Zone::Graveyard,
        ),
        (
            "In the Presence of Ages",
            Look::Cast,
            &creature_or_land[..],
            Zone::Hand,
            Zone::Graveyard,
        ),
        (
            "Benefaction of Rhonas",
            Look::Cast,
            &[
                "Grizzly Bears",
                "Rancor",
                "Craw Wurm",
                "Holy Strength",
                "Shock",
            ],
            Zone::Hand,
            Zone::Graveyard,
        ),
        (
            "Gift of the Gargantuan",
            Look::Cast,
            &creature_or_land[..],
            Zone::Hand,
            Zone::Library,
        ),
        (
            "Kiora, Master of the Depths",
            Look::Loyalty(1),
            &creature_or_land[..],
            Zone::Hand,
            Zone::Graveyard,
        ),
        (
            "Ojer Kaslem, Deepest Growth",
            Look::Attack,
            &[
                "Grizzly Bears",
                "Forest",
                "Craw Wurm",
                "Island",
                "Shock",
                "Sol Ring",
            ],
            Zone::Battlefield,
            Zone::Library,
        ),
    ] {
        let (mut runner, cards) = at_the_look(card, look, looked);
        assert!(refuses(&runner, &[cards[0], cards[2]]), "{card}");
        assert!(refuses(&runner, &[cards[1], cards[3]]), "{card}");
        assert!(refuses(&runner, &cards[..3]), "{card}");
        // Nothing, each of the four cards, each of one kind with each of the other.
        assert_eq!(listed_answers(&runner).len(), 1 + 4 + 4, "{card}");

        let mut one = GameRunner::from_state(runner.state().clone());
        settle(&mut one, &mut Answers::picking(&cards[3..4]));
        assert_eq!(zone(&one, cards[3]), kept, "{card}");

        settle(&mut runner, &mut Answers::picking(&cards[..2]));
        let (looked, below) = cards.split_at(looked.len());
        for taken in &looked[..2] {
            assert_eq!(zone(&runner, *taken), kept, "{card}");
        }
        if rest == Zone::Library {
            assert_rest_on_the_bottom(&runner, P0, looked, &looked[..2], below);
        } else {
            for left in &looked[2..] {
                assert_eq!(zone(&runner, *left), rest, "{card}");
            }
            assert_eq!(library(&runner, P0), below, "{card}");
        }
    }
}

/// A land creature may be either of the two, with a card of the other kind beside it.
#[test]
fn a_card_of_both_kinds_counts_as_either() {
    let (runner, cards) = at_the_look(
        "Relentless Pursuit",
        Look::Cast,
        &["Dryad Arbor", "Grizzly Bears", "Forest", "Craw Wurm"],
    );
    let [arbor, bears, forest, wurm, _] = cards[..] else {
        unreachable!()
    };
    assert!(!refuses(&runner, &[arbor, bears]));
    assert!(!refuses(&runner, &[arbor, forest]));
    assert!(refuses(&runner, &[bears, wurm]));
    assert!(refuses(&runner, &[arbor, bears, forest]));
}

#[test]
fn kaalia_and_harper_recruiter_take_one_of_each_of_their_kinds() {
    let mut table = Table::new(2);
    let kaalia = table.hand(P0, "Kaalia, Zenith Seeker");
    let cards = table.library(
        P0,
        &[
            "Serra Angel",
            "Archangel",
            "Shivan Dragon",
            "The Balrog, Durin's Bane",
            "Forest",
            "Furnace Whelp",
            "Wastes",
        ],
    );
    table.mana(P0, &[(Red, 1), (White, 1), (Black, 1)]);
    let mut runner = table.start();
    cast_until(&mut runner, kaalia, "DigChoice", &mut Answers::default());
    assert!(refuses(&runner, &cards[..2]));
    assert!(refuses(&runner, &[cards[2], cards[3], cards[5]]));
    let taken = [cards[1], cards[2], cards[3]];
    settle(&mut runner, &mut Answers::picking(&taken));
    assert!(has(&runner, kaalia, &[Keyword::Flying, Keyword::Vigilance]));
    assert!(taken.iter().all(|card| zone(&runner, *card) == Zone::Hand));
    assert_rest_on_the_bottom(&runner, P0, &cards[..6], &taken, &cards[6..]);

    let mut table = Table::new(2);
    let harper = table.battlefield(P0, "Harper Recruiter");
    let cards = table.library(
        P0,
        &[
            "Blessed Orator",
            "Merfolk Looter",
            "Elvish Warrior",
            "Fugitive Wizard",
            "Wastes",
        ],
    );
    let mut runner = table.start();
    assert!(has(&runner, harper, &[Keyword::Flying]));
    attack(&mut runner, &[harper], &mut Answers::picking(&cards));
    assert!(cards[..4]
        .iter()
        .all(|card| zone(&runner, *card) == Zone::Hand));
    assert_eq!(library(&runner, P0), cards[4..]);
}

// ------------------------- "Put the rest on the bottom" after something else

#[test]
fn ellywick_tumblestrum_puts_the_rest_on_the_bottom() {
    for (index, life) in [(Some(0), 23), (Some(1), 20), (None, 20)] {
        let mut table = Table::new(2);
        let ellywick = table.battlefield(P0, "Ellywick Tumblestrum");
        let cards = table.library(
            P0,
            &[
                "Isamaru, Hound of Konda",
                "Grizzly Bears",
                "Island",
                "Swamp",
                "Shock",
                "Mountain",
                "Wastes",
                "Forest",
            ],
        );
        let mut runner = table.start();
        let taken: Vec<ObjectId> = index.map(|index: usize| cards[index]).into_iter().collect();
        activate(&mut runner, ellywick, 1, &mut Answers::picking(&taken));
        assert!(taken.iter().all(|card| zone(&runner, *card) == Zone::Hand));
        assert_eq!(runner.life(P0), life, "taken: {index:?}");
        assert_rest_on_the_bottom(&runner, P0, &cards[..6], &taken, &cards[6..]);
    }
}

#[test]
fn winota_puts_the_rest_on_the_bottom() {
    let mut table = Table::new(2);
    table.battlefield(P0, "Winota, Joiner of Forces");
    let bears = table.battlefield(P0, "Grizzly Bears");
    let cards = table.library(
        P0,
        &[
            "Island",
            "Squire",
            "Craw Wurm",
            "Swamp",
            "Shock",
            "Mountain",
            "Wastes",
            "Forest",
        ],
    );
    let mut runner = table.start();
    attack(&mut runner, &[bears], &mut Answers::picking(&cards[1..3]));
    assert_eq!(zone(&runner, cards[1]), Zone::Battlefield);
    assert!(tapped(&runner, cards[1]));
    assert_rest_on_the_bottom(&runner, P0, &cards[..6], &cards[1..2], &cards[6..]);
}

/// Player 0 attacks with Armored Skyhunter.
fn skyhunter(take: Option<usize>, attach: bool) -> (GameRunner, ObjectId, Vec<ObjectId>) {
    let mut table = Table::new(2);
    let skyhunter = table.battlefield(P0, "Armored Skyhunter");
    let cards = table.library(
        P0,
        &[
            "Island",
            "Bonesplitter",
            "Holy Strength",
            "Swamp",
            "Shock",
            "Mountain",
            "Wastes",
            "Forest",
        ],
    );
    let mut runner = table.start();
    let mut picks: Vec<ObjectId> = take.map(|index| cards[index]).into_iter().collect();
    picks.push(skyhunter);
    let mut answers = Answers {
        accept: attach,
        targets: vec![TargetRef::Object(skyhunter)],
        ..Answers::picking(&picks)
    };
    attack(&mut runner, &[skyhunter], &mut answers);
    (runner, skyhunter, cards)
}

#[test]
fn armored_skyhunter_puts_an_equipment_or_aura_in_and_the_rest_on_the_bottom() {
    for (take, attach, size) in [
        (Some(1), true, (5, 3)),
        (Some(1), false, (3, 3)),
        (Some(2), false, (4, 5)),
        (None, true, (3, 3)),
    ] {
        let (runner, skyhunter, cards) = skyhunter(take, attach);
        assert!(has(&runner, skyhunter, &[Keyword::Flying]));
        assert_eq!(power_toughness(&runner, skyhunter), size, "{take:?}");
        let taken: Vec<ObjectId> = take.map(|index| cards[index]).into_iter().collect();
        assert!(taken
            .iter()
            .all(|card| zone(&runner, *card) == Zone::Battlefield));
        assert_rest_on_the_bottom(&runner, P0, &cards[..6], &taken, &cards[6..]);
    }
}

#[test]
fn break_out_puts_the_rest_on_the_bottom() {
    for (index, accept, goes_to) in [
        (1, true, Zone::Battlefield),
        (1, false, Zone::Hand),
        (2, true, Zone::Hand),
    ] {
        let mut table = Table::new(2);
        let spell = table.hand(P0, "Break Out");
        let cards = table.library(
            P0,
            &[
                "Island",
                "Grizzly Bears",
                "Craw Wurm",
                "Swamp",
                "Shock",
                "Mountain",
                "Wastes",
                "Forest",
            ],
        );
        table.mana(P0, &[(Red, 1), (Green, 1)]);
        let mut runner = table.start();
        let mut answers = Answers {
            accept,
            ..Answers::picking(&cards[index..=index])
        };
        cast(&mut runner, spell, &mut answers);
        assert_eq!(zone(&runner, cards[index]), goes_to);
        assert_eq!(
            has(&runner, cards[index], &[Keyword::Haste]),
            goes_to == Zone::Battlefield
        );
        assert_rest_on_the_bottom(&runner, P0, &cards[..6], &cards[index..=index], &cards[6..]);
    }
}

#[test]
fn whiskervale_forerunner_puts_the_rest_on_the_bottom() {
    for (accept, goes_to) in [(true, Zone::Battlefield), (false, Zone::Hand)] {
        let mut table = Table::new(2);
        let forerunner = table.battlefield(P0, "Whiskervale Forerunner");
        let growth = table.hand(P0, "Giant Growth");
        let cards = table.library(
            P0,
            &[
                "Island",
                "Grizzly Bears",
                "Craw Wurm",
                "Swamp",
                "Shock",
                "Wastes",
                "Forest",
            ],
        );
        table.mana(P0, &[(Green, 1)]);
        let mut runner = table.start();
        let mut answers = Answers {
            accept,
            targets: vec![TargetRef::Object(forerunner)],
            ..Answers::picking(&cards[1..3])
        };
        cast(&mut runner, growth, &mut answers);
        assert_eq!(zone(&runner, cards[1]), goes_to);
        assert_rest_on_the_bottom(&runner, P0, &cards[..5], &cards[1..2], &cards[5..]);
    }
}

/// Exiles one of the four cards face down and gives it back when it dies, if it is a creature.
#[test]
fn clone_shell_exiles_one_card_face_down_and_returns_it() {
    for (index, returns) in [(1, true), (2, false)] {
        let mut table = Table::new(2);
        let shell = table.hand(P0, "Clone Shell");
        let murder = table.hand(P0, "Murder");
        let cards = table.library(
            P0,
            &["Island", "Craw Wurm", "Shock", "Swamp", "Wastes", "Forest"],
        );
        table.mana(P0, &[(Colorless, 5), (Black, 3)]);
        let mut runner = table.start();
        let mut answers = Answers::picking(&cards[index..=index]);
        cast(&mut runner, shell, &mut answers);
        assert_eq!(answers.asked[0].offered, cards[..4]);
        assert_eq!(zone(&runner, shell), Zone::Battlefield);
        assert_eq!(zone(&runner, cards[index]), Zone::Exile);
        assert!(runner.state().objects[&cards[index]].face_down);
        assert_rest_on_the_bottom(&runner, P0, &cards[..4], &cards[index..=index], &cards[4..]);

        cast(&mut runner, murder, &mut Answers::targeting(&[shell]));
        assert_eq!(zone(&runner, shell), Zone::Graveyard);
        assert!(!runner.state().objects[&cards[index]].face_down);
        assert_eq!(
            zone(&runner, cards[index]) == Zone::Battlefield,
            returns,
            "{:?}",
            zone(&runner, cards[index])
        );
    }
}

#[test]
fn vivien_exiles_one_card_face_down_and_the_rest_goes_to_the_bottom() {
    let mut table = Table::new(2);
    let vivien = table.battlefield(P0, "Vivien, Champion of the Wilds");
    let cards = table.library(
        P0,
        &["Island", "Grizzly Bears", "Shock", "Wastes", "Forest"],
    );
    let mut runner = table.start();
    let mut answers = Answers::picking(&cards[1..2]);
    activate(&mut runner, vivien, 1, &mut answers);
    assert_eq!(answers.asked[0].offered, cards[..3]);
    assert_eq!(zone(&runner, cards[1]), Zone::Exile);
    assert!(runner.state().objects[&cards[1]].face_down);
    assert_rest_on_the_bottom(&runner, P0, &cards[..3], &cards[1..2], &cards[3..]);
}

/// The cards revealed that nobody cast go to the bottom.
#[test]
fn sunbirds_invocation_puts_the_rest_on_the_bottom() {
    let mut table = Table::new(2);
    table.battlefield(P0, "Sunbird's Invocation");
    let spell = table.hand(P0, "Hill Giant");
    let cards = table.library(
        P0,
        &["Island", "Swamp", "Mountain", "Wastes", "Forest", "Plains"],
    );
    table.mana(P0, &[(Red, 4)]);
    let mut runner = table.start();
    cast(&mut runner, spell, &mut Answers::default());
    assert_eq!(zone(&runner, spell), Zone::Battlefield);
    assert_rest_on_the_bottom(&runner, P0, &cards[..4], &[], &cards[4..]);
    assert!(matches!(
        runner.state().waiting_for,
        WaitingFor::Priority { .. }
    ));
}

#[test]
fn aethermages_touch_puts_the_rest_on_the_bottom() {
    let mut table = Table::new(2);
    let touch = table.hand(P0, "Aethermage's Touch");
    let cards = table.library(
        P0,
        &["Island", "Grizzly Bears", "Mountain", "Wastes", "Forest"],
    );
    table.mana(P0, &[(White, 2), (Blue, 2)]);
    let mut runner = table.start();
    let mut answers = Answers::picking(&cards[1..2]);
    cast(&mut runner, touch, &mut answers);
    assert_eq!(zone(&runner, cards[1]), Zone::Battlefield);
    assert_rest_on_the_bottom(&runner, P0, &cards[..4], &cards[1..2], &cards[4..]);
}

/// "Put the revealed cards into your hand" means the cards taken from the look.
#[test]
fn knight_errant_of_eos_puts_the_revealed_cards_into_the_hand() {
    let mut table = Table::new(2);
    let knight = table.hand(P0, "Knight-Errant of Eos");
    let cards = table.library(
        P0,
        &[
            "Island",
            "Ornithopter",
            "Grizzly Bears",
            "Swamp",
            "Shock",
            "Mountain",
            "Wastes",
        ],
    );
    table.mana(P0, &[(White, 5)]);
    let mut runner = table.start();
    // Nothing convoked it, so X is 0.
    let mut answers = Answers::picking(&cards[1..3]);
    cast(&mut runner, knight, &mut answers);
    assert_eq!(answers.count("DigChoice"), 1);
    assert_eq!(answers.asked[0].offered, cards[1..2]);
    assert_eq!(zone(&runner, cards[1]), Zone::Hand);
    let left: BTreeSet<ObjectId> = library(&runner, P0).into_iter().collect();
    let expected = cards.iter().copied().filter(|card| *card != cards[1]);
    assert_eq!(left, expected.collect());
}

/// Suspended for {R}{R}: at the third upkeep the board is shuffled away and as many cards are
/// revealed. The permanents among them enter, the others go to the bottom.
#[test]
fn glimpse_of_tomorrow_puts_the_rest_on_the_bottom() {
    let mut table = Table::new(2);
    let glimpse = table.hand(P0, "Glimpse of Tomorrow");
    let board = ["Mountain", "Mountain", "Grizzly Bears", "Hill Giant"]
        .map(|name| table.battlefield(P0, name));
    table.library(P0, &["Shock"; 8]);
    table.library(P1, &["Wastes"; 5]);
    let mut runner = table.start();
    let suspend = runner.state().objects[&glimpse]
        .abilities
        .iter()
        .position(|ability| ability.kind == AbilityKind::Activated)
        .expect("suspend is an ability of the card in the hand");
    let mut answers = Answers::yes();
    activate(&mut runner, glimpse, suspend, &mut answers);
    assert_eq!(zone(&runner, glimpse), Zone::Exile);
    let mut revealed = Vec::new();
    for _ in 0..200 {
        if zone(&runner, glimpse) == Zone::Graveyard {
            break;
        }
        let action = match runner.state().waiting_for {
            WaitingFor::OptionalEffectChoice { .. } => {
                GameAction::DecideOptionalEffect { accept: true }
            }
            WaitingFor::DeclareAttackers { .. } => GameAction::DeclareAttackers {
                attacks: vec![],
                bands: vec![],
            },
            _ => GameAction::PassPriority,
        };
        for event in runner.act(action).expect("the turns pass").events {
            if let GameEvent::CardsRevealed { card_ids, .. } = event {
                revealed = card_ids;
            }
        }
    }
    assert_eq!(revealed.len(), board.len());
    let (entered, rest): (Vec<_>, Vec<_>) =
        revealed.into_iter().partition(|card| board.contains(card));
    assert!(
        !entered.is_empty() && rest.len() > 1,
        "the shuffle mixes them"
    );
    assert!(entered
        .iter()
        .all(|card| zone(&runner, *card) == Zone::Battlefield));
    let now = library(&runner, P0);
    let bottom: BTreeSet<ObjectId> = now[now.len() - rest.len()..].iter().copied().collect();
    assert_eq!(bottom, rest.into_iter().collect());
}

/// The duplicate is conjured beside the card, 1/1 for good; the rest goes to the bottom.
#[test]
fn three_tree_battalion_puts_the_rest_on_the_bottom() {
    let mut table = Table::new(2);
    let battalion = table.hand(P0, "Three Tree Battalion");
    let cards = table.library(
        P0,
        &[
            "Island",
            "Hill Giant",
            "Grizzly Bears",
            "Swamp",
            "Shock",
            "Mountain",
            "Wastes",
            "Forest",
        ],
    );
    table.mana(P0, &[(White, 4)]);
    let mut runner = table.start();
    let mut answers = Answers::picking(&cards[1..3]);
    cast(&mut runner, battalion, &mut answers);
    // Hill Giant's mana value is 4.
    assert_eq!(answers.asked[0].offered, cards[2..3]);
    assert_eq!(power_toughness(&runner, cards[2]), (2, 2));
    let state = runner.state();
    let duplicates: Vec<ObjectId> = state
        .battlefield
        .iter()
        .copied()
        .filter(|id| *id != cards[2] && state.objects[id].name == "Grizzly Bears")
        .collect();
    let [duplicate] = duplicates[..] else {
        panic!("one duplicate, got {duplicates:?}");
    };
    assert_eq!(power_toughness(&runner, duplicate), (1, 1));
    assert_rest_on_the_bottom(&runner, P0, &cards[..6], &cards[2..3], &cards[6..]);
}

// ------------------------------------------------------------- nothing is taken

/// All the cards go to the bottom, and "it" or "that card" finds nothing else.
#[test]
fn nothing_is_taken_and_every_card_goes_to_the_bottom() {
    for (name, looks_at) in [
        ("Break Out", 6),
        ("Three Tree Battalion", 6),
        ("Aethermage's Touch", 4),
        ("Whiskervale Forerunner", 5),
        ("Winota, Joiner of Forces", 6),
    ] {
        let mut table = Table::new(2);
        let is_permanent = ["Whiskervale Forerunner", "Winota, Joiner of Forces"].contains(&name);
        let from = if is_permanent {
            Zone::Battlefield
        } else {
            Zone::Hand
        };
        let card = table.add(P0, name, from);
        let bears = table.battlefield(P0, "Grizzly Bears");
        let growth = table.hand(P0, "Giant Growth");
        let cards = table.library(
            P0,
            &[
                "Island", "Squire", "Swamp", "Shock", "Mountain", "Wastes", "Forest", "Plains",
            ],
        );
        table.mana(P0, &[(White, 4), (Blue, 1), (Red, 1), (Green, 1)]);
        let mut runner = table.start();
        let board = runner.state().battlefield.clone();
        let mut answers = Answers {
            accept: true,
            ..Answers::targeting(&[card])
        };
        match name {
            "Winota, Joiner of Forces" => attack(&mut runner, &[bears], &mut answers),
            "Whiskervale Forerunner" => cast(&mut runner, growth, &mut answers),
            _ => cast(&mut runner, card, &mut answers),
        }
        // Squire could have been taken.
        let looks: Vec<_> = answers
            .asked
            .iter()
            .filter(|asked| asked.prompt == "DigChoice")
            .map(|asked| asked.offered.as_slice())
            .collect();
        assert_eq!(looks, [&cards[1..2]], "{name}");
        assert_eq!(runner.state().battlefield, board, "{name}");
        assert_rest_on_the_bottom(&runner, P0, &cards[..looks_at], &[], &cards[looks_at..]);
    }
}

/// "Then conjure a duplicate of that card": without a card there is nothing to duplicate, and
/// the spell doesn't stand in for it.
#[test]
fn three_tree_battalion_conjures_nothing_without_a_creature() {
    // A creature that is left where it is, and one that is too big.
    for creature in ["Grizzly Bears", "Hill Giant"] {
        let mut table = Table::new(2);
        let battalion = table.hand(P0, "Three Tree Battalion");
        let cards = table.library(
            P0,
            &[
                "Island", creature, "Swamp", "Shock", "Mountain", "Wastes", "Forest",
            ],
        );
        table.mana(P0, &[(White, 4)]);
        let mut runner = table.start();
        cast(&mut runner, battalion, &mut Answers::default());
        let names: Vec<_> = runner
            .state()
            .battlefield
            .iter()
            .map(|id| runner.state().objects[id].name.as_str())
            .collect();
        assert!(names.is_empty(), "{creature}: {names:?}");
        assert_eq!(zone(&runner, battalion), Zone::Graveyard);
        // Nor does the spell become 1/1 itself.
        let spell = &runner.state().objects[&battalion];
        assert_eq!(spell.power(Reader::Outside), None);
        assert_rest_on_the_bottom(&runner, P0, &cards[..6], &[], &cards[6..]);
    }
}

/// The same reference in a later step: "Return that creature to its owner's hand at end of
/// combat" is the creature that was put in, and never Arthur.
#[test]
fn arthur_returns_only_the_creature_that_was_put_onto_the_battlefield() {
    for take in [true, false] {
        let mut table = Table::new(2);
        let arthur = table.battlefield(P0, "Arthur, Marigold Knight");
        let bears = table.battlefield(P0, "Grizzly Bears");
        let cards = table.library(
            P0,
            &[
                "Island",
                "Hill Giant",
                "Swamp",
                "Shock",
                "Mountain",
                "Wastes",
                "Forest",
            ],
        );
        let mut runner = table.start();
        let taken = if take { &cards[1..2] } else { &[] };
        let mut answers = Answers::picking(taken);
        attack(&mut runner, &[arthur, bears], &mut answers);
        assert_eq!(answers.count("DigChoice"), 1);
        assert_eq!(zone(&runner, cards[1]) == Zone::Battlefield, take);
        assert_rest_on_the_bottom(&runner, P0, &cards[..6], taken, &cards[6..]);
        pass_until(&mut runner, Phase::PostCombatMain, &mut answers);
        assert_eq!(zone(&runner, cards[1]) == Zone::Hand, take);
        assert_eq!(zone(&runner, arthur), Zone::Battlefield);
        assert_eq!(zone(&runner, bears), Zone::Battlefield);
    }
}

/// The same reference after a choice in the hand.
#[test]
fn holographic_double_duplicates_only_a_chosen_creature_card() {
    for (other, expected) in [
        ("Grizzly Bears", vec!["Grizzly Bears", "Grizzly Bears"]),
        ("Island", vec!["Island"]),
    ] {
        let mut table = Table::new(2);
        let double = table.hand(P0, "Holographic Double");
        let card = table.hand(P0, other);
        table.mana(P0, &[(Blue, 1)]);
        let mut runner = table.start();
        activate(&mut runner, double, 0, &mut Answers::picking(&[card]));
        assert_eq!(zone(&runner, double), Zone::Exile);
        let hand: Vec<_> = runner.state().players[0]
            .hand
            .iter()
            .map(|id| runner.state().objects[id].name.as_str())
            .collect();
        assert_eq!(hand, expected);
    }
}

// ------------------------------- the other abilities of cards whose warning goes

/// "For the first time each turn", and onto the battlefield only on your own turn.
#[test]
fn whiskervale_forerunner_looks_once_each_turn() {
    let mut table = Table::new(2);
    let forerunner = table.battlefield(P0, "Whiskervale Forerunner");
    let growths = [0, 1, 2].map(|_| table.hand(P0, "Giant Growth"));
    for _ in 0..3 {
        table.battlefield(P0, "Forest");
    }
    let cards = table.library(
        P0,
        &[
            "Grizzly Bears",
            "Island",
            "Swamp",
            "Shock",
            "Mountain",
            "Grizzly Bears",
            "Island",
            "Swamp",
            "Shock",
            "Mountain",
        ],
    );
    table.library(P1, &["Wastes", "Wastes"]);
    let mut runner = table.start();
    let answers = |picks: &[ObjectId]| Answers {
        accept: true,
        targets: vec![TargetRef::Object(forerunner)],
        ..Answers::picking(picks)
    };
    let mut first = answers(&cards[..1]);
    cast(&mut runner, growths[0], &mut first);
    assert_eq!(first.count("DigChoice"), 1);
    assert_eq!(zone(&runner, cards[0]), Zone::Battlefield);
    let mut second = answers(&cards[5..6]);
    cast(&mut runner, growths[1], &mut second);
    assert_eq!(second.count("DigChoice"), 0);

    // The opponent's turn: it can only go to the hand, and nobody is asked.
    pass_until(&mut runner, Phase::Upkeep, &mut Answers::default());
    if runner.state().waiting_for.acting_player() == Some(P1) {
        runner
            .act(GameAction::PassPriority)
            .expect("the opponent passes");
    }
    let mut third = answers(&cards[5..6]);
    cast(&mut runner, growths[2], &mut third);
    assert_eq!(third.count("DigChoice"), 1);
    assert_eq!(third.count("OptionalEffectChoice"), 0);
    assert_eq!(zone(&runner, cards[5]), Zone::Hand);
}

#[test]
fn ojer_kaslem_dies_and_comes_back_as_a_land_that_turns_over() {
    // "Activate only if you control ten or more permanents": the land and the Forests.
    for (forests, turns_over) in [(9, true), (8, false)] {
        let mut table = Table::new(2);
        let kaslem = table.battlefield(P0, "Ojer Kaslem, Deepest Growth");
        let murder = table.hand(P0, "Murder");
        for _ in 0..forests {
            table.battlefield(P0, "Forest");
        }
        for player in [P0, P1] {
            table.library(player, &["Shock"; 3]);
        }
        table.mana(P0, &[(Black, 3)]);
        let mut runner = table.start();
        assert!(has(&runner, kaslem, &[Keyword::Trample]));
        cast(&mut runner, murder, &mut Answers::targeting(&[kaslem]));
        assert_eq!(zone(&runner, kaslem), Zone::Battlefield);
        assert_eq!(
            runner.state().objects[&kaslem].name,
            "Temple of Cultivation"
        );
        assert!(tapped(&runner, kaslem));

        // It untaps in its controller's next turn.
        let mut answers = Answers::default();
        for phase in [
            Phase::End,
            Phase::Upkeep,
            Phase::End,
            Phase::Upkeep,
            Phase::PreCombatMain,
        ] {
            pass_until(&mut runner, phase, &mut answers);
        }
        assert!(!tapped(&runner, kaslem));
        assert_eq!(runner.state().battlefield.len(), forests + 1);
        let turn_over = GameAction::ActivateAbility {
            source_id: kaslem,
            ability_index: 1,
            payment_mode: CastPaymentMode::Auto,
        };
        assert_eq!(
            legal_actions(runner.state()).contains(&turn_over),
            turns_over,
            "{forests} Forests"
        );
        if turns_over {
            activate(&mut runner, kaslem, 1, &mut answers);
        } else {
            assert!(runner.act(turn_over).is_err());
        }
        let expected = if turns_over {
            "Ojer Kaslem, Deepest Growth"
        } else {
            "Temple of Cultivation"
        };
        assert_eq!(runner.state().objects[&kaslem].name, expected);
    }
}
