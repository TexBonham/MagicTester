//! The results of a run, and what changed from one run to another.
//!
//! The sums are kept in whole numbers until the last step, so the order in which the
//! games were finished changes nothing.

use std::collections::{BTreeMap, BTreeSet};

use engine::types::events::LossReason;
use phase_ai::game_plan::{GamePlan, PlanRule, Until};

use crate::report::{
    CardDamage, CardFate, CardSummary, Change, Clarity, DeckCards, Ending, Estimate, EventChange,
    Fate, GameRecord, LandDrop, RunChange, RunComparison, RunSettings, RunSummary, StuckReason,
    TurnSummary, WayToWin, TURN_LIMIT,
};

/// The results of all games, or of those that are finished. `plan` is what the bot was told.
pub fn summarize(games: &[GameRecord], plan: &GamePlan) -> RunSummary {
    let counted: Vec<&GameRecord> = games.iter().filter(|game| counts(game)).collect();
    let numbers = |of: fn(&Ending) -> bool| {
        let mut numbers: Vec<u32> = games
            .iter()
            .filter(|game| of(&game.ending))
            .map(|game| game.number)
            .collect();
        numbers.sort_unstable();
        numbers
    };
    let mut turns_to_win: Vec<u32> = counted.iter().map(|game| turns_to_win(game)).collect();
    turns_to_win.sort_unstable();
    let won_by = |turn: u32| turns_to_win.partition_point(|&won| won <= turn) as u32;
    let won = won_by(TURN_LIMIT);
    let lost = numbers(|ending| matches!(ending, Ending::LostToOwnCards { .. })).len() as u32;
    // Of an even number of games the earlier one of the two in the middle: by that turn
    // half of the games were won.
    let middle = turns_to_win.get(turns_to_win.len().saturating_sub(1) / 2);
    RunSummary {
        games: games.len() as u32,
        won,
        no_win: counted.len() as u32 - won - lost,
        lost_to_own_cards: lost,
        stalled: numbers(|ending| matches!(ending, Ending::Stalled { .. })),
        crashed: numbers(|ending| matches!(ending, Ending::Crashed { .. })),
        typical_win: middle.copied().filter(|&turn| turn <= TURN_LIMIT),
        earliest_win: turns_to_win
            .first()
            .copied()
            .filter(|&turn| turn <= TURN_LIMIT),
        average_win: (won > 0)
            .then(|| estimate(turns_to_win.iter().map(|&turn| i64::from(turn))))
            .flatten(),
        won_by_turn: (1..=TURN_LIMIT).map(won_by).collect(),
        ways: ways(&counted),
        damage: damage(&counted),
        cards: cards(&counted, plan),
        turns: turns(&counted),
    }
}

/// A run as it was started, with its games.
#[derive(Debug, Clone, Copy)]
pub struct PlayedRun<'a> {
    pub settings: &'a RunSettings,
    /// What `GameTable::deck_cards` said about the settings.
    pub cards: &'a DeckCards,
    pub games: &'a [GameRecord],
}

/// What the second run did otherwise than the first, by the games that both have. `None`
/// if there are none. Crashed and stalled games are left out of both.
pub fn compare(first: PlayedRun<'_>, second: PlayedRun<'_>) -> Option<RunComparison> {
    let first_games: BTreeMap<u32, &GameRecord> = first
        .games
        .iter()
        .filter(|game| counts(game))
        .map(|game| (game.number, game))
        .collect();
    let pairs: Vec<(u32, u32)> = second
        .games
        .iter()
        .filter(|game| counts(game))
        .filter_map(|game| {
            let before = first_games.get(&game.number)?;
            Some((turns_to_win(before), turns_to_win(game)))
        })
        .collect();
    let percent_won = |turn: u32| if turn <= TURN_LIMIT { 100 } else { 0 };
    let turns = estimate(
        pairs
            .iter()
            .map(|&(before, after)| i64::from(after) - i64::from(before)),
    )?;
    let won = estimate(
        pairs
            .iter()
            .map(|&(before, after)| percent_won(after) - percent_won(before)),
    )?;
    Some(RunComparison {
        games: pairs.len() as u32,
        turns,
        turns_difference: clarity(turns),
        won,
        won_difference: clarity(won),
        change: change(first, second),
    })
}

/// Whether the game says something about the deck.
fn counts(game: &GameRecord) -> bool {
    match game.ending {
        Ending::Won { .. } | Ending::LostToOwnCards { .. } | Ending::TurnLimit => true,
        Ending::Stalled { .. } | Ending::Crashed { .. } => false,
    }
}

/// A game without a win counts as won one turn after the limit.
fn turns_to_win(game: &GameRecord) -> u32 {
    match game.ending {
        Ending::Won { turn, .. } => turn,
        Ending::LostToOwnCards { .. }
        | Ending::TurnLimit
        | Ending::Stalled { .. }
        | Ending::Crashed { .. } => TURN_LIMIT + 1,
    }
}

/// The mean with its 95 % margin; `None` without any value.
fn estimate(values: impl Iterator<Item = i64>) -> Option<Estimate> {
    let (mut count, mut sum, mut squares) = (0_i64, 0_i64, 0_i64);
    for value in values {
        count += 1;
        sum += value;
        squares += value * value;
    }
    if count == 0 {
        return None;
    }
    let n = count as f64;
    // The sample's variance is (squares - sum²/n) / (n - 1).
    let margin = (count > 1).then(|| {
        let variance = (count * squares - sum * sum) as f64 / (n * (n - 1.0));
        student_95(count - 1) * (variance / n).sqrt()
    });
    Some(Estimate {
        value: sum as f64 / n,
        margin,
    })
}

/// How many standard errors to each side hold 95 % of a t distribution: more than the
/// usual 1.96 for the few games that a first try has.
fn student_95(degrees_of_freedom: i64) -> f64 {
    const FEW: [f64; 30] = [
        12.706, 4.303, 3.182, 2.776, 2.571, 2.447, 2.365, 2.306, 2.262, 2.228, 2.201, 2.179, 2.160,
        2.145, 2.131, 2.120, 2.110, 2.101, 2.093, 2.086, 2.080, 2.074, 2.069, 2.064, 2.060, 2.056,
        2.052, 2.048, 2.045, 2.042,
    ];
    usize::try_from(degrees_of_freedom - 1)
        .ok()
        .and_then(|index| FEW.get(index).copied())
        // Right to the second decimal from here on.
        .unwrap_or(1.96 + 2.4 / degrees_of_freedom as f64)
}

/// Clear if the margin doesn't reach zero.
fn clarity(difference: Estimate) -> Clarity {
    match difference.margin {
        Some(margin) if difference.value.abs() > margin => Clarity::Clear,
        Some(_) | None => Clarity::NotClear,
    }
}

/// A game counts once: for the reason that names a card if there is one, otherwise for
/// the first in the order of [`LossReason`].
fn ways(games: &[&GameRecord]) -> Vec<WayToWin> {
    let mut ways: BTreeMap<(LossReason, Option<&String>), u32> = BTreeMap::new();
    for game in games {
        if let Ending::Won { reasons, card, .. } = &game.ending {
            if let Some(reason) = main_reason(reasons, card.as_ref()) {
                *ways.entry((reason, card.as_ref())).or_default() += 1;
            }
        }
    }
    let mut ways: Vec<WayToWin> = ways
        .into_iter()
        .map(|((reason, card), games)| WayToWin {
            reason,
            card: card.cloned(),
            games,
        })
        .collect();
    ways.sort_by_key(|way| std::cmp::Reverse(way.games));
    ways
}

fn main_reason(reasons: &BTreeSet<LossReason>, card: Option<&String>) -> Option<LossReason> {
    let by_effect = |reason: &&LossReason| {
        matches!(
            reason,
            LossReason::EffectStatedLoss | LossReason::OpponentWon
        )
    };
    card.and_then(|_| reasons.iter().find(by_effect))
        .or_else(|| reasons.first())
        .copied()
}

fn damage(games: &[&GameRecord]) -> Vec<CardDamage> {
    let mut totals: BTreeMap<&String, u32> = BTreeMap::new();
    for (card, amount) in games.iter().flat_map(|game| &game.damage) {
        let total = totals.entry(card).or_default();
        *total = total.saturating_add(*amount);
    }
    let mut damage: Vec<CardDamage> = totals
        .into_iter()
        .map(|(card, total)| CardDamage {
            card: card.clone(),
            total,
        })
        .collect();
    damage.sort_by_key(|card| std::cmp::Reverse(card.total));
    damage
}

fn cards(games: &[&GameRecord], plan: &GamePlan) -> Vec<CardSummary> {
    // Each copy with the own turns of its game.
    let mut copies: BTreeMap<&String, Vec<(&CardFate, u32)>> = BTreeMap::new();
    for game in games {
        for fate in &game.cards {
            let of_card = copies.entry(&fate.card).or_default();
            of_card.push((fate, game.own_turns));
        }
    }
    copies
        .into_iter()
        .map(|(card, fates)| {
            let mut stuck = BTreeMap::new();
            let (mut played, mut turns) = (0, 0);
            for &(fate, own_turns) in &fates {
                match fate.fate {
                    Fate::Played { turn } => {
                        played += 1;
                        turns += turn;
                    }
                    Fate::Stuck { why, .. } => {
                        let why = if could_be_paid(why) && is_saved(card, plan, own_turns) {
                            StuckReason::SavedByPlan
                        } else {
                            why
                        };
                        *stuck.entry(why).or_default() += 1;
                    }
                    Fate::Other => {}
                }
            }
            CardSummary {
                card: card.clone(),
                kind: fates[0].0.kind,
                seen: fates.len() as u32,
                played,
                stuck,
                average_turn_played: (played > 0).then(|| f64::from(turns) / f64::from(played)),
            }
        })
        .collect()
}

/// Whether the bot had the mana for a card that stayed in hand.
fn could_be_paid(why: StuckReason) -> bool {
    match why {
        StuckReason::HeldByBot | StuckReason::ManaWentElsewhere | StuckReason::SavedByPlan => true,
        StuckReason::TooExpensive | StuckReason::NothingToAnswer | StuckReason::NotPlayable => {
            false
        }
    }
}

/// Whether the plan kept the card in hand to the end of a game of so many own turns. Of
/// several rules about when to play it, the first counts. Only a turn is known to have come:
/// after it, the bot itself kept the card.
fn is_saved(card: &str, plan: &GamePlan, own_turns: u32) -> bool {
    let word = plan.rules.iter().find_map(|rule| match rule {
        PlanRule::PlayEarly { card: named } if named == card => Some(false),
        PlanRule::SaveUntil { card: named, until } if named == card => Some(match until {
            Until::Turn { turn } => own_turns <= *turn,
            Until::ItWins | Until::XIsAtLeast { .. } | Until::Creatures { .. } => true,
        }),
        PlanRule::FindFirst { .. }
        | PlanRule::PlayEarly { .. }
        | PlanRule::SaveUntil { .. }
        | PlanRule::UseEveryTurn { .. }
        | PlanRule::SpareMana { .. }
        | PlanRule::StopAtLife { .. } => None,
    });
    word.unwrap_or(false)
}

fn turns(games: &[&GameRecord]) -> Vec<TurnSummary> {
    let most = games.iter().map(|game| game.turns.len()).max().unwrap_or(0);
    (0..most)
        .map(|turn| {
            let turns: Vec<_> = games
                .iter()
                .filter_map(|game| game.turns.get(turn))
                .collect();
            let without =
                |of: fn(LandDrop) -> bool| turns.iter().filter(|turn| of(turn.land)).count() as u32;
            let unused: u64 = turns.iter().map(|turn| u64::from(turn.mana_unused)).sum();
            TurnSummary {
                games: turns.len() as u32,
                no_land_played: without(|land| land != LandDrop::Played),
                no_land_in_hand: without(|land| land == LandDrop::NoLandInHand),
                mana_unused: unused as f64 / turns.len() as f64,
            }
        })
        .collect()
}

fn change(first: PlayedRun<'_>, second: PlayedRun<'_>) -> RunChange {
    let events_before = &first.settings.deck_list.scheduled_events;
    let events_after = &second.settings.deck_list.scheduled_events;
    let added = !beyond(events_after, events_before).is_empty();
    let removed = !beyond(events_before, events_after).is_empty();
    let opponents = |run: PlayedRun<'_>| -> Vec<Vec<String>> {
        let decks = &run.settings.deck_list;
        let mut opponents: Vec<Vec<String>> = std::iter::once(&decks.opponent)
            .chain(&decks.ai_decks)
            .map(|deck| {
                let mut cards: Vec<String> = deck
                    .commander
                    .iter()
                    .chain(&deck.main_deck)
                    .cloned()
                    .collect();
                cards.sort();
                cards
            })
            .collect();
        opponents.sort();
        opponents
    };
    let changed = |same: bool| {
        if same {
            Change::Same
        } else {
            Change::Different
        }
    };
    RunChange {
        cards_in: beyond(&second.cards.cards, &first.cards.cards),
        cards_out: beyond(&first.cards.cards, &second.cards.cards),
        commanders: changed(first.cards.commanders == second.cards.commanders),
        events: match (added, removed) {
            (false, false) => EventChange::Same,
            (true, false) => EventChange::Added,
            (false, true) => EventChange::Removed,
            (true, true) => EventChange::Other,
        },
        opponents: changed(opponents(first) == opponents(second)),
        plan: changed(first.settings.plan == second.settings.plan),
    }
}

/// What `these` has and `those` doesn't, one entry for each copy.
fn beyond<T: Clone + PartialEq>(these: &[T], those: &[T]) -> Vec<T> {
    let mut unmatched = those.to_vec();
    these
        .iter()
        .filter(
            |item| match unmatched.iter().position(|other| other == *item) {
                Some(at) => {
                    unmatched.swap_remove(at);
                    false
                }
                None => true,
            },
        )
        .cloned()
        .collect()
}
