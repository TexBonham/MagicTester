//! What a game plan can be made of: the cards of the deck that it is for.

use std::collections::BTreeSet;

use engine::game::deck_loading::{DeckEntry, PlayerDeckList};
use serde::Serialize;

use crate::play::GameTable;

/// What the rules of a plan can name, for the page on which the player makes one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlanChoices {
    /// Each card of the deck once, by the name of its front face, which is the one
    /// that a rule goes by.
    pub cards: Vec<String>,
    /// Each subtype that one of them has.
    pub subtypes: Vec<String>,
}

impl GameTable {
    /// Of the tested deck. A name that no card has is a choice too: whether a run can
    /// start with it is up to [`Self::check`].
    pub fn plan_choices(&self, deck: &PlayerDeckList) -> PlanChoices {
        let mut cards = BTreeSet::new();
        let mut subtypes = BTreeSet::new();
        let played = [&deck.commander, &deck.main_deck, &deck.companion];
        for name in played.into_iter().flatten() {
            match self.front_face(name) {
                Some(face) => {
                    cards.insert(face.name.clone());
                    subtypes.extend(face.card_type.subtypes.iter().cloned());
                }
                None => {
                    cards.insert(name.clone());
                }
            }
        }
        PlanChoices {
            cards: cards.into_iter().collect(),
            subtypes: subtypes.into_iter().collect(),
        }
    }

    /// The cards that a list calls `names`, each once with the number of its copies and
    /// by its front face, as a plan is suggested from them. A name that no card has is
    /// left out.
    pub fn front_faces<'a>(&self, names: impl IntoIterator<Item = &'a String>) -> Vec<DeckEntry> {
        let mut entries: Vec<DeckEntry> = Vec::new();
        for face in names.into_iter().filter_map(|name| self.front_face(name)) {
            let known = entries
                .iter_mut()
                .find(|entry| entry.card.name == face.name);
            match known {
                Some(entry) => entry.count += 1,
                None => entries.push(DeckEntry::from_resolved_face(&self.cards, face, 1)),
            }
        }
        entries
    }
}
