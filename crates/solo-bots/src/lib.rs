//! Bot games for solo practice: a bot plays the player's deck against opponents
//! who do nothing but the scheduled events, many times over.

// As in phase-ai: the proof that a `GameState` is `Send` exceeds the default of 128.
#![recursion_limit = "512"]

pub mod card_check;
pub mod observe;
pub mod plan;
pub mod play;
pub mod report;
pub mod summary;
