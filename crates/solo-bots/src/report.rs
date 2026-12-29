//! What a run of bot games is started with and what it reports. These types are
//! kept on disk and sent to the app as they are, so a change here is a change of
//! both formats.

use std::collections::{BTreeMap, BTreeSet};

use engine::game::deck_loading::DeckList;
use engine::types::events::LossReason;
use engine::types::log::GameLogEntry;
use engine::types::replay::ReplayLog;
use phase_ai::game_plan::GamePlan;
use serde::{Deserialize, Serialize};

/// A game that isn't won in this turn of the tested deck's own turns counts as "no win".
/// The turn lasts until the deck's next one begins, so a win in an opponent's turn after
/// it still counts.
pub const TURN_LIMIT: u32 = 20;

/// The most games one run may have.
pub const MAX_GAMES: u32 = 5_000;

/// The most rules a game plan may have: one for each card of a deck. The bot reads all of
/// them at every decision.
pub const MAX_PLAN_RULES: usize = 100;

/// What a run is about.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunSettings {
    pub deck_name: String,
    /// Exactly what the app starts a solo game with: the tested deck as `player`,
    /// the do-nothing seats, and the scheduled events.
    pub deck_list: DeckList,
    pub games: u32,
    /// What the player told the bot about the deck. Runs from before there were plans
    /// have none.
    #[serde(default)]
    pub plan: GamePlan,
}

/// Why a run can't start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum SettingsProblem {
    UnknownCards { cards: Vec<String> },
    UnplayableEvents { cards: Vec<String> },
    NotACommanderDeck { reason: String },
    Games,
    Opponents,
    PlanRules,
}

/// One game, by its number. The number is also the seed, in every run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameRecord {
    pub number: u32,
    pub ending: Ending,
    /// How many turns the tested deck took.
    pub own_turns: u32,
    /// Its own turns that came to their end, in order, at most [`TURN_LIMIT`]. The
    /// turn in which it wins is usually cut short and then isn't among them.
    pub turns: Vec<TurnRecord>,
    /// Damage dealt to opponents, by card.
    pub damage: BTreeMap<String, u32>,
    /// One entry for each copy that was in hand.
    pub cards: Vec<CardFate>,
}

/// A game played again for the replay viewer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameRecording {
    pub replay: ReplayLog,
    /// `log[i]`: what action `i` of the replay wrote to the game's log.
    pub log: Vec<Vec<GameLogEntry>>,
    /// For each turn of the game in order, how many actions were done when it began:
    /// where the viewer finds it.
    pub turn_starts: Vec<u32>,
    /// What the game came to this time, to be compared with the first.
    pub record: GameRecord,
}

/// How a game ended for the tested deck. `turn` counts its own turns, and what happens in
/// an opponent's turn belongs to the own turn before it.
///
/// A draw has no kind of its own: if the tested deck lost together with the others it
/// is `LostToOwnCards`, and if nobody lost, as in a loop that no player can stop, it
/// is `Stalled`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Ending {
    Won {
        turn: u32,
        /// Why the last opponent lost.
        reasons: BTreeSet<LossReason>,
        /// The card whose spell or ability was resolving, when an effect decided it.
        card: Option<String>,
    },
    /// The opponents never attack, so only its own cards or an event can beat it.
    LostToOwnCards {
        turn: u32,
        reasons: BTreeSet<LossReason>,
        card: Option<String>,
    },
    TurnLimit,
    /// The bot found no move, or the game never came to an end.
    Stalled {
        reason: String,
    },
    Crashed {
        message: String,
    },
}

/// One of the tested deck's own turns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnRecord {
    pub land: LandDrop,
    /// What its untapped sources could still have made when the turn ended, doublers included.
    pub mana_unused: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LandDrop {
    Played,
    NoLandInHand,
    LandKept,
}

/// What a card counts as, by its front face: a spell with a land on its back is a spell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CardKind {
    Land,
    Spell,
}

/// What became of one copy of a card after it came to the hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardFate {
    /// The name in the deck list: a card with two faces has one name, whichever was played.
    pub card: String,
    pub kind: CardKind,
    /// The own turn it came to the hand; 0 is the opening hand.
    pub seen_on: u32,
    pub fate: Fate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Fate {
    Played {
        turn: u32,
    },
    /// Thrown away because the hand was too full, or still in hand at the end of the game,
    /// unless it only came in the last turn.
    Stuck {
        /// The reason that held on most of its turns, the later one if two held on as many.
        why: StuckReason,
        /// How many own turns ended with it unplayed.
        turns: u32,
    },
    /// Discarded for an effect or a cost, or put elsewhere, or it came too late to be played.
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum StuckReason {
    /// There was too little mana for it at every moment of the turn.
    TooExpensive,
    /// There was enough mana for it at some moment of the turn. At the end there no longer
    /// was: the bot had spent it on other things.
    ManaWentElsewhere,
    /// It answers what an opponent has or does, and there was nothing of the kind.
    NothingToAnswer,
    /// It lacked something else, such as a creature to go on, or was a second land.
    NotPlayable,
    /// The bot could still have played it when the turn ended, and didn't.
    HeldByBot,
    /// There was enough mana for it, but a rule of the game plan kept it in hand. Only the
    /// summary says so, which knows the plan: the record of a game has one of the others.
    SavedByPlan,
}

/// A mean with its 95 % margin, which a single game doesn't have.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Estimate {
    pub value: f64,
    pub margin: Option<f64>,
}

/// The results of a run, or of the part of it that is finished. Crashed and stalled
/// games count in `games` and nowhere else.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunSummary {
    pub games: u32,
    pub won: u32,
    pub no_win: u32,
    pub lost_to_own_cards: u32,
    /// The numbers of the games that stalled, and of those that crashed.
    pub stalled: Vec<u32>,
    pub crashed: Vec<u32>,
    /// The turn by which half of the games were won; `None` if that never came.
    pub typical_win: Option<u32>,
    pub earliest_win: Option<u32>,
    /// A game without a win counts as won one turn after the limit. `None` if none was won.
    pub average_win: Option<Estimate>,
    /// Games won by the end of each own turn: `[0]` is turn 1.
    pub won_by_turn: Vec<u32>,
    /// Most frequent first.
    pub ways: Vec<WayToWin>,
    /// Most first.
    pub damage: Vec<CardDamage>,
    /// Every card that was seen, by name.
    pub cards: Vec<CardSummary>,
    /// Per own turn: `[0]` is turn 1.
    pub turns: Vec<TurnSummary>,
}

/// Why the last opponent lost. A game counts once, also when several reasons held at the
/// same time: for the one that a card brought about, if there is one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WayToWin {
    pub reason: LossReason,
    pub card: Option<String>,
    pub games: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardDamage {
    pub card: String,
    pub total: u32,
}

/// Counts copies, not games.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CardSummary {
    pub card: String,
    pub kind: CardKind,
    pub seen: u32,
    pub played: u32,
    pub stuck: BTreeMap<StuckReason, u32>,
    pub average_turn_played: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TurnSummary {
    /// Games in which this turn came to its end.
    pub games: u32,
    pub no_land_played: u32,
    /// Of those, the games without a land in hand.
    pub no_land_in_hand: u32,
    pub mana_unused: f64,
}

/// Two runs, by the numbers of the games they share: the second minus the first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunComparison {
    /// The games that both have, without those that stalled or crashed in either.
    pub games: u32,
    /// Own turns until the win; a game without a win counts as won one turn after the limit.
    pub turns: Estimate,
    pub turns_difference: Clarity,
    /// The share of games won within the limit, in percentage points.
    pub won: Estimate,
    pub won_difference: Clarity,
    pub change: RunChange,
}

/// Whether a difference is more than chance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Clarity {
    /// Its margin doesn't reach zero.
    Clear,
    /// It does, or a single game has no margin.
    NotClear,
}

/// The tested deck by the cards' own names, whatever the list calls them, sorted. With it
/// two runs can be compared without the card data.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckCards {
    /// One, or two partners.
    pub commanders: Vec<String>,
    /// The whole deck, one entry for each copy: commanders and companion are among them.
    pub cards: Vec<String>,
}

/// What the second run was started with otherwise than the first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunChange {
    /// Cards that the second deck has and the first doesn't, one entry for each copy, the
    /// commander among them. The order of a list and alternate-art names don't count.
    pub cards_in: Vec<String>,
    /// Those that the first deck has and the second doesn't.
    pub cards_out: Vec<String>,
    /// Another commander can come out of the same cards, so `cards_in` alone doesn't tell.
    pub commanders: Change,
    pub events: EventChange,
    pub opponents: Change,
    #[serde(default)]
    pub plan: Change,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventChange {
    Same,
    /// The second run has all events of the first and more.
    Added,
    /// The first run has all events of the second and more.
    Removed,
    Other,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Change {
    #[default]
    Same,
    Different,
}
