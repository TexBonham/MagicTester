//! What the bot remembers from one decision to the next.

use std::collections::HashMap;

use engine::types::identifiers::ObjectId;
use engine::types::player::PlayerId;

use crate::session::{AiSession, PolicyState};

use super::super::registry::PolicyId;
use super::agenda::Move;

/// What the bot remembers from one decision to the next while it follows a plan.
#[derive(Debug, Clone, Default)]
pub struct PlanNotes {
    /// The own turns in which a saved card could be paid and nothing else was worth casting.
    waiting: HashMap<(PlayerId, ObjectId), Vec<u32>>,
    /// The position in which it was last asked what wins, and the answers there.
    asked_at: Option<u64>,
    answers: HashMap<Move, bool>,
    /// The card that was last found to win, and the turn in which it was.
    pub(super) winner: Option<(u32, ObjectId)>,
}

impl PlanNotes {
    pub(super) fn answer(&self, position: u64, mv: Move) -> Option<bool> {
        (self.asked_at == Some(position))
            .then(|| self.answers.get(&mv).copied())
            .flatten()
    }

    pub(super) fn keep(&mut self, position: u64, mv: Move, answer: bool) {
        if self.asked_at != Some(position) {
            self.asked_at = Some(position);
            self.answers.clear();
        }
        self.answers.insert(mv, answer);
    }

    /// The player had something else to cast in this turn.
    pub(super) fn did_not_wait(&mut self, player: PlayerId, turn: u32) {
        for ((waiting, _), turns) in &mut self.waiting {
            if *waiting == player {
                turns.retain(|waited| *waited != turn);
            }
        }
    }

    /// In how many own turns the card has waited, this one included.
    pub(super) fn waited(&mut self, player: PlayerId, card: ObjectId, turn: u32) -> usize {
        let turns = self.waiting.entry((player, card)).or_default();
        if turns.last() != Some(&turn) {
            turns.push(turn);
        }
        turns.len()
    }
}

pub(super) fn with_notes<T>(
    session: &AiSession,
    note: impl FnOnce(&mut PlanNotes) -> T,
) -> Option<T> {
    let mut memory = session.memory.write().ok()?;
    let kept = memory
        .by_policy
        .entry(PolicyId::GamePlan)
        .or_insert_with(|| PolicyState::GamePlan(PlanNotes::default()));
    match kept {
        PolicyState::GamePlan(notes) => Some(note(notes)),
        PolicyState::None | PolicyState::LandfallTiming { .. } => None,
    }
}
