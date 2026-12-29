//! The results of a run and the comparison of two, from records made by hand.

use std::collections::{BTreeMap, BTreeSet};

use engine::game::deck_loading::{DeckList, PlayerDeckList};
use engine::types::events::LossReason;
use engine::types::scheduled_event::{EventAim, EventTiming, ScheduledEventRequest};
use phase_ai::game_plan::{GamePlan, PlanRule, Until};
use solo_bots::report::{
    CardDamage, CardFate, CardKind, Change, Clarity, DeckCards, Ending, Estimate, EventChange,
    Fate, GameRecord, LandDrop, RunSettings, RunSummary, StuckReason, TurnRecord, TurnSummary,
    WayToWin,
};
use solo_bots::summary::{compare, PlayedRun};

/// Of a run without a game plan.
fn summarize(games: &[GameRecord]) -> RunSummary {
    solo_bots::summary::summarize(games, &GamePlan::default())
}

fn game(number: u32, ending: Ending) -> GameRecord {
    GameRecord {
        number,
        ending,
        own_turns: 1,
        turns: Vec::new(),
        damage: BTreeMap::new(),
        cards: Vec::new(),
    }
}

fn won(number: u32, turn: u32) -> GameRecord {
    won_by(number, turn, &[LossReason::LifeTotal], None)
}

fn won_by(number: u32, turn: u32, reasons: &[LossReason], card: Option<&str>) -> GameRecord {
    game(
        number,
        Ending::Won {
            turn,
            reasons: reasons.iter().copied().collect(),
            card: card.map(str::to_string),
        },
    )
}

fn lost(number: u32, turn: u32) -> GameRecord {
    game(
        number,
        Ending::LostToOwnCards {
            turn,
            reasons: BTreeSet::from([LossReason::DrewFromEmptyLibrary]),
            card: None,
        },
    )
}

fn stalled(number: u32) -> GameRecord {
    game(
        number,
        Ending::Stalled {
            reason: "no move".to_string(),
        },
    )
}

fn crashed(number: u32) -> GameRecord {
    game(
        number,
        Ending::Crashed {
            message: "no luck".to_string(),
        },
    )
}

fn close_to(value: f64, expected: f64) -> bool {
    (value - expected).abs() < 0.005
}

#[test]
fn the_middle_and_the_mean_of_five_games() {
    let games = [
        won(1, 9),
        won(2, 12),
        game(3, Ending::TurnLimit),
        won(4, 8),
        won(5, 9),
    ];
    let summary = summarize(&games);
    assert_eq!((summary.games, summary.won, summary.no_win), (5, 4, 1));
    assert_eq!(summary.typical_win, Some(9));
    assert_eq!(summary.earliest_win, Some(8));
    assert_eq!(summary.won_by_turn.len(), 20);
    assert_eq!(summary.won_by_turn[6..12], [0, 1, 3, 3, 3, 4]);
    assert_eq!(summary.won_by_turn[19], 4);
    let average = summary.average_win.expect("four games were won");
    assert!(close_to(average.value, 11.8), "{average:?}");
    // The sample's standard deviation is 5.357; 2.776 is the t value for five games.
    let margin = average.margin.expect("five games");
    assert!(close_to(margin, 2.776 * 5.3572 / 5_f64.sqrt()), "{margin}");
}

/// From 31 games on the t value is worked out and no longer looked up: 2.021 for 41 games.
#[test]
fn the_margin_of_many_games() {
    let games: Vec<GameRecord> = (1..=41).map(|n| won(n, 8 + 2 * (n % 2))).collect();
    let average = summarize(&games).average_win.expect("all were won");
    let deviation = (41.0_f64 * 0.25 * (1.0 - 1.0 / 41.0_f64.powi(2)) / 40.0).sqrt() * 2.0;
    let margin = average.margin.expect("41 games");
    assert!(
        close_to(margin, 2.021 * deviation / 41.0_f64.sqrt()),
        "{margin}"
    );
}

/// Of four games, two are won by turn 8: that is what the player can expect to see.
#[test]
fn an_even_number_of_games_takes_the_earlier_middle() {
    let games = [won(1, 7), won(2, 8), won(3, 10), won(4, 15)];
    assert_eq!(summarize(&games).typical_win, Some(8));
    let half = [won(1, 7), won(2, 8), lost(3, 4), lost(4, 5)];
    assert_eq!(summarize(&half).typical_win, Some(8));
}

#[test]
fn one_game_has_no_margin() {
    let summary = summarize(&[won(1, 7)]);
    assert_eq!(summary.typical_win, Some(7));
    assert_eq!(
        summary.average_win,
        Some(Estimate {
            value: 7.0,
            margin: None
        })
    );
}

#[test]
fn a_run_without_a_win() {
    let summary = summarize(&[
        game(1, Ending::TurnLimit),
        game(2, Ending::TurnLimit),
        lost(3, 6),
    ]);
    assert_eq!((summary.won, summary.no_win), (0, 2));
    assert_eq!(summary.lost_to_own_cards, 1);
    assert_eq!(summary.typical_win, None);
    assert_eq!(summary.earliest_win, None);
    assert_eq!(summary.average_win, None);
    assert_eq!(summary.won_by_turn, [0; 20]);
    assert_eq!(summary.ways, []);
}

#[test]
fn a_run_without_games() {
    let summary = summarize(&[]);
    assert_eq!((summary.games, summary.won, summary.no_win), (0, 0, 0));
    assert_eq!(summary.typical_win, None);
    assert_eq!(summary.average_win, None);
    assert_eq!(summary.turns, []);
}

#[test]
fn crashed_and_stalled_games_only_count_as_games() {
    let mut broken = [crashed(9), stalled(4), stalled(2), crashed(1)];
    for game in &mut broken {
        game.damage = BTreeMap::from([("Savannah Lions".to_string(), 3)]);
        game.turns = vec![turn(LandDrop::NoLandInHand, 1)];
        game.cards = vec![fate("Savannah Lions", Fate::Other)];
    }
    let games = [&broken[..], &[won(3, 8), won(5, 8)]].concat();
    let summary = summarize(&games);
    assert_eq!((summary.games, summary.won, summary.no_win), (6, 2, 0));
    assert_eq!(summary.stalled, [2, 4]);
    assert_eq!(summary.crashed, [1, 9]);
    assert_eq!(summary.average_win.map(|average| average.value), Some(8.0));
    assert_eq!(summary.damage, []);
    assert_eq!(summary.cards, []);
    assert_eq!(summary.turns, []);
}

#[test]
fn a_game_counts_for_one_way_to_win() {
    use LossReason::{CommanderDamage, LifeTotal, OpponentWon};
    let games = [
        won_by(1, 8, &[LifeTotal], None),
        won_by(2, 8, &[OpponentWon], Some("Maze's End")),
        // Dealt by the commander, and the last of the life as well.
        won_by(3, 8, &[CommanderDamage, LifeTotal], None),
        won_by(4, 8, &[LifeTotal, OpponentWon], Some("Maze's End")),
        won_by(5, 8, &[CommanderDamage], None),
        won_by(6, 8, &[LifeTotal], None),
        lost(7, 8),
    ];
    let way = |reason, card: Option<&str>, games| WayToWin {
        reason,
        card: card.map(str::to_string),
        games,
    };
    assert_eq!(
        summarize(&games).ways,
        [
            way(LifeTotal, None, 3),
            way(OpponentWon, Some("Maze's End"), 2),
            way(CommanderDamage, None, 1),
        ]
    );
}

#[test]
fn damage_is_summed_by_card_most_first() {
    let mut games = [won(1, 8), won(2, 9), lost(3, 9)];
    let damage = |cards: &[(&str, u32)]| {
        cards
            .iter()
            .map(|&(card, amount)| (card.to_string(), amount))
            .collect::<BTreeMap<_, _>>()
    };
    games[0].damage = damage(&[("Savannah Lions", 12), ("Serra Angel", 4)]);
    games[1].damage = damage(&[("Serra Angel", 20), ("Soldier", 12)]);
    let card = |card: &str, total| CardDamage {
        card: card.to_string(),
        total,
    };
    assert_eq!(
        summarize(&games).damage,
        [
            card("Serra Angel", 24),
            card("Savannah Lions", 12),
            card("Soldier", 12),
        ]
    );
}

fn fate(card: &str, fate: Fate) -> CardFate {
    CardFate {
        card: card.to_string(),
        kind: if card == "Plains" {
            CardKind::Land
        } else {
            CardKind::Spell
        },
        seen_on: 0,
        fate,
    }
}

#[test]
fn cards_are_counted_by_copy() {
    let mut games = [won(1, 8), won(2, 9)];
    let stuck = |why, turns| Fate::Stuck { why, turns };
    games[0].cards = vec![
        fate("Serra Angel", Fate::Played { turn: 5 }),
        fate("Serra Angel", stuck(StuckReason::TooExpensive, 4)),
        fate("Plains", Fate::Played { turn: 1 }),
    ];
    games[1].cards = vec![
        fate("Serra Angel", Fate::Played { turn: 8 }),
        fate("Serra Angel", Fate::Other),
        fate("Serra Angel", stuck(StuckReason::TooExpensive, 2)),
        fate("Serra Angel", stuck(StuckReason::HeldByBot, 2)),
        fate("Counterspell", stuck(StuckReason::NothingToAnswer, 9)),
    ];
    let summary = summarize(&games);
    let names: Vec<&str> = summary
        .cards
        .iter()
        .map(|card| card.card.as_str())
        .collect();
    assert_eq!(names, ["Counterspell", "Plains", "Serra Angel"]);
    let [counterspell, plains, angel] = summary.cards.as_slice() else {
        panic!("three cards");
    };
    assert_eq!((counterspell.seen, counterspell.played), (1, 0));
    assert_eq!(counterspell.average_turn_played, None);
    assert_eq!(plains.kind, CardKind::Land);
    assert_eq!(angel.kind, CardKind::Spell);
    assert_eq!((angel.seen, angel.played), (6, 2));
    assert_eq!(angel.average_turn_played, Some(6.5));
    assert_eq!(
        angel.stuck,
        BTreeMap::from([(StuckReason::TooExpensive, 2), (StuckReason::HeldByBot, 1)])
    );
}

type Stuck = BTreeMap<String, BTreeMap<StuckReason, u32>>;

/// The player's own rule isn't a mistake of the bot. What a card lacked otherwise stays.
#[test]
fn a_card_that_the_plan_saves_was_not_held_by_the_bot() {
    let save = |card: &str, until| PlanRule::SaveUntil {
        card: card.to_string(),
        until,
    };
    let early = |card: &str| PlanRule::PlayEarly {
        card: card.to_string(),
    };
    let plan = GamePlan {
        rules: vec![
            save("Overrun", Until::ItWins),
            save("Exsanguinate", Until::XIsAtLeast { x: 10 }),
            save("Biovisionary", Until::Turn { turn: 8 }),
            // Of two rules about one card the first counts.
            early("Serra Angel"),
            save("Serra Angel", Until::Creatures { count: 5 }),
        ],
    };
    // The first ends in the eighth own turn, the second goes on after it.
    let games: Vec<GameRecord> = [(1, 8), (2, 9)]
        .map(|(number, own_turns)| {
            let stuck = |card, why| fate(card, Fate::Stuck { why, turns: 3 });
            GameRecord {
                own_turns,
                cards: vec![
                    stuck("Overrun", StuckReason::HeldByBot),
                    stuck("Overrun", StuckReason::TooExpensive),
                    stuck("Exsanguinate", StuckReason::ManaWentElsewhere),
                    stuck("Biovisionary", StuckReason::HeldByBot),
                    stuck("Serra Angel", StuckReason::HeldByBot),
                    stuck("Darksteel Reactor", StuckReason::HeldByBot),
                ],
                ..won(number, own_turns)
            }
        })
        .into();
    let stuck = |plan: &GamePlan| -> Stuck {
        let summary = solo_bots::summary::summarize(&games, plan);
        let cards = summary.cards.into_iter();
        cards.map(|card| (card.card, card.stuck)).collect()
    };
    let expected = |cards: [(&str, &[(StuckReason, u32)]); 5]| -> Stuck {
        cards
            .into_iter()
            .map(|(card, why)| (card.to_string(), why.iter().copied().collect()))
            .collect()
    };
    assert_eq!(
        stuck(&plan),
        expected([
            (
                "Overrun",
                &[
                    (StuckReason::SavedByPlan, 2),
                    (StuckReason::TooExpensive, 2)
                ]
            ),
            ("Exsanguinate", &[(StuckReason::SavedByPlan, 2)]),
            // Once its turn is over, the bot itself has kept it.
            (
                "Biovisionary",
                &[(StuckReason::SavedByPlan, 1), (StuckReason::HeldByBot, 1)]
            ),
            ("Serra Angel", &[(StuckReason::HeldByBot, 2)]),
            ("Darksteel Reactor", &[(StuckReason::HeldByBot, 2)]),
        ])
    );
    let without = stuck(&GamePlan::default());
    assert!(without
        .values()
        .all(|why| !why.contains_key(&StuckReason::SavedByPlan)));
}

fn turn(land: LandDrop, mana_unused: u32) -> TurnRecord {
    TurnRecord { land, mana_unused }
}

#[test]
fn turns_are_summed_over_the_games_that_came_to_them() {
    let mut games = [won(1, 3), won(2, 4), won(3, 2)];
    games[0].turns = vec![turn(LandDrop::Played, 0), turn(LandDrop::LandKept, 1)];
    games[1].turns = vec![
        turn(LandDrop::Played, 1),
        turn(LandDrop::NoLandInHand, 2),
        turn(LandDrop::Played, 5),
    ];
    games[2].turns = vec![turn(LandDrop::Played, 1)];
    let summary = |games, no_land_played, no_land_in_hand, mana_unused| TurnSummary {
        games,
        no_land_played,
        no_land_in_hand,
        mana_unused,
    };
    assert_eq!(
        summarize(&games).turns,
        [
            summary(3, 0, 0, 2.0 / 3.0),
            summary(2, 2, 1, 1.5),
            summary(1, 0, 0, 5.0),
        ]
    );
}

/// Games finish in any order.
#[test]
fn the_order_of_the_games_changes_nothing() {
    let mut games: Vec<GameRecord> = (1..=40)
        .map(|number| match number % 7 {
            0 => crashed(number),
            1 => game(number, Ending::TurnLimit),
            2 => lost(number, 6),
            _ => won(number, 5 + number % 11),
        })
        .collect();
    for (at, game) in games.iter_mut().enumerate() {
        game.damage = BTreeMap::from([(format!("Card {}", at % 5), at as u32)]);
        game.turns = vec![turn(LandDrop::Played, at as u32 % 4); at % 6];
        game.cards = vec![fate("Serra Angel", Fate::Played { turn: at as u32 })];
    }
    let summary = summarize(&games);
    games.sort_by_key(|game| (game.number * 17) % 41);
    assert_eq!(summarize(&games), summary);
    games.reverse();
    assert_eq!(summarize(&games), summary);
}

/// Settings and card names of a run, for [`compare`].
struct Run {
    settings: RunSettings,
    cards: DeckCards,
    games: Vec<GameRecord>,
}

impl Run {
    fn of(games: Vec<GameRecord>) -> Self {
        Self {
            settings: RunSettings {
                deck_name: "Made up".to_string(),
                deck_list: DeckList::default(),
                games: 5,
                plan: Default::default(),
            },
            cards: DeckCards::default(),
            games,
        }
    }

    fn played(&self) -> PlayedRun<'_> {
        PlayedRun {
            settings: &self.settings,
            cards: &self.cards,
            games: &self.games,
        }
    }
}

#[test]
fn a_constant_difference_is_clear() {
    let first = Run::of((1..=10).map(|number| won(number, 5 + number)).collect());
    let second = Run::of((1..=10).map(|number| won(number, 7 + number)).collect());
    let comparison = compare(first.played(), second.played()).expect("ten games");
    assert_eq!(comparison.games, 10);
    let two_turns = Estimate {
        value: 2.0,
        margin: Some(0.0),
    };
    assert_eq!(comparison.turns, two_turns);
    assert_eq!(comparison.turns_difference, Clarity::Clear);
    // All games were won in both.
    assert_eq!(comparison.won.value, 0.0);
    assert_eq!(comparison.won_difference, Clarity::NotClear);

    let back = compare(second.played(), first.played()).expect("ten games");
    assert_eq!(back.turns.value, -2.0);
    assert_eq!(back.turns_difference, Clarity::Clear);
}

#[test]
fn a_difference_within_its_margin_is_not_clear() {
    let first = Run::of((1..=4).map(|number| won(number, 10)).collect());
    let second = Run::of(vec![won(1, 9), won(2, 13), won(3, 10), won(4, 12)]);
    let comparison = compare(first.played(), second.played()).expect("four games");
    assert_eq!(comparison.turns.value, 1.0);
    let margin = comparison.turns.margin.expect("four games");
    assert!(close_to(margin, 3.182 * 1.8257 / 2.0), "{margin}");
    assert_eq!(comparison.turns_difference, Clarity::NotClear);
}

#[test]
fn only_games_that_both_runs_have_are_compared() {
    let first = Run::of(vec![won(1, 8), won(2, 9), game(3, Ending::TurnLimit)]);
    let second = Run::of(vec![
        won(5, 4),
        won(3, 11),
        won(4, 4),
        game(1, Ending::TurnLimit),
        won(2, 9),
    ]);
    let comparison = compare(first.played(), second.played()).expect("three games");
    assert_eq!(comparison.games, 3);
    // 13 later, the same, 10 earlier.
    assert_eq!(comparison.turns.value, 1.0);
    assert_eq!(comparison.won.value, 0.0);

    // One that crashed or stalled in either run says nothing.
    let broken = Run::of(vec![crashed(1), won(2, 10), stalled(3)]);
    let comparison = compare(first.played(), broken.played()).expect("one game");
    assert_eq!(comparison.games, 1);
    assert_eq!(comparison.turns.margin, None);
    assert_eq!(comparison.turns_difference, Clarity::NotClear);
    let others = Run::of(vec![won(7, 8), crashed(2)]);
    assert_eq!(compare(first.played(), others.played()), None);
}

#[test]
fn games_won_are_compared_in_percent() {
    let first = Run::of((1..=20).map(|number| won(number, 10)).collect());
    let second = Run::of(
        (1..=20)
            .map(|number| match number % 4 {
                0 => lost(number, 5),
                _ => won(number, 10),
            })
            .collect(),
    );
    let comparison = compare(first.played(), second.played()).expect("twenty games");
    assert_eq!(comparison.won.value, -25.0);
    assert_eq!(comparison.won_difference, Clarity::Clear);
}

#[test]
fn what_changed_between_two_runs() {
    let names = |cards: &[&str]| -> Vec<String> { cards.iter().map(|c| c.to_string()).collect() };
    let event = |after_turn, card: &str| ScheduledEventRequest {
        after_turn,
        card: card.to_string(),
        aim: EventAim::default(),
        timing: EventTiming::default(),
    };
    let wipe = event(6, "Wrath of God");
    let later = event(8, "Wrath of God");
    let mut first = Run::of(vec![won(1, 8)]);
    first.cards.cards = names(&["Isamaru", "Plains", "Plains", "Serra Angel"]);
    first.cards.commanders = names(&["Isamaru"]);
    let mut second = Run::of(vec![won(1, 8)]);
    second.cards.cards = names(&["Plains", "Savannah Lions", "Savannah Lions", "Isamaru"]);
    second.cards.commanders = names(&["Isamaru"]);
    let change =
        |first: &Run, second: &Run| compare(first.played(), second.played()).unwrap().change;

    let changed = change(&first, &second);
    assert_eq!(changed.cards_in, ["Savannah Lions", "Savannah Lions"]);
    assert_eq!(changed.cards_out, ["Plains", "Serra Angel"]);
    assert_eq!(changed.events, EventChange::Same);
    assert_eq!(changed.opponents, Change::Same);

    assert_eq!(changed.commanders, Change::Same);

    second.cards.cards = names(&["Serra Angel", "Plains", "Isamaru", "Plains"]);
    let same = change(&first, &second);
    assert!(same.cards_in.is_empty() && same.cards_out.is_empty());

    // The angel leads the same cards.
    second.cards.commanders = names(&["Serra Angel"]);
    let led = change(&first, &second);
    assert!(led.cards_in.is_empty() && led.cards_out.is_empty());
    assert_eq!(led.commanders, Change::Different);
    second.cards.commanders = names(&["Isamaru"]);

    for (before, after, expected) in [
        (vec![], vec![wipe.clone()], EventChange::Added),
        (vec![wipe.clone()], vec![], EventChange::Removed),
        (
            vec![wipe.clone()],
            vec![later.clone(), wipe.clone()],
            EventChange::Added,
        ),
        (
            vec![wipe.clone(), later.clone()],
            vec![later.clone(), wipe.clone()],
            EventChange::Same,
        ),
        (vec![wipe.clone()], vec![later.clone()], EventChange::Other),
        (
            vec![wipe.clone()],
            vec![wipe.clone(), wipe.clone()],
            EventChange::Added,
        ),
    ] {
        first.settings.deck_list.scheduled_events = before;
        second.settings.deck_list.scheduled_events = after;
        assert_eq!(change(&first, &second).events, expected);
    }

    second
        .settings
        .deck_list
        .ai_decks
        .push(PlayerDeckList::default());
    assert_eq!(change(&first, &second).opponents, Change::Different);

    assert_eq!(change(&first, &second).plan, Change::Same);
    second.settings.plan.rules.push(PlanRule::PlayEarly {
        card: "Serra Angel".to_string(),
    });
    assert_eq!(change(&first, &second).plan, Change::Different);
}
