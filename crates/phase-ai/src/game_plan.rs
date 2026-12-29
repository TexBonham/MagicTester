//! What a player tells the bot about his deck.
//!
//! A plan is data: it is kept with a run's settings on the disk and sent to the
//! page as it is. The rules name cards of the player's own deck. The bot's code
//! names none.

use serde::{Deserialize, Serialize};

pub mod suggest;

/// The rules for one deck. Where two contradict each other, the earlier one wins.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GamePlan {
    pub rules: Vec<PlanRule>,
}

/// One rule. Cards go by the front face's name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum PlanRule {
    /// In every search or choice of cards, and for the land of the turn: the first
    /// of these that the bot doesn't have yet.
    FindFirst { wanted: Vec<Wanted> },
    /// Cast it as soon as it can be paid, before everything but the land.
    PlayEarly { card: String },
    /// It stays in hand until then.
    SaveUntil { card: String, until: Until },
    /// Its ability that costs mana is paid in each own turn, before other spells.
    UseEveryTurn { card: String },
    /// Its ability gets the mana that nothing in hand can use.
    SpareMana { card: String },
    /// Its ability isn't used at this life or less.
    StopAtLife { card: String, life: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Wanted {
    Card {
        name: String,
    },
    /// One more card of this subtype, with a name that isn't there yet.
    NewOfType {
        subtype: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Until {
    /// Casting it now makes an opponent lose this turn.
    ItWins,
    XIsAtLeast {
        x: u32,
    },
    /// The bot controls that many creatures.
    Creatures {
        count: u32,
    },
    /// The bot's own turn of that number has come.
    Turn {
        turn: u32,
    },
}

impl GamePlan {
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// The cards the plan names, each once, in the order of the rules.
    pub fn cards(&self) -> Vec<&str> {
        let mut cards: Vec<&str> = Vec::new();
        for rule in &self.rules {
            let named: Vec<&str> = match rule {
                PlanRule::FindFirst { wanted } => wanted
                    .iter()
                    .filter_map(|wanted| match wanted {
                        Wanted::Card { name } => Some(name.as_str()),
                        Wanted::NewOfType { .. } => None,
                    })
                    .collect(),
                PlanRule::PlayEarly { card }
                | PlanRule::SaveUntil { card, .. }
                | PlanRule::UseEveryTurn { card }
                | PlanRule::SpareMana { card }
                | PlanRule::StopAtLife { card, .. } => vec![card.as_str()],
            };
            for card in named {
                if !cards.contains(&card) {
                    cards.push(card);
                }
            }
        }
        cards
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_is_written_the_way_the_page_reads_it() {
        let plan = GamePlan {
            rules: vec![
                PlanRule::FindFirst {
                    wanted: vec![
                        Wanted::Card {
                            name: "Sanctum of All".into(),
                        },
                        Wanted::NewOfType {
                            subtype: "Shrine".into(),
                        },
                    ],
                },
                PlanRule::SaveUntil {
                    card: "Overwhelming Stampede".into(),
                    until: Until::ItWins,
                },
                PlanRule::StopAtLife {
                    card: "Phyrexian Arena".into(),
                    life: 10,
                },
            ],
        };
        let written = serde_json::json!({"rules": [
            {"type": "FindFirst", "wanted": [
                {"type": "Card", "name": "Sanctum of All"},
                {"type": "NewOfType", "subtype": "Shrine"},
            ]},
            {"type": "SaveUntil", "card": "Overwhelming Stampede", "until": {"type": "ItWins"}},
            {"type": "StopAtLife", "card": "Phyrexian Arena", "life": 10},
        ]});
        assert_eq!(serde_json::to_value(&plan).unwrap(), written);
        assert_eq!(serde_json::from_value::<GamePlan>(written).unwrap(), plan);
        assert_eq!(
            plan.cards(),
            ["Sanctum of All", "Overwhelming Stampede", "Phyrexian Arena"]
        );
    }

    #[test]
    fn a_rule_of_an_unknown_kind_is_refused() {
        let newer = serde_json::json!({"rules": [{"type": "PlayLate", "card": "Forest"}]});
        assert!(serde_json::from_value::<GamePlan>(newer).is_err());
    }
}
