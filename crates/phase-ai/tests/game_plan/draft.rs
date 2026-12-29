//! The first draft of a plan, from the cards of a deck. Where a kind has no real card that
//! fits a test, the card is made up and read from its text like a real one.

use engine::game::DeckEntry;
use engine::parser::parse_oracle_text;
use engine::types::card::CardFace;
use engine::types::card_type::{CardType, CoreType};
use engine::types::mana::{ManaCost, ManaCostShard};
use phase_ai::game_plan::suggest::suggest;

use super::*;

const COMMANDER: &str = "Isamaru, Hound of Konda";

fn entry(card: CardFace) -> DeckEntry {
    DeckEntry { card, count: 1 }
}

fn entries(names: &[&str]) -> Vec<DeckEntry> {
    names
        .iter()
        .map(|name| {
            let card = cards().get_face_by_name(name);
            entry(
                card.unwrap_or_else(|| panic!("{name} is in the fixture"))
                    .clone(),
            )
        })
        .collect()
}

fn made_up(name: &str, core_type: CoreType, mana_cost: ManaCost, text: &str) -> DeckEntry {
    let parsed = parse_oracle_text(text, name, &[], &[format!("{core_type:?}")], &[]);
    entry(CardFace {
        name: name.into(),
        mana_cost,
        card_type: CardType {
            core_types: vec![core_type],
            ..Default::default()
        },
        abilities: parsed.abilities,
        triggers: parsed.triggers,
        static_abilities: parsed.statics,
        replacements: parsed.replacements,
        modal: parsed.modal,
        ..Default::default()
    })
}

/// The draft for a deck of these cards, some lands and small creatures.
fn draft_with(cards: Vec<DeckEntry>) -> Vec<PlanRule> {
    let mut deck = entries(&["Forest", "Plains", "Squire", "Serra Angel", "Temple Bell"]);
    deck.extend(cards);
    suggest(&entries(&[COMMANDER]), &deck).rules
}

fn draft(names: &[&str]) -> Vec<PlanRule> {
    draft_with(entries(names))
}

#[test]
fn a_deck_without_anything_of_the_kind_plays_its_commander_early() {
    assert_eq!(draft(&[]), [early(COMMANDER)]);
}

#[test]
fn a_card_that_wins_by_counting_different_names_is_found_first_and_used_each_turn() {
    let hall = made_up(
        "Hall of Shrines",
        CoreType::Land,
        ManaCost::NoCost,
        "{T}: Add {C}.\n{2}, {T}: Search your library for a Shrine card, reveal it, put it into \
         your hand, then shuffle. If you control six or more Shrines with different names, you \
         win the game.",
    );
    assert_eq!(
        draft_with(vec![hall]),
        [
            find(&[
                card("Hall of Shrines"),
                Wanted::NewOfType {
                    subtype: "Shrine".into()
                }
            ]),
            each_turn("Hall of Shrines"),
            early(COMMANDER),
        ]
    );
}

#[test]
fn a_card_that_wins_with_counters_for_x_gets_the_spare_mana() {
    let well = made_up(
        "Bottomless Well",
        CoreType::Artifact,
        ManaCost::generic(2),
        "{X}: Put X charge counters on this artifact.\nAt the beginning of your upkeep, if this \
         artifact has fifty or more charge counters on it, you win the game.",
    );
    assert_eq!(
        draft_with(vec![well]),
        [
            find(&[card("Bottomless Well")]),
            spare_mana("Bottomless Well"),
            early(COMMANDER),
        ]
    );
}

#[test]
fn an_ability_that_makes_an_opponent_lose_is_paid_as_soon_as_it_can_be() {
    assert_eq!(
        draft(&["Door to Nothingness"]),
        [
            find(&[card("Door to Nothingness")]),
            each_turn("Door to Nothingness"),
            early(COMMANDER),
        ]
    );
}

#[test]
fn a_card_that_wins_as_it_comes_is_kept_until_it_does() {
    for name in ["Thassa's Oracle", "Coalition Victory"] {
        assert_eq!(
            draft(&[name]),
            [
                save(name, Until::ItWins),
                find(&[card(name)]),
                early(COMMANDER),
            ]
        );
    }
}

#[test]
fn what_makes_the_team_bigger_is_kept_until_it_wins() {
    let captain = made_up(
        "Captain of the Last Charge",
        CoreType::Creature,
        ManaCost::generic(6),
        "When this creature enters, creatures you control get +2/+0 until end of turn.",
    );
    let sergeant = made_up(
        "Sergeant of a Small Charge",
        CoreType::Creature,
        ManaCost::generic(3),
        "When this creature enters, creatures you control get +1/+0 until end of turn.",
    );
    let mut cards = entries(&["Overwhelming Stampede", "Overrun"]);
    cards.extend([captain, sergeant]);
    assert_eq!(
        draft_with(cards),
        [
            save("Overrun", Until::ItWins),
            save("Overwhelming Stampede", Until::ItWins),
            save("Captain of the Last Charge", Until::ItWins),
            early(COMMANDER),
        ]
    );
}

/// In the turn in which its moment comes the card gets the mana before any ability does.
#[test]
fn the_cards_to_save_stand_above_the_abilities() {
    assert_eq!(
        draft(&["Door to Nothingness", "Overwhelming Stampede"]),
        [
            save("Overwhelming Stampede", Until::ItWins),
            find(&[card("Door to Nothingness")]),
            each_turn("Door to Nothingness"),
            early(COMMANDER),
        ]
    );
}

#[test]
fn an_x_spell_that_does_more_from_a_number_on_waits_for_it() {
    let muster = made_up(
        "Great Muster",
        CoreType::Sorcery,
        ManaCost::Cost {
            shards: vec![ManaCostShard::X, ManaCostShard::White],
            generic: 0,
        },
        "Create X 1/1 white Soldier creature tokens. If X is 7 or more, creatures you control \
         get +2/+0 until end of turn.",
    );
    let mut cards = vec![muster];
    // "If X is 5 or more, destroy all other creatures" is nothing to wait for.
    cards.extend(entries(&["Blaze", "Martial Coup"]));
    assert_eq!(
        draft_with(cards),
        [
            save("Great Muster", Until::XIsAtLeast { x: 7 }),
            early(COMMANDER),
        ]
    );
}

#[test]
fn what_costs_more_life_each_turn_stops_at_ten() {
    let ledger = made_up(
        "Ledger of Debts",
        CoreType::Artifact,
        ManaCost::generic(3),
        "{T}: Put a debt counter on this artifact. Draw a card.\nAt the beginning of your \
         upkeep, you lose 1 life for each debt counter on this artifact.",
    );
    let mut cards = entries(&["Phyrexian Arena"]);
    cards.push(ledger);
    assert_eq!(
        draft_with(cards),
        [
            PlanRule::StopAtLife {
                card: "Ledger of Debts".into(),
                life: 10,
            },
            early(COMMANDER),
        ]
    );
}

#[test]
fn five_cards_that_pay_over_time_come_early_the_cheapest_first() {
    let garden = || {
        made_up(
            "Endless Garden",
            CoreType::Enchantment,
            ManaCost::generic(2),
            "You may play an additional land on each of your turns.",
        )
    };
    let names = [
        "Primal Vigor",
        "Caged Sun",
        "Mirari's Wake",
        "Heartbeat of Spring",
        "Crypt Ghast",
    ];
    let expected = [
        COMMANDER,
        "Endless Garden",
        "Heartbeat of Spring",
        "Crypt Ghast",
        "Mirari's Wake",
    ]
    .map(early);
    let mut cards = entries(&names);
    cards.push(garden());
    assert_eq!(draft_with(cards.clone()), expected);
    // The order of the list is the player's, not the plan's.
    cards.reverse();
    assert_eq!(draft_with(cards), expected);
}

#[test]
fn a_commander_that_is_saved_is_not_played_early() {
    let captain = || {
        made_up(
            "Captain of the Last Charge",
            CoreType::Creature,
            ManaCost::generic(6),
            "When this creature enters, creatures you control get +2/+0 until end of turn.",
        )
    };
    let deck = entries(&["Forest", "Grizzly Bears"]);
    for in_the_deck_too in [false, true] {
        let mut deck = deck.clone();
        if in_the_deck_too {
            deck.push(captain());
        }
        assert_eq!(
            suggest(&[captain()], &deck).rules,
            [save("Captain of the Last Charge", Until::ItWins)]
        );
    }
}

/// Part of a public tournament list, from the feed "topdeck-cedh" of the app. Its commander
/// is paid with X: as early as possible would be for nothing.
#[test]
fn a_public_deck_with_a_typical_finisher() {
    let deck = entries(&[
        "Archmage Emeritus",
        "Brainstorm",
        "Chrome Mox",
        "Dramatic Reversal",
        "Echo of Eons",
        "Force of Will",
        "Gemstone Caverns",
        "Hullbreaker Horror",
        "Isochron Scepter",
        "Mana Vault",
        "Mystic Remora",
        "Mystic Sanctuary",
        "Narset, Parter of Veils",
        "Peregrine Drake",
        "Rhystic Study",
        "Strip Mine",
        "Thassa's Oracle",
        "Tishana's Tidebinder",
    ]);
    assert_eq!(
        suggest(&entries(&["Wan Shi Tong, Librarian"]), &deck).rules,
        [
            save("Thassa's Oracle", Until::ItWins),
            find(&[card("Thassa's Oracle")]),
        ]
    );
}
