//! "Search your library and/or graveyard for … If you search your library this way, shuffle."
//! (Finale of Devastation and about 60 more cards.) The player says first which of the zones to
//! search; only then is a library among them searched, and shuffled afterwards.

use engine::ai_support::legal_actions;
use engine::game::effects::search_library::is_zone_choice;
use engine::game::scenario::{GameRunner, P0, P1};
use engine::game::turn_control::authorized_submitter;
use engine::game::visibility::filter_state_for_viewer;
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::events::{GameEvent, PlayerActionKind};
use engine::types::game_state::{ActionResult, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::KeywordKind;
use engine::types::mana::ManaType::{Black, Blue, Colorless, Green, Red, White};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

use crate::support::deck_play::{
    activate, activate_until, cast, cast_until, library, mana_pool, pass_until, power_toughness,
    reloaded, settle, settle_until, tap_for_mana, tapped, zone, Answers, Table,
};

use Zone::{Graveyard, Hand, Library};

/// The question which zones to search.
const ZONES: &str = "ChooseOneOfBranch";
const SEARCH: &str = "SearchChoice";
/// A library whose order can be compared: a shuffle leaves none of this in place.
const LANDS: [&str; 14] = ["Forest"; 14];

fn act(runner: &mut GameRunner, action: GameAction) -> ActionResult {
    runner
        .act(action.clone())
        .unwrap_or_else(|error| panic!("{action:?} was refused: {error:?}"))
}

/// Ends the search with these cards, and says how often a library was shuffled then.
fn take(runner: &mut GameRunner, cards: &[ObjectId]) -> usize {
    let cards = cards.to_vec();
    let result = act(runner, GameAction::SelectCards { cards });
    count(&result.events, PlayerActionKind::ShuffledLibrary)
}

fn count(events: &[GameEvent], wanted: PlayerActionKind) -> usize {
    events
        .iter()
        .filter(|event| {
            matches!(event, GameEvent::PlayerPerformedAction { action, .. } if *action == wanted)
        })
        .count()
}

fn refused(runner: &GameRunner, action: GameAction) -> String {
    let mut copy = GameRunner::from_state(runner.state().clone());
    let error = copy.act(action.clone()).expect_err("it is refused");
    assert_eq!(copy.state(), runner.state(), "{action:?} changed the game");
    format!("{error:?}")
}

/// The cards that the open search offers, in the order of their ids.
fn offered(runner: &GameRunner) -> Vec<ObjectId> {
    let WaitingFor::SearchChoice { cards, .. } = &runner.state().waiting_for else {
        panic!("no search: {:?}", runner.state().waiting_for);
    };
    let mut cards = cards.clone();
    cards.sort_unstable();
    cards
}

/// The options of the question which zones to search, each as its zones.
fn zone_options(runner: &GameRunner) -> Vec<Vec<Zone>> {
    let waiting_for = &runner.state().waiting_for;
    assert!(is_zone_choice(waiting_for), "{waiting_for:?}");
    let WaitingFor::ChooseOneOfBranch {
        branch_descriptions,
        ..
    } = waiting_for
    else {
        unreachable!("checked above");
    };
    branch_descriptions
        .iter()
        .map(|option| {
            [
                (Graveyard, "graveyard"),
                (Hand, "hand"),
                (Library, "library"),
            ]
            .into_iter()
            .filter(|(_, word)| option.contains(word))
            .map(|(zone, _)| zone)
            .collect()
        })
        .collect()
}

/// Answers the question: exactly `zones` are searched.
fn search(runner: &mut GameRunner, zones: &[Zone]) -> ActionResult {
    let options = zone_options(runner);
    let index = options
        .iter()
        .position(|option| option == zones)
        .unwrap_or_else(|| panic!("{zones:?} isn't among {options:?}"));
    act(runner, GameAction::ChooseBranch { index })
}

fn may_take_nothing(runner: &GameRunner) -> bool {
    legal_actions(runner.state()).contains(&GameAction::SelectCards { cards: vec![] })
}

fn sorted(ids: &[&[ObjectId]]) -> Vec<ObjectId> {
    let mut ids = ids.concat();
    ids.sort_unstable();
    ids
}

fn life(runner: &GameRunner, player: PlayerId) -> i32 {
    runner.state().players[usize::from(player.0)].life
}

/// The game goes on, and nothing more is asked.
fn finish(runner: &mut GameRunner) {
    let mut answers = Answers::default();
    settle(runner, &mut answers);
    assert_eq!(answers.asked, vec![]);
    assert!(matches!(
        runner.state().waiting_for,
        WaitingFor::Priority { .. }
    ));
}

/// Finale of Devastation in hand, with the mana for `x`.
fn finale(table: &mut Table, x: usize) -> ObjectId {
    table.mana(P0, &[(Green, 2), (Colorless, x)]);
    table.hand(P0, "Finale of Devastation")
}

/// Casts it and stops at the question which zones to search.
fn cast_finale(runner: &mut GameRunner, spell: ObjectId, x: u32) {
    let mut answers = Answers {
        x,
        ..Default::default()
    };
    cast_until(runner, spell, ZONES, &mut answers);
    assert_eq!(
        zone_options(runner),
        [vec![Graveyard, Library], vec![Graveyard], vec![Library]]
    );
}

// Finale of Devastation: "Search your library and/or graveyard for a creature card with mana value
// X or less and put it onto the battlefield. If you search your library this way, shuffle. If X is
// 10 or more, creatures you control get +X/+X and gain haste until end of turn."

#[test]
fn a_search_of_the_graveyard_leaves_the_library_as_it_was() {
    let mut table = Table::new(2);
    let finale = finale(&mut table, 2);
    let bear = table.add(P0, "Grizzly Bears", Zone::Graveyard);
    let elves = table.add(P0, "Llanowar Elves", Zone::Graveyard);
    // Too big for X = 2, and not a creature.
    table.add(P0, "Colossal Dreadmaw", Zone::Graveyard);
    table.add(P0, "Sol Ring", Zone::Graveyard);
    table.library(P0, &["Birds of Paradise"]);
    table.library(P0, &LANDS);
    // Both would trigger if the library were searched or shuffled.
    table.battlefield(P1, "Ob Nixilis, Unshackled");
    table.battlefield(P1, "Cosi's Trickster");
    let mut runner = table.start();
    let order = library(&runner, P0);

    cast_finale(&mut runner, finale, 2);
    search(&mut runner, &[Graveyard]);
    assert_eq!(offered(&runner), sorted(&[&[bear, elves]]));

    take(&mut runner, &[bear]);
    finish(&mut runner);
    assert_eq!(zone(&runner, bear), Zone::Battlefield);
    assert_eq!(zone(&runner, elves), Zone::Graveyard);
    assert_eq!(library(&runner, P0), order);
    assert_eq!(life(&runner, P0), 20);
}

#[test]
fn both_zones_are_one_search_and_the_library_is_shuffled_whatever_is_taken() {
    for from_library in [true, false] {
        let mut table = Table::new(2);
        let finale = finale(&mut table, 2);
        let bear = table.add(P0, "Grizzly Bears", Zone::Graveyard);
        table.library(P0, &LANDS);
        let birds = table.library(P0, &["Birds of Paradise", "Colossal Dreadmaw"])[0];
        table.battlefield(P1, "Ob Nixilis, Unshackled");
        table.battlefield(P1, "Cosi's Trickster");
        let mut runner = table.start();
        let mut order = library(&runner, P0);

        cast_finale(&mut runner, finale, 2);
        let opened = search(&mut runner, &[Graveyard, Library]);
        assert_eq!(
            count(&opened.events, PlayerActionKind::SearchedLibrary),
            1,
            "the library is searched now: {:?}",
            opened.events
        );
        assert_eq!(offered(&runner), sorted(&[&[bear, birds]]));
        assert_eq!(library(&runner, P0), order, "it is shuffled at the end");

        let found = if from_library { birds } else { bear };
        assert_eq!(take(&mut runner, &[found]), 1);
        // Ob Nixilis: "that player sacrifices a creature of their choice and loses 10 life", and
        // Cosi's Trickster may grow, which is not taken here.
        let mut answers = Answers::picking(&[found]);
        settle(&mut runner, &mut answers);
        assert_eq!(answers.count("OptionalEffectChoice"), 1);
        assert_eq!(life(&runner, P0), 10);
        assert_eq!(zone(&runner, found), Zone::Graveyard, "sacrificed");
        order.retain(|&card| card != found);
        let shuffled = library(&runner, P0);
        assert_ne!(shuffled, order);
        assert_eq!(sorted(&[&shuffled]), sorted(&[&order]));
    }
}

/// The graveyard is public: a card there that fits must be found, also in a search of both
/// zones. From the library alone the player may come back with nothing.
#[test]
fn nothing_can_be_taken_only_where_the_rules_allow_it() {
    let mut table = Table::new(2);
    let finale = finale(&mut table, 2);
    let bear = table.add(P0, "Grizzly Bears", Zone::Graveyard);
    table.library(P0, &LANDS);
    let birds = table.library(P0, &["Birds of Paradise"])[0];
    let mut runner = table.start();
    let order = library(&runner, P0);

    cast_finale(&mut runner, finale, 2);
    for zones in [&[Graveyard][..], &[Graveyard, Library]] {
        let mut runner = GameRunner::from_state(runner.state().clone());
        search(&mut runner, zones);
        assert!(!may_take_nothing(&runner), "{zones:?}");
        refused(&runner, GameAction::SelectCards { cards: vec![] });
        if zones == [Graveyard] {
            // The library's card is not there to be named either.
            refused(&runner, GameAction::SelectCards { cards: vec![birds] });
        }
    }

    search(&mut runner, &[Library]);
    assert_eq!(offered(&runner), vec![birds]);
    assert!(may_take_nothing(&runner));
    take(&mut runner, &[]);
    finish(&mut runner);
    assert_eq!(zone(&runner, bear), Zone::Graveyard);
    assert_eq!(zone(&runner, birds), Zone::Library);
    assert_ne!(library(&runner, P0), order);
}

/// For the +X/+X alone, with the top of the library kept.
#[test]
fn with_nothing_in_the_graveyard_the_question_still_comes() {
    for open in [false, true] {
        let mut table = Table::new(2);
        let finale = finale(&mut table, 10);
        let bear = table.battlefield(P0, "Grizzly Bears");
        table.add(P0, "Sol Ring", Zone::Graveyard);
        table.library(P0, &LANDS);
        let dreadmaw = table.library(P0, &["Colossal Dreadmaw"])[0];
        let mut runner = table.start();
        let order = library(&runner, P0);

        cast_finale(&mut runner, finale, 10);
        if open {
            search(&mut runner, &[Library]);
            assert_eq!(offered(&runner), vec![dreadmaw]);
            take(&mut runner, &[dreadmaw]);
        } else {
            search(&mut runner, &[Graveyard]);
        }
        finish(&mut runner);

        let pumped = |runner: &GameRunner, id| {
            let haste = runner.state().objects[&id].has_keyword_kind(KeywordKind::Haste);
            (power_toughness(runner, id), haste)
        };
        assert_eq!(pumped(&runner, bear), ((12, 12), true));
        if open {
            assert_eq!(pumped(&runner, dreadmaw), ((16, 16), true));
            assert_ne!(library(&runner, P0), order);
        } else {
            assert_eq!(library(&runner, P0), order);
        }
    }
}

/// A library in which nothing fits is shown all the same, and is shuffled.
#[test]
fn a_searched_library_without_a_find_waits_for_the_player() {
    let mut table = Table::new(2);
    let finale = finale(&mut table, 1);
    table.library(P0, &LANDS);
    let mut runner = table.start();
    let order = library(&runner, P0);

    cast_finale(&mut runner, finale, 1);
    search(&mut runner, &[Graveyard, Library]);
    assert_eq!(offered(&runner), vec![]);
    let seen = filter_state_for_viewer(runner.state(), P0);
    assert!(order.iter().all(|id| seen.objects[id].name == "Forest"));
    assert_eq!(
        legal_actions(runner.state()),
        vec![GameAction::SelectCards { cards: vec![] }]
    );
    take(&mut runner, &[]);
    finish(&mut runner);
    assert_ne!(library(&runner, P0), order);
}

#[test]
fn a_save_in_the_middle_of_the_question_goes_on_on_both_ways() {
    let mut table = Table::new(2);
    let finale = finale(&mut table, 2);
    let bear = table.add(P0, "Grizzly Bears", Zone::Graveyard);
    table.library(P0, &LANDS);
    let birds = table.library(P0, &["Birds of Paradise"])[0];
    let mut runner = table.start();
    let order = library(&runner, P0);
    cast_finale(&mut runner, finale, 2);

    let mut closed = reloaded(&runner);
    search(&mut closed, &[Graveyard]);
    let mut closed = reloaded(&closed);
    assert_eq!(offered(&closed), vec![bear]);
    take(&mut closed, &[bear]);
    finish(&mut closed);
    assert_eq!(zone(&closed, bear), Zone::Battlefield);
    assert_eq!(library(&closed, P0), order);

    let mut open = reloaded(&runner);
    search(&mut open, &[Graveyard, Library]);
    let mut open = reloaded(&open);
    assert_eq!(offered(&open), sorted(&[&[bear, birds]]));
    take(&mut open, &[birds]);
    finish(&mut open);
    assert_eq!(zone(&open, birds), Zone::Battlefield);
    let mut rest = order;
    rest.retain(|&card| card != birds);
    assert_ne!(library(&open, P0), rest);
}

// What may not be known or done.

/// Neither the player's own view nor an opponent's tells a library full of creatures from one
/// without any before it is searched; nor do the log lines.
#[test]
fn the_question_tells_nothing_about_the_library() {
    let shown = |cards: [&str; 6]| {
        let mut table = Table::new(2);
        let finale = finale(&mut table, 2);
        table.add(P0, "Grizzly Bears", Zone::Graveyard);
        table.library(P0, &cards);
        let mut runner = table.start();
        let mut answers = Answers {
            x: 2,
            ..Default::default()
        };
        cast_until(&mut runner, finale, "Priority", &mut answers);
        let mut log = Vec::new();
        while runner.waiting_for_kind() != ZONES {
            log.extend(act(&mut runner, GameAction::PassPriority).log_entries);
        }
        let views = [P0, P1].map(|viewer| {
            serde_json::to_value(filter_state_for_viewer(runner.state(), viewer))
                .expect("the view is written")
        });
        (
            views,
            serde_json::to_value(log).expect("the log is written"),
        )
    };
    let creatures = shown(["Birds of Paradise"; 6]);
    let lands = shown(["Forest"; 6]);
    assert_eq!(creatures.0[0], lands.0[0], "the player's view");
    assert_eq!(creatures.0[1], lands.0[1], "the opponent's view");
    assert_eq!(creatures.1, lands.1, "the log");
}

/// The answers don't grow with the library, and every one of them goes through.
#[test]
fn the_question_has_one_answer_for_each_choice_of_zones() {
    for creatures in [1, 99] {
        let mut table = Table::new(2);
        let finale = finale(&mut table, 2);
        let bear = table.add(P0, "Grizzly Bears", Zone::Graveyard);
        let elves = table.add(P0, "Llanowar Elves", Zone::Graveyard);
        table.library(P0, &vec!["Birds of Paradise"; creatures]);
        let mut runner = table.start();
        cast_finale(&mut runner, finale, 2);
        let answers = legal_actions(runner.state());
        assert_eq!(answers.len(), 3, "{answers:?}");
        for answer in answers {
            assert!(matches!(answer, GameAction::ChooseBranch { .. }));
            act(
                &mut GameRunner::from_state(runner.state().clone()),
                answer.clone(),
            );
        }
        refused(&runner, GameAction::ChooseBranch { index: 3 });
        search(&mut runner, &[Graveyard]);
        let answers = legal_actions(runner.state());
        assert_eq!(answers.len(), 2, "{answers:?}");
        for card in [bear, elves] {
            assert!(answers.contains(&GameAction::SelectCards { cards: vec![card] }));
        }
    }
}

// Cards that forbid or change searching a library. They apply where it is searched, and only there.

/// Ashiok, Dream Render: "Spells and abilities your opponents control can't cause their controller
/// to search their library." Mindlock Orb: "Players can't search libraries."
#[test]
fn with_a_forbidden_library_the_graveyard_stays_possible() {
    for lock in ["Ashiok, Dream Render", "Mindlock Orb"] {
        let mut table = Table::new(2);
        let finale = finale(&mut table, 2);
        table.battlefield(P1, lock);
        let bear = table.add(P0, "Grizzly Bears", Zone::Graveyard);
        table.library(P0, &["Birds of Paradise"]);
        table.library(P0, &LANDS);
        let mut runner = table.start();
        let order = library(&runner, P0);

        // One zone is left, so nothing is asked about it.
        let mut answers = Answers {
            x: 2,
            ..Default::default()
        };
        cast_until(&mut runner, finale, SEARCH, &mut answers);
        assert_eq!(answers.count(ZONES), 0, "{lock}");
        assert_eq!(offered(&runner), vec![bear], "{lock}");
        take(&mut runner, &[bear]);
        finish(&mut runner);
        assert_eq!(zone(&runner, bear), Zone::Battlefield, "{lock}");
        assert_eq!(library(&runner, P0), order, "{lock}");
    }
}

/// Aven Mindcensor: "If an opponent would search a library, that player searches the top four
/// cards of that library instead."
#[test]
fn aven_mindcensor_limits_the_library_and_not_the_graveyard() {
    let mut table = Table::new(2);
    let finale = finale(&mut table, 2);
    table.battlefield(P1, "Aven Mindcensor");
    let graveyard: Vec<_> = (0..6)
        .map(|_| table.add(P0, "Grizzly Bears", Zone::Graveyard))
        .collect();
    let cards = table.library(P0, &["Birds of Paradise"; 7]);
    let mut runner = table.start();

    cast_finale(&mut runner, finale, 2);
    let mut graveyard_alone = GameRunner::from_state(runner.state().clone());
    search(&mut graveyard_alone, &[Graveyard]);
    assert_eq!(offered(&graveyard_alone), sorted(&[&graveyard]));
    search(&mut runner, &[Graveyard, Library]);
    assert_eq!(offered(&runner), sorted(&[&graveyard, &cards[..4]]));
    take(&mut runner, &[cards[3]]);
    finish(&mut runner);
    assert_eq!(zone(&runner, cards[3]), Zone::Battlefield);
}

/// Opposition Agent: "You control your opponents while they're searching their libraries. While an
/// opponent is searching their library, they exile each card they find."
#[test]
fn opposition_agent_takes_over_with_the_library_and_not_before() {
    let mut table = Table::new(2);
    let finale = finale(&mut table, 2);
    table.battlefield(P1, "Opposition Agent");
    let bear = table.add(P0, "Grizzly Bears", Zone::Graveyard);
    let birds = table.library(P0, &["Birds of Paradise", "Forest", "Forest"])[0];
    let mut runner = table.start();
    cast_finale(&mut runner, finale, 2);
    assert_eq!(authorized_submitter(runner.state()), Some(P0));

    let mut closed = GameRunner::from_state(runner.state().clone());
    search(&mut closed, &[Graveyard]);
    assert_eq!(authorized_submitter(closed.state()), Some(P0));
    take(&mut closed, &[bear]);
    finish(&mut closed);
    assert_eq!(zone(&closed, bear), Zone::Battlefield);

    search(&mut runner, &[Graveyard, Library]);
    assert_eq!(authorized_submitter(runner.state()), Some(P1));
    take(&mut runner, &[birds]);
    finish(&mut runner);
    assert_eq!(zone(&runner, birds), Zone::Exile);
}

// Other printings of the clause.

/// Niambi, Faithful Healer: "When Niambi enters, you may search your library and/or graveyard for
/// a card named Teferi, Timebender, reveal it, and put it into your hand." The question which
/// zones comes after the yes, whatever lies in the graveyard.
#[test]
fn a_yes_leads_to_the_question_which_zones() {
    for in_graveyard in [false, true] {
        let mut table = Table::new(2);
        let niambi = table.hand(P0, "Niambi, Faithful Healer");
        table.mana(P0, &[(White, 1), (Blue, 2)]);
        table.library(P0, &LANDS);
        let deep = table.library(P0, &["Teferi, Timebender"])[0];
        let buried = in_graveyard.then(|| table.add(P0, "Teferi, Timebender", Zone::Graveyard));
        let mut runner = table.start();
        let order = library(&runner, P0);

        let mut answers = Answers::yes();
        cast_until(&mut runner, niambi, ZONES, &mut answers);
        assert_eq!(answers.count("OptionalEffectChoice"), 1);
        let found = buried.unwrap_or(deep);
        let from = if in_graveyard { Graveyard } else { Library };
        search(&mut runner, &[from]);
        assert_eq!(offered(&runner), vec![found]);
        take(&mut runner, &[found]);
        finish(&mut runner);
        assert_eq!(zone(&runner, found), Zone::Hand);
        if in_graveyard {
            assert_eq!(library(&runner, P0), order);
        } else {
            assert_ne!(library(&runner, P0), order[..LANDS.len()]);
        }
    }
}

#[test]
fn a_no_searches_nothing() {
    let mut table = Table::new(2);
    let niambi = table.hand(P0, "Niambi, Faithful Healer");
    table.mana(P0, &[(White, 1), (Blue, 2)]);
    table.library(P0, &LANDS);
    table.library(P0, &["Teferi, Timebender"]);
    let mut runner = table.start();
    let order = library(&runner, P0);
    let mut answers = Answers::default();
    cast(&mut runner, niambi, &mut answers);
    assert_eq!(answers.count("OptionalEffectChoice"), 1);
    assert_eq!(answers.count(ZONES), 0);
    assert_eq!(answers.count(SEARCH), 0);
    assert_eq!(library(&runner, P0), order);
}

/// Runed Crown: "you may search your library, hand, and/or graveyard for a Rune card and put it
/// onto the battlefield attached to this Equipment." Each choice of the three zones is an answer.
#[test]
fn hand_and_graveyard_can_be_searched_without_the_library() {
    for from in [Zone::Hand, Zone::Library] {
        let mut table = Table::new(2);
        let crown = table.hand(P0, "Runed Crown");
        table.mana(P0, &[(Colorless, 3)]);
        let buried = table.add(P0, "Rune of Might", Zone::Graveyard);
        let held = table.hand(P0, "Rune of Sustenance");
        table.library(P0, &LANDS);
        let deep = table.library(P0, &["Rune of Might"])[0];
        let mut runner = table.start();
        let order = library(&runner, P0);

        cast_until(&mut runner, crown, ZONES, &mut Answers::yes());
        assert_eq!(zone_options(&runner).len(), 7);
        let found = if from == Zone::Hand {
            search(&mut runner, &[Graveyard, Hand]);
            assert_eq!(offered(&runner), sorted(&[&[buried, held]]));
            held
        } else {
            search(&mut runner, &[Graveyard, Hand, Library]);
            assert_eq!(offered(&runner), sorted(&[&[buried, held, deep]]));
            deep
        };
        let shuffles = take(&mut runner, &[found]);
        assert_eq!(shuffles, usize::from(from == Zone::Library));
        finish(&mut runner);
        assert_eq!(zone(&runner, found), Zone::Battlefield);
        if from == Zone::Hand {
            // "When this Aura enters, draw a card": the top one, as it lay.
            assert_eq!(library(&runner, P0), order[1..]);
        }
    }
}

/// Gate to the Afterlife, activated: "Search your graveyard, hand, and/or library for a card named
/// God-Pharaoh's Gift and put it onto the battlefield."
#[test]
fn an_activated_search_can_stay_out_of_the_library() {
    let mut table = Table::new(2);
    let gate = table.battlefield(P0, "Gate to the Afterlife");
    table.mana(P0, &[(Colorless, 2)]);
    for _ in 0..6 {
        table.add(P0, "Grizzly Bears", Zone::Graveyard);
    }
    let gift = table.hand(P0, "God-Pharaoh's Gift");
    table.library(P0, &LANDS);
    let mut runner = table.start();
    let order = library(&runner, P0);
    activate_until(&mut runner, gate, 0, ZONES, &mut Answers::default());
    search(&mut runner, &[Graveyard, Hand]);
    assert_eq!(offered(&runner), vec![gift]);
    take(&mut runner, &[gift]);
    finish(&mut runner);
    assert_eq!(zone(&runner, gift), Zone::Battlefield);
    assert_eq!(library(&runner, P0), order);
}

/// The Five Doctors: "Search your library and/or graveyard for up to five Doctor cards, reveal
/// them, and put them into your hand."
#[test]
fn several_cards_can_come_from_the_graveyard_alone_or_from_both() {
    for open in [false, true] {
        let mut table = Table::new(2);
        let spell = table.hand(P0, "The Five Doctors");
        table.mana(P0, &[(Green, 1), (Colorless, 5)]);
        let fourth = table.add(P0, "The Fourth Doctor", Zone::Graveyard);
        let tenth = table.add(P0, "The Tenth Doctor", Zone::Graveyard);
        table.library(P0, &LANDS);
        let eleventh = table.library(P0, &["The Eleventh Doctor"])[0];
        let mut runner = table.start();
        let order = library(&runner, P0);
        cast_until(&mut runner, spell, ZONES, &mut Answers::default());
        let found = if open {
            search(&mut runner, &[Graveyard, Library]);
            vec![tenth, eleventh]
        } else {
            search(&mut runner, &[Graveyard]);
            vec![fourth, tenth]
        };
        assert!(may_take_nothing(&runner), "up to five");
        take(&mut runner, &found);
        finish(&mut runner);
        assert!(found.iter().all(|&id| zone(&runner, id) == Zone::Hand));
        if open {
            assert_ne!(library(&runner, P0), order[..LANDS.len()]);
        } else {
            assert_eq!(library(&runner, P0), order);
        }
    }
}

/// Auditore Ambush: "Target player searches their library and/or graveyard for a card named Ezio,
/// Blade of Vengeance, reveals it, and puts it into their hand. If they search their library this
/// way, they shuffle." The target decides, and the caster shows nothing of their own. "Choose one
/// or both": also with the first mode before it.
#[test]
fn a_targeted_player_decides_about_their_own_library() {
    for (open, modes) in [
        (false, vec![1]),
        (true, vec![1]),
        (false, vec![0, 1]),
        (true, vec![0, 1]),
    ] {
        let both = modes.contains(&0);
        let mut table = Table::new(2);
        let bears = [P0, P1].map(|player| table.battlefield(player, "Grizzly Bears"));
        let ambush = table.hand(P0, "Auditore Ambush");
        table.mana(P0, &[(Blue, 1), (Black, 1), (Colorless, 2)]);
        let buried = table.add(P1, "Ezio, Blade of Vengeance", Zone::Graveyard);
        table.library(P0, &LANDS);
        table.library(P1, &LANDS);
        let deep = table.library(P1, &["Ezio, Blade of Vengeance"])[0];
        let mut runner = table.start();
        let (own, theirs) = (library(&runner, P0), library(&runner, P1));

        let bounced = both.then_some(TargetRef::Object(bears[1]));
        let mut answers = Answers {
            modes,
            targets: bounced.into_iter().chain([TargetRef::Player(P1)]).collect(),
            ..Default::default()
        };
        cast_until(&mut runner, ambush, ZONES, &mut answers);
        assert_eq!(answers.targets, vec![], "a target is left");
        assert_eq!(authorized_submitter(runner.state()), Some(P1));
        let (from, found) = if open {
            (Library, deep)
        } else {
            (Graveyard, buried)
        };
        search(&mut runner, &[from]);
        assert_eq!(authorized_submitter(runner.state()), Some(P1));
        assert_eq!(offered(&runner), vec![found]);
        let end = act(&mut runner, GameAction::SelectCards { cards: vec![found] });
        let revealed: Vec<_> = end
            .events
            .iter()
            .filter_map(|event| match event {
                GameEvent::CardsRevealed { card_ids, .. } => Some(card_ids.clone()),
                _ => None,
            })
            .flatten()
            .collect();
        assert_eq!(revealed, vec![found]);
        finish(&mut runner);
        assert_eq!(zone(&runner, found), Zone::Hand);
        let creature = if both { Zone::Hand } else { Zone::Battlefield };
        assert_eq!(
            bears.map(|bear| zone(&runner, bear)),
            [Zone::Battlefield, creature]
        );
        assert_eq!(library(&runner, P0), own, "the caster's library");
        if open {
            assert_ne!(library(&runner, P1), theirs[..LANDS.len()]);
        } else {
            assert_eq!(library(&runner, P1), theirs);
        }
    }
}

/// Auditore Ambush, the first mode alone: "Return target creature to its owner's hand." Nobody
/// searches.
#[test]
fn a_search_in_a_mode_that_was_not_chosen_does_not_happen() {
    let mut table = Table::new(2);
    let ambush = table.hand(P0, "Auditore Ambush");
    table.mana(P0, &[(Blue, 1), (Black, 1), (Colorless, 2)]);
    let bears = [P0, P1].map(|player| table.battlefield(player, "Grizzly Bears"));
    for player in [P0, P1] {
        table.add(player, "Ezio, Blade of Vengeance", Zone::Graveyard);
        table.library(player, &LANDS);
    }
    let mut runner = table.start();
    let order = [P0, P1].map(|player| library(&runner, player));

    let mut answers = Answers {
        modes: vec![0],
        ..Answers::targeting(&[bears[1]])
    };
    cast(&mut runner, ambush, &mut answers);
    assert_eq!(answers.targets, vec![], "a target is left");
    assert_eq!(answers.count(ZONES), 0);
    assert_eq!(answers.count(SEARCH), 0);
    finish(&mut runner);
    assert_eq!(
        bears.map(|bear| zone(&runner, bear)),
        [Zone::Battlefield, Zone::Hand]
    );
    assert_eq!([P0, P1].map(|player| library(&runner, player)), order);
}

/// Verdant Crescendo: "Search your library and graveyard for a card named Nissa, Nature's Artisan,
/// reveal it, put it into your hand, then shuffle." With "and", both are searched, unasked.
#[test]
fn library_and_graveyard_are_both_searched() {
    let mut table = Table::new(2);
    let spell = table.hand(P0, "Verdant Crescendo");
    table.mana(P0, &[(Green, 1), (Colorless, 3)]);
    let nissa = table.add(P0, "Nissa, Nature's Artisan", Zone::Graveyard);
    let forest = table.library(P0, &LANDS)[0];
    let mut runner = table.start();
    let mut answers = Answers::default();
    cast_until(&mut runner, spell, SEARCH, &mut answers);
    take(&mut runner, &[forest]);
    settle_until(&mut runner, SEARCH, &mut answers);
    assert_eq!(answers.count(ZONES), 0);
    assert_eq!(offered(&runner), vec![nissa]);
    let order = library(&runner, P0);
    take(&mut runner, &[nissa]);
    finish(&mut runner);
    assert_eq!(zone(&runner, nissa), Zone::Hand);
    assert_ne!(library(&runner, P0), order);
}

// Short cards of the class, each played with its whole text: once with the card in the graveyard
// and the library left alone, once with the card in the library.

/// What the rest of a card's text acts on.
struct Board {
    own_bear: ObjectId,
    their_bear: ObjectId,
    /// Tapped.
    their_elves: ObjectId,
    /// 6/6.
    their_dreadmaw: ObjectId,
    /// The card itself.
    played: ObjectId,
}

struct Short {
    name: &'static str,
    finds: &'static str,
    /// The targets it is cast with.
    targets: fn(&Board) -> Vec<TargetRef>,
    /// The rest of the card's text, once it has resolved.
    rest: fn(&mut GameRunner, &Board),
}

fn no_targets(_: &Board) -> Vec<TargetRef> {
    vec![]
}

fn their_bear(board: &Board) -> Vec<TargetRef> {
    vec![TargetRef::Object(board.their_bear)]
}

fn both_bears(board: &Board) -> Vec<TargetRef> {
    vec![
        TargetRef::Object(board.own_bear),
        TargetRef::Object(board.their_bear),
    ]
}

fn creature(runner: &GameRunner, board: &Board, size: (i32, i32), keywords: &[KeywordKind]) {
    assert_eq!(zone(runner, board.played), Zone::Battlefield);
    assert_eq!(power_toughness(runner, board.played), size);
    for &keyword in keywords {
        assert!(runner.state().objects[&board.played].has_keyword_kind(keyword));
    }
}

fn sizes(runner: &GameRunner, board: &Board) -> [(i32, i32); 2] {
    [board.own_bear, board.their_bear].map(|bear| power_toughness(runner, bear))
}

const SHORT: &[Short] = &[
    Short {
        name: "Ashiok's Forerunner",
        finds: "Ashiok, Sculptor of Fears",
        targets: no_targets,
        rest: |runner, board| creature(runner, board, (3, 3), &[KeywordKind::Flash]),
    },
    Short {
        name: "Delivery Moogle",
        finds: "Sol Ring",
        targets: no_targets,
        rest: |runner, board| creature(runner, board, (3, 2), &[KeywordKind::Flying]),
    },
    Short {
        name: "Domri's Nodorog",
        finds: "Domri, City Smasher",
        targets: no_targets,
        rest: |runner, board| creature(runner, board, (5, 2), &[KeywordKind::Trample]),
    },
    Short {
        name: "Ethereal Elk",
        finds: "Vivien, Nature's Avenger",
        targets: no_targets,
        rest: |runner, board| creature(runner, board, (3, 3), &[KeywordKind::Trample]),
    },
    Short {
        name: "Fang-Druid Summoner",
        finds: "Grizzly Bears",
        targets: no_targets,
        rest: |runner, board| creature(runner, board, (2, 4), &[KeywordKind::Reach]),
    },
    Short {
        name: "Goldmane Griffin",
        finds: "Ajani, Inspiring Leader",
        targets: no_targets,
        rest: |runner, board| {
            let keywords = [KeywordKind::Flying, KeywordKind::Vigilance];
            creature(runner, board, (3, 2), &keywords);
        },
    },
    Short {
        name: "Niambi, Faithful Healer",
        finds: "Teferi, Timebender",
        targets: no_targets,
        rest: |runner, board| creature(runner, board, (2, 2), &[]),
    },
    Short {
        name: "Rowan's Stalwarts",
        finds: "Rowan, Fearless Sparkmage",
        targets: no_targets,
        rest: |runner, board| creature(runner, board, (5, 2), &[]),
    },
    Short {
        name: "Sorin's Guide",
        finds: "Sorin, Vampire Lord",
        targets: no_targets,
        rest: |runner, board| creature(runner, board, (4, 2), &[]),
    },
    Short {
        name: "Sun-Blessed Mount",
        finds: "Huatli, Dinosaur Knight",
        targets: no_targets,
        rest: |runner, board| creature(runner, board, (4, 4), &[]),
    },
    Short {
        name: "Garruk's Warsteed",
        finds: "Garruk, Savage Herald",
        targets: no_targets,
        rest: |runner, board| creature(runner, board, (3, 5), &[KeywordKind::Vigilance]),
    },
    Short {
        name: "Teferi's Wavecaster",
        finds: "Teferi, Timeless Voyager",
        targets: no_targets,
        rest: |runner, board| creature(runner, board, (3, 3), &[KeywordKind::Flash]),
    },
    Short {
        name: "Tower Winder",
        finds: "Command Tower",
        targets: no_targets,
        rest: |runner, board| {
            let keywords = [KeywordKind::Reach, KeywordKind::Deathtouch];
            creature(runner, board, (1, 1), &keywords);
        },
    },
    Short {
        name: "Yanling's Harbinger",
        finds: "Mu Yanling, Celestial Wind",
        targets: no_targets,
        rest: |runner, board| creature(runner, board, (2, 4), &[KeywordKind::Flying]),
    },
    // "Creatures you control get +1/+1."
    Short {
        name: "Gideon's Resolve",
        finds: "Gideon, Martial Paragon",
        targets: no_targets,
        rest: |runner, board| assert_eq!(sizes(runner, board), [(3, 3), (2, 2)]),
    },
    // "{T}: Add {U}, {B}, or {R}."
    Short {
        name: "Visage of Bolas",
        finds: "Nicol Bolas, the Deceiver",
        targets: no_targets,
        rest: |runner, board| {
            for colour in [Blue, Black, Red] {
                let mut runner = GameRunner::from_state(runner.state().clone());
                let before = mana_pool(&runner, P0).get(&colour).copied().unwrap_or(0);
                tap_for_mana(&mut runner, board.played, Some(colour));
                assert_eq!(mana_pool(&runner, P0)[&colour], before + 1);
                assert!(tapped(&runner, board.played));
            }
        },
    },
    // "Equipped creature gets +2/+0 and has trample. Equip {2}"
    Short {
        name: "Raven Clan War-Axe",
        finds: "Eivor, Battle-Ready",
        targets: no_targets,
        rest: |runner, board| {
            let mut answers = Answers::targeting(&[board.own_bear]);
            activate(runner, board.played, 0, &mut answers);
            assert_eq!(sizes(runner, board), [(4, 2), (2, 2)]);
            let bear = &runner.state().objects[&board.own_bear];
            assert!(bear.has_keyword_kind(KeywordKind::Trample));
        },
    },
    // "Destroy target creature. Angrath's Fury deals 3 damage to target player or planeswalker."
    Short {
        name: "Angrath's Fury",
        finds: "Angrath, Minotaur Pirate",
        targets: |board| vec![TargetRef::Object(board.their_bear), TargetRef::Player(P1)],
        rest: |runner, board| {
            assert_eq!(zone(runner, board.their_bear), Zone::Graveyard);
            assert_eq!(life(runner, P1), 17);
        },
    },
    // "Put a +1/+1 counter on each of up to two target creatures."
    Short {
        name: "Basri's Aegis",
        finds: "Basri, Devoted Paladin",
        targets: both_bears,
        rest: |runner, board| assert_eq!(sizes(runner, board), [(3, 3), (3, 3)]),
    },
    // "Put up to one target tapped creature on top of its owner's library."
    Short {
        name: "Dovin's Dismissal",
        finds: "Dovin, Architect of Law",
        targets: |board| vec![TargetRef::Object(board.their_elves)],
        rest: |runner, board| assert_eq!(library(runner, P1)[0], board.their_elves),
    },
    // "Put a +1/+1 counter on each creature you control."
    Short {
        name: "Gideon's Battle Cry",
        finds: "Gideon, the Oathsworn",
        targets: no_targets,
        rest: |runner, board| assert_eq!(sizes(runner, board), [(3, 3), (2, 2)]),
    },
    // "Return up to two target creatures to their owner's hand."
    Short {
        name: "Grasping Current",
        finds: "Jace, Ingenious Mind-Mage",
        targets: both_bears,
        rest: |runner, board| {
            let bears = [board.own_bear, board.their_bear];
            assert_eq!(bears.map(|bear| zone(runner, bear)), [Zone::Hand; 2]);
        },
    },
    // As Grasping Current.
    Short {
        name: "Jace's Ruse",
        finds: "Jace, Arcane Strategist",
        targets: both_bears,
        rest: |runner, board| {
            let bears = [board.own_bear, board.their_bear];
            assert_eq!(bears.map(|bear| zone(runner, bear)), [Zone::Hand; 2]);
        },
    },
    Short {
        name: "Rhythmic Water Vortex",
        finds: "Mu Yanling",
        targets: both_bears,
        rest: |runner, board| {
            let bears = [board.own_bear, board.their_bear];
            assert_eq!(bears.map(|bear| zone(runner, bear)), [Zone::Hand; 2]);
        },
    },
    // "Liberating Combustion deals 6 damage to target creature."
    Short {
        name: "Liberating Combustion",
        finds: "Chandra, Pyrogenius",
        targets: |board| vec![TargetRef::Object(board.their_dreadmaw)],
        rest: |runner, board| assert_eq!(zone(runner, board.their_dreadmaw), Zone::Graveyard),
    },
    // "Destroy target creature."
    Short {
        name: "Tezzeret's Betrayal",
        finds: "Tezzeret, Master of Metal",
        targets: their_bear,
        rest: |runner, board| assert_eq!(zone(runner, board.their_bear), Zone::Graveyard),
    },
    Short {
        name: "Liliana's Scorn",
        finds: "Liliana, Death Mage",
        targets: their_bear,
        rest: |runner, board| assert_eq!(zone(runner, board.their_bear), Zone::Graveyard),
    },
    // "Creatures you control have base power and toughness 3/3 until end of turn."
    Short {
        name: "Oko's Hospitality",
        finds: "Oko, the Trickster",
        targets: no_targets,
        rest: |runner, board| {
            assert_eq!(sizes(runner, board), [(3, 3), (2, 2)]);
            pass_until(runner, Phase::Upkeep, &mut Answers::default());
            assert_eq!(sizes(runner, board), [(2, 2), (2, 2)]);
        },
    },
    // "Return target creature to its owner's hand."
    Short {
        name: "Ral's Dispersal",
        finds: "Ral, Caller of Storms",
        targets: their_bear,
        rest: |runner, board| assert_eq!(zone(runner, board.their_bear), Zone::Hand),
    },
    // "Target opponent loses 4 life." The only opponent is the target without a question.
    Short {
        name: "Vraska's Scorn",
        finds: "Vraska, Scheming Gorgon",
        targets: no_targets,
        rest: |runner, _| assert_eq!(life(runner, P1), 16),
    },
    // "Destroy target creature. You gain life equal to its toughness."
    Short {
        name: "Vraska's Stoneglare",
        finds: "Vraska, Regal Gorgon",
        targets: their_bear,
        rest: |runner, board| {
            assert_eq!(zone(runner, board.their_bear), Zone::Graveyard);
            assert_eq!(life(runner, P0), 22);
        },
    },
];

#[test]
fn the_short_cards_of_the_class_play_as_they_read() {
    for card in SHORT {
        for from in [Zone::Graveyard, Zone::Library] {
            let mut table = Table::new(2);
            let played = table.hand(P0, card.name);
            table.mana(P0, &[White, Blue, Black, Red, Green].map(|kind| (kind, 4)));
            let board = Board {
                own_bear: table.battlefield(P0, "Grizzly Bears"),
                their_bear: table.battlefield(P1, "Grizzly Bears"),
                their_elves: table.battlefield(P1, "Llanowar Elves"),
                their_dreadmaw: table.battlefield(P1, "Colossal Dreadmaw"),
                played,
            };
            for player in [P0, P1] {
                table.library(player, &LANDS);
            }
            let found = table.add(P0, card.finds, from);
            let mut runner = table.start();
            let elves = runner.state_mut().objects.get_mut(&board.their_elves);
            elves.expect("on the battlefield").tapped = true;
            let order = library(&runner, P0);

            let mut answers = Answers {
                targets: (card.targets)(&board),
                accept: true,
                ..Default::default()
            };
            cast_until(&mut runner, played, ZONES, &mut answers);
            assert_eq!(answers.targets, vec![], "{}: a target is left", card.name);
            search(&mut runner, &[from]);
            assert_eq!(offered(&runner), vec![found], "{}, {from:?}", card.name);
            let result = act(&mut runner, GameAction::SelectCards { cards: vec![found] });
            let moves = result.events.iter().filter(|event| {
                matches!(event, GameEvent::ZoneChanged { object_id, .. } if *object_id == found)
            });
            assert_eq!(moves.count(), 1, "{}, {from:?}", card.name);
            let shuffles = count(&result.events, PlayerActionKind::ShuffledLibrary);
            assert_eq!(
                shuffles,
                usize::from(from == Zone::Library),
                "{}",
                card.name
            );
            finish(&mut runner);
            assert_eq!(zone(&runner, found), Zone::Hand, "{}, {from:?}", card.name);
            if from == Zone::Graveyard {
                assert_eq!(library(&runner, P0), order, "{}", card.name);
            }
            (card.rest)(&mut runner, &board);
        }
    }
}
