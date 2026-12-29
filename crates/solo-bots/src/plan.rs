//! What a game plan can be made of: the cards of the deck that it is for. And what it
//! names in vain, because the deck was changed.

use std::collections::BTreeSet;

use engine::game::deck_loading::{DeckEntry, PlayerDeckList};
use phase_ai::game_plan::{GamePlan, PlanRule, Wanted};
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
    /// For each rule of the plan, in their order, the cards and subtypes that it names
    /// and the deck doesn't have. The bot skips these.
    pub missing: Vec<Vec<String>>,
}

impl GameTable {
    /// Of the tested deck. A name that no card has is a choice too: whether a run can
    /// start with it is up to [`Self::check`].
    pub fn plan_choices(&self, deck: &PlayerDeckList, plan: &GamePlan) -> PlanChoices {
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
        let missing = plan
            .rules
            .iter()
            .map(|rule| missing(rule, &cards, &subtypes))
            .collect();
        PlanChoices {
            missing,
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

/// What the rule names and isn't among these: its cards, then its subtypes.
fn missing(rule: &PlanRule, cards: &BTreeSet<String>, subtypes: &BTreeSet<String>) -> Vec<String> {
    let alone = GamePlan {
        rules: vec![rule.clone()],
    };
    let named_types: Vec<&String> = match rule {
        PlanRule::FindFirst { wanted } => wanted
            .iter()
            .filter_map(|wanted| match wanted {
                Wanted::NewOfType { subtype } => Some(subtype),
                Wanted::Card { .. } => None,
            })
            .collect(),
        PlanRule::PlayEarly { .. }
        | PlanRule::SaveUntil { .. }
        | PlanRule::UseEveryTurn { .. }
        | PlanRule::SpareMana { .. }
        | PlanRule::StopAtLife { .. } => Vec::new(),
    };
    let missing_cards = alone
        .cards()
        .into_iter()
        .filter(|card| !cards.contains(*card));
    let missing_types = named_types
        .into_iter()
        .filter(|subtype| !subtypes.contains(*subtype));
    missing_cards
        .map(str::to_owned)
        .chain(missing_types.cloned())
        .collect()
}
