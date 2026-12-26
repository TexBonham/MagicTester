//! What happened in a game, gathered action by action.
//!
//! Of each action only the events and the hand after it are read. What needs the rules
//! of the game (why a card stayed in the hand, what the untapped sources could still
//! have made) is asked once for each own turn, when it is over, about a few moments of it.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use engine::game::casting::can_play_land_now;
use engine::game::game_object::GameObject;
use engine::game::hand_card::{can_cast_from_hand, hand_card_status, HandCardStatus};
use engine::game::mana_sources::unused_mana;
use engine::game::scheduled_events::PLAYER;
use engine::types::ability::{EffectKind, TargetRef};
use engine::types::card_type::CoreType;
use engine::types::events::{GameEvent, LossReason};
use engine::types::game_state::{GameState, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::zones::Zone;
use phase_ai::answers::{answer_targets, AnswerTargets};
use phase_ai::auto_play::AiActionResult;

use crate::report::{
    CardFate, CardKind, Ending, Fate, GameRecord, LandDrop, StuckReason, TurnRecord,
};

/// Watches one game of the tested deck.
pub struct GameObserver {
    /// The cards of the deck. Later they can show their other face.
    deck: HashMap<ObjectId, Card>,
    /// Each copy that came to the hand, in that order.
    seen: Vec<SeenCard>,
    /// The hand, for as long as the tested deck is in the game.
    hand: Vec<ObjectId>,
    /// What went from a hand that was too full, and at the end of which own turn.
    thrown_away: BTreeMap<ObjectId, u32>,
    turns: Vec<TurnRecord>,
    damage: BTreeMap<String, u32>,
    own_loss: Loss,
    /// Of the opponent who went last.
    opponents_loss: Loss,
    turn: OwnTurn,
    /// The state after the last action.
    latest: GameState,
}

#[derive(Clone)]
struct Card {
    name: String,
    kind: CardKind,
}

struct SeenCard {
    id: ObjectId,
    card: Card,
    on: u32,
    played: Option<u32>,
    /// Why it stayed in the hand, for each own turn that ended with it there.
    kept: Vec<StuckReason>,
}

#[derive(Default)]
struct Loss {
    reasons: BTreeSet<LossReason>,
    card: Option<String>,
}

/// The own turn that is going on: its land, and moments when any card could be played.
#[derive(Default)]
struct OwnTurn {
    land: Option<ObjectId>,
    first: Option<GameState>,
    /// The first with the turn's land. Often it is played late, when mana is already spent.
    with_land: Option<GameState>,
    last: Option<GameState>,
}

impl GameObserver {
    /// `state` is the start of the game, or any later moment, whose hand then counts as
    /// the opening hand.
    pub fn new(state: &GameState) -> Self {
        let mut observer = Self {
            deck: state
                .objects
                .iter()
                .filter(|(_, object)| object.owner == PLAYER)
                .map(|(id, object)| (*id, Card::of(object)))
                .collect(),
            seen: Vec::new(),
            hand: Vec::new(),
            thrown_away: BTreeMap::new(),
            turns: Vec::new(),
            damage: BTreeMap::new(),
            own_loss: Loss::default(),
            opponents_loss: Loss::default(),
            turn: OwnTurn::default(),
            latest: state.clone(),
        };
        if has_begun(state) {
            observer.see_hand(state, |_| 0);
            observer.watch_main_phase(state);
        }
        observer
    }

    /// Looks at an action and at the state it led to.
    pub fn note(&mut self, done: AiActionResult) {
        let AiActionResult { state, events, .. } = done;
        self.note_thrown_away(&events);
        if state.turn_number != self.latest.turn_number {
            self.end_turn();
        }
        let turn = own_turns(&state);
        self.note_plays(&events, turn);
        self.note_damage(&events, &state);
        self.note_losses(&events, &state);
        if has_begun(&state) && !state.players[usize::from(PLAYER.0)].is_eliminated {
            if has_begun(&self.latest) {
                self.see_hand(&state, |_| turn);
            } else {
                // The same action can end the mulligans and draw for the first turn.
                let drawn = first_turn_draws(&events);
                self.see_hand(&state, |id| if drawn.contains(&id) { turn } else { 0 });
            }
            self.watch_main_phase(&state);
        }
        self.latest = state;
    }

    /// How the game ended for the tested deck, if it is over for it. Three opponents
    /// would play on without it, so its own loss is the end.
    pub fn ending(&self) -> Option<Ending> {
        let turn = own_turns(&self.latest);
        let winner = match &self.latest.waiting_for {
            WaitingFor::GameOver { winner } => Some(*winner),
            _ => None,
        };
        if self.latest.players[usize::from(PLAYER.0)].is_eliminated {
            Some(Ending::LostToOwnCards {
                turn,
                reasons: self.own_loss.reasons.clone(),
                card: self.own_loss.card.clone(),
            })
        } else if winner == Some(Some(PLAYER)) {
            Some(Ending::Won {
                turn,
                reasons: self.opponents_loss.reasons.clone(),
                card: self.opponents_loss.card.clone(),
            })
        } else {
            winner.map(|_| Ending::Stalled {
                reason: format!("a draw on turn {turn}"),
            })
        }
    }

    /// The record of the game that ended with `ending`.
    pub fn finish(mut self, number: u32, ending: Ending) -> GameRecord {
        if ending == Ending::TurnLimit {
            // The action that ended the last turn was no longer looked at.
            self.end_turn();
        }
        let own_turns = own_turns(&self.latest);
        let (hand, thrown_away, objects) = (&self.hand, &self.thrown_away, &self.latest.objects);
        // Until when a copy stayed in the hand and was of no use at all. From the
        // graveyard an effect can still have brought it into the game.
        let useless_until = |id: ObjectId| {
            let in_graveyard = || {
                objects
                    .get(&id)
                    .is_some_and(|object| object.zone == Zone::Graveyard)
            };
            match thrown_away.get(&id) {
                _ if hand.contains(&id) => Some(own_turns),
                Some(&turn) if in_graveyard() => Some(turn),
                Some(_) | None => None,
            }
        };
        let cards = self
            .seen
            .into_iter()
            .map(|seen| CardFate {
                fate: seen.fate(useless_until(seen.id)),
                card: seen.card.name,
                kind: seen.card.kind,
                seen_on: seen.on,
            })
            .collect();
        GameRecord {
            number,
            ending,
            own_turns,
            turns: self.turns,
            damage: self.damage,
            cards,
        }
    }

    fn see_hand(&mut self, state: &GameState, came_on: impl Fn(ObjectId) -> u32) {
        self.hand = state.players[usize::from(PLAYER.0)]
            .hand
            .iter()
            .copied()
            .collect();
        for &id in &self.hand {
            if self.seen.iter().any(|seen| seen.id == id) {
                continue;
            }
            let card = self.deck.get(&id).cloned();
            if let Some(card) = card.or_else(|| state.objects.get(&id).map(Card::of)) {
                self.seen.push(SeenCard {
                    id,
                    card,
                    on: came_on(id),
                    played: None,
                    kept: Vec::new(),
                });
            }
        }
    }

    /// Cards that the player had to discard because the hand was too full.
    fn note_thrown_away(&mut self, events: &[GameEvent]) {
        let too_full = matches!(
            self.latest.waiting_for,
            WaitingFor::DiscardToHandSize { player, .. } if player == PLAYER
        );
        if !too_full {
            return;
        }
        let turn = own_turns(&self.latest);
        for event in events {
            if let GameEvent::Discarded {
                player_id: PLAYER,
                object_id,
                source_id: None,
            } = event
            {
                self.thrown_away.insert(*object_id, turn);
            }
        }
    }

    fn note_plays(&mut self, events: &[GameEvent], turn: u32) {
        for event in events {
            let played = match event {
                GameEvent::SpellCast {
                    controller,
                    object_id,
                    ..
                } if *controller == PLAYER => *object_id,
                GameEvent::LandPlayed {
                    player_id,
                    object_id,
                    ..
                } if *player_id == PLAYER => {
                    self.turn.land.get_or_insert(*object_id);
                    *object_id
                }
                _ => continue,
            };
            if let Some(seen) = self.seen.iter_mut().find(|seen| seen.id == played) {
                seen.played.get_or_insert(turn);
            }
        }
    }

    fn note_damage(&mut self, events: &[GameEvent], state: &GameState) {
        for event in events {
            let GameEvent::DamageDealt {
                source_id,
                target: TargetRef::Player(player),
                amount,
                ..
            } = event
            else {
                continue;
            };
            // A creature that died of the same combat is no longer there afterwards.
            let source = [&self.latest, state]
                .into_iter()
                .find_map(|state| state.objects.get(source_id));
            let Some(source) = source.filter(|source| source.controller == PLAYER) else {
                continue;
            };
            if *player != PLAYER {
                let total = self
                    .damage
                    .entry(self.name_of(*source_id, source))
                    .or_default();
                *total = total.saturating_add(*amount);
            }
        }
    }

    fn note_losses(&mut self, events: &[GameEvent], state: &GameState) {
        for event in events {
            let GameEvent::PlayerLost { player_id, reasons } = event else {
                continue;
            };
            let by_effect = reasons.iter().any(|reason| {
                matches!(
                    reason,
                    LossReason::EffectStatedLoss | LossReason::OpponentWon
                )
            });
            let loss = Loss {
                reasons: reasons.clone(),
                card: by_effect
                    .then(|| self.deciding_card(events, state))
                    .flatten(),
            };
            if *player_id == PLAYER {
                self.own_loss = loss;
            } else {
                self.opponents_loss = loss;
            }
        }
    }

    /// The card whose effect said that someone wins or loses the game.
    fn deciding_card(&self, events: &[GameEvent], state: &GameState) -> Option<String> {
        let source = events.iter().rev().find_map(|event| match event {
            GameEvent::EffectResolved {
                kind: EffectKind::WinTheGame | EffectKind::LoseTheGame,
                source_id,
                ..
            } => Some(*source_id),
            _ => None,
        })?;
        [&self.latest, state]
            .into_iter()
            .find_map(|state| state.objects.get(&source))
            .map(|object| self.name_of(source, object))
    }

    /// By the front face, whichever is up. Tokens go by their own name.
    fn name_of(&self, id: ObjectId, object: &GameObject) -> String {
        self.deck
            .get(&id)
            .map_or_else(|| object.name.clone(), |card| card.name.clone())
    }

    /// Keeps the moments of an own turn at which every card in hand could be played.
    fn watch_main_phase(&mut self, state: &GameState) {
        let main_phase = matches!(state.phase, Phase::PreCombatMain | Phase::PostCombatMain);
        let has_priority =
            matches!(state.waiting_for, WaitingFor::Priority { player } if player == PLAYER);
        if state.active_player == PLAYER && main_phase && has_priority && state.stack.is_empty() {
            self.turn.first.get_or_insert_with(|| state.clone());
            if self.turn.land.is_some() {
                self.turn.with_land.get_or_insert_with(|| state.clone());
            }
            self.turn.last = Some(state.clone());
        }
    }

    /// The turn is over with the state after the last action.
    fn end_turn(&mut self) {
        let turn = std::mem::take(&mut self.turn);
        let state = &self.latest;
        if state.active_player != PLAYER || !has_begun(state) {
            return;
        }
        let kept: Vec<&mut SeenCard> = self
            .seen
            .iter_mut()
            .filter(|seen| {
                self.hand.contains(&seen.id)
                    || self.thrown_away.get(&seen.id) == Some(&own_turns(state))
            })
            .collect();
        let has_land = kept.iter().any(|seen| seen.card.kind == CardKind::Land);
        self.turns.push(TurnRecord {
            land: match (turn.land, has_land) {
                (Some(_), _) => LandDrop::Played,
                (None, true) => LandDrop::LandKept,
                (None, false) => LandDrop::NoLandInHand,
            },
            mana_unused: unused_mana(state, PLAYER),
        });
        for seen in kept {
            let moments: Vec<&GameState> = [&turn.first, &turn.with_land, &turn.last]
                .into_iter()
                .flatten()
                .filter(|state| state.players[usize::from(PLAYER.0)].hand.contains(&seen.id))
                .collect();
            if let (Some((last, earlier)), None) = (moments.split_last(), seen.played) {
                seen.kept.push(why_kept(earlier, last, seen.id));
            }
        }
    }
}

impl Card {
    fn of(object: &GameObject) -> Self {
        Self {
            name: object.name.clone(),
            kind: if object.card_types.core_types.contains(&CoreType::Land) {
                CardKind::Land
            } else {
                CardKind::Spell
            },
        }
    }
}

impl SeenCard {
    /// `useless_until`: the own turn until which it stayed in the hand for nothing.
    fn fate(&self, useless_until: Option<u32>) -> Fate {
        match (self.played, most_frequent(&self.kept)) {
            (Some(turn), _) => Fate::Played { turn },
            (None, Some(why)) if useless_until.is_some_and(|turn| self.on < turn) => Fate::Stuck {
                why,
                turns: self.kept.len() as u32,
            },
            (None, _) => Fate::Other,
        }
    }
}

/// The later one of two that are as frequent.
fn most_frequent(reasons: &[StuckReason]) -> Option<StuckReason> {
    reasons
        .iter()
        .enumerate()
        .max_by_key(|(at, reason)| (reasons.iter().filter(|other| other == reason).count(), *at))
        .map(|(_, reason)| *reason)
}

/// `last` and `earlier` are moments of one turn, with the card in hand at each.
fn why_kept(earlier: &[&GameState], last: &GameState, card: ObjectId) -> StuckReason {
    if can_play_land_now(last, PLAYER, card) {
        return StuckReason::HeldByBot;
    }
    let found_nothing =
        |moment: &GameState| answer_targets(moment, PLAYER, card) == AnswerTargets::Missing;
    if found_nothing(last) && earlier.iter().all(|moment| found_nothing(moment)) {
        return StuckReason::NothingToAnswer;
    }
    let payable = |moment: &&GameState| can_cast_from_hand(moment, PLAYER, card);
    match hand_card_status(last, PLAYER, card) {
        HandCardStatus::Playable => StuckReason::HeldByBot,
        HandCardStatus::CannotPay if earlier.iter().any(payable) => StuckReason::ManaWentElsewhere,
        HandCardStatus::CannotPay => StuckReason::TooExpensive,
        HandCardStatus::NoLegalUse => StuckReason::NotPlayable,
    }
}

/// The tested deck's turns so far.
pub(crate) fn own_turns(state: &GameState) -> u32 {
    state.players[usize::from(PLAYER.0)].turns_taken
}

/// Whether the mulligans are over: until then the first turn waits in its untap step,
/// in which nobody ever has priority.
pub(crate) fn has_begun(state: &GameState) -> bool {
    state.turn_number > 1 || (state.turn_number == 1 && state.phase != Phase::Untap)
}

/// What the tested deck drew after the first turn moved on from its untap step.
fn first_turn_draws(events: &[GameEvent]) -> Vec<ObjectId> {
    events
        .iter()
        .skip_while(|event| !matches!(event, GameEvent::PhaseChanged { .. }))
        .filter_map(|event| match event {
            GameEvent::CardDrawn {
                player_id,
                object_id,
                ..
            } if *player_id == PLAYER => Some(*object_id),
            _ => None,
        })
        .collect()
}
