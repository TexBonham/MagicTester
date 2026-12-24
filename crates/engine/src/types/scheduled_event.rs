//! Events a player schedules before a solo game: "after my turn 7, board wipe".
//!
//! A practice tool, not a rule of Magic. `game::scheduled_events` holds the
//! behavior; these are the shapes a game starts with, saves and restores.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::actions::AlternativeCastDecision;
use super::game_state::DebugCardEntrySource;
use super::identifiers::ObjectId;
use super::mana::ManaPipId;
use super::player::PlayerId;

/// What an event is meant to hit. Decides whether it can be cast yet and what
/// its spell targets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventAim {
    /// The best thing the player has.
    #[default]
    BestTarget,
    /// The player's commander, and nothing in its place.
    Commander,
}

/// Which face of an event's card the opponent casts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventFace {
    /// The face that is up in the hand.
    Front,
    /// The Adventure of a creature, or the other half or side of a card.
    Other,
}

/// One event as the app and the bot runner send it: names only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledEventRequest {
    /// The event comes once this many of the player's own turns are over.
    pub after_turn: u32,
    pub card: String,
    #[serde(default)]
    pub aim: EventAim,
}

/// One event of a running game.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduledEvent {
    /// The event comes once this many of the player's own turns are over.
    pub after_turn: u32,
    pub aim: EventAim,
    /// The complete card, so a restored game needs no database lookup.
    pub card: Arc<DebugCardEntrySource>,
    pub stage: EventStage,
}

/// How far an event has come.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum EventStage {
    /// Not dealt yet, or taken back uncast.
    Waiting {
        /// The game turn of the last try that came to nothing.
        last_tried_turn: Option<u32>,
    },
    /// The card is in `caster`'s hand, or being cast.
    Dealt {
        caster: PlayerId,
        card: ObjectId,
        /// How to answer a "which face?" prompt; the mana fits this answer.
        face: EventFace,
        /// How to answer an "alternative cost?" prompt; the mana fits this answer.
        cast: AlternativeCastDecision,
        /// The value for any X the card asks for.
        x: u32,
        /// The mana dealt with the card, so that what is left can be taken back.
        mana: Vec<ManaPipId>,
        /// The game turn the card was dealt on.
        last_tried_turn: u32,
    },
    /// The card has left `caster`'s hand. It keeps `face`, `cast` and `x` because
    /// the spell can still ask for choices.
    Played {
        caster: PlayerId,
        card: ObjectId,
        face: EventFace,
        cast: AlternativeCastDecision,
        x: u32,
        /// The player's own turn number at that moment.
        turn: u32,
    },
}
