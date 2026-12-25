//! Cards that look at the top of a library, each played with its text: Turntimber Symbiosis and
//! cards that share a fault with it. "Put the rest on the bottom" means the looked-at cards that
//! nobody took, also when something else happens in between.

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
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::ManaType::{Black, Blue, Colorless, Green, Red, White};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

use crate::support::deck_play::{
    activate, cast, cast_until, library, pass_until, play_land, power_toughness, reloaded, settle,
    tapped, zone, Answers, Table,
};
use crate::support::shared_card_db;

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
        "Break Out",
        "Clone Shell",
        "Three Tree Battalion",
        "Turntimber Symbiosis",
        "Turntimber, Serpentine Wood",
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
