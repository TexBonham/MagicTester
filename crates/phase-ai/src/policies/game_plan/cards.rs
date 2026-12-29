//! Which cards the plan wants from a choice of cards.

use std::cmp::Ordering;
use std::collections::HashMap;

use engine::ai_support::AiDecisionContract;
use engine::types::ability::{Effect, TargetFilter, TargetRef};
use engine::types::actions::GameAction;
use engine::types::game_state::{GameState, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

use crate::context::AiContext;
use crate::game_plan::{PlanRule, Wanted};
use crate::session::AiSession;

use super::super::context::{collect_ability_effects, PolicyContext};
use super::super::registry::{PolicyReason, PolicyVerdict};
use super::super::tutor::score_search_choice_selection;
use super::agenda::step_score;
use super::position::{goes_by, Position};

impl Position<'_> {
    /// For each of `cards`, how early the plan wants it; `None` if it doesn't. A card is
    /// wanted while the bot neither controls one of that name nor has one in hand; for a
    /// card that is in the hand itself, only what is in play counts. Of several with one
    /// name the first is wanted.
    pub(super) fn wanted_places(&self, cards: &[ObjectId]) -> Vec<Option<usize>> {
        let wanted: Vec<&Wanted> = self
            .plan
            .rules
            .iter()
            .filter_map(|rule| match rule {
                PlanRule::FindFirst { wanted } => Some(wanted),
                PlanRule::PlayEarly { .. }
                | PlanRule::SaveUntil { .. }
                | PlanRule::UseEveryTurn { .. }
                | PlanRule::SpareMana { .. }
                | PlanRule::StopAtLife { .. } => None,
            })
            .flatten()
            .collect();
        if wanted.is_empty() {
            return vec![None; cards.len()];
        }
        let names_of = |ids: &mut dyn Iterator<Item = &ObjectId>| -> Vec<&str> {
            ids.filter_map(|id| self.state.objects.get(id))
                .filter(|object| object.controller == self.player)
                .map(goes_by)
                .collect()
        };
        let in_play = names_of(&mut self.state.battlefield.iter());
        let in_hand = names_of(
            &mut self.state.players[usize::from(self.player.0)]
                .hand
                .iter()
                .filter(|id| !cards.contains(id)),
        );
        let mut taken: Vec<&str> = Vec::new();
        cards
            .iter()
            .map(|id| {
                let card = self.state.objects.get(id)?;
                let name = goes_by(card);
                let is_there = in_play.contains(&name)
                    || (card.zone != Zone::Hand && in_hand.contains(&name))
                    || taken.contains(&name);
                if is_there {
                    return None;
                }
                let place = wanted.iter().position(|wanted| match wanted {
                    Wanted::Card { name: wanted } => wanted == name,
                    Wanted::NewOfType { subtype } => {
                        card.card_types.subtypes.iter().any(|own| own == subtype)
                    }
                })?;
                taken.push(name);
                Some(place)
            })
            .collect()
    }

    /// The places of the wanted cards among `cards`, best first.
    pub(super) fn worth(&self, cards: &[ObjectId]) -> Vec<usize> {
        let mut places: Vec<usize> = self.wanted_places(cards).into_iter().flatten().collect();
        places.sort_unstable();
        places
    }

    /// Of the cards in the own graveyard that can be returned, the most wanted one.
    pub(super) fn returning(&self, ctx: &PolicyContext<'_>) -> Option<PolicyVerdict> {
        let targets = |action: &GameAction| -> Vec<ObjectId> {
            let targets: &[TargetRef] = match action {
                GameAction::ChooseTarget {
                    target: Some(target),
                } => std::slice::from_ref(target),
                GameAction::SelectTargets { targets } => targets,
                _ => &[],
            };
            targets
                .iter()
                .filter_map(|target| match target {
                    TargetRef::Object(id) => Some(*id),
                    TargetRef::Player(_) => None,
                })
                .filter(|id| {
                    self.state.objects.get(id).is_some_and(|object| {
                        object.zone == Zone::Graveyard && object.owner == self.player
                    })
                })
                .collect()
        };
        let own = targets(&ctx.candidate.action);
        if own.is_empty() || !ctx.effects().into_iter().any(brings_a_card) {
            return None;
        }
        let worth = self.worth(&own);
        if worth.is_empty() {
            return None;
        }
        let better = ctx
            .decision
            .candidates
            .iter()
            .filter(|other| compare_worth(&self.worth(&targets(&other.action)), &worth).is_lt())
            .count();
        Some(PolicyVerdict::critical(
            step_score(better),
            PolicyReason::new("game_plan_wanted_from_graveyard"),
        ))
    }
}

/// The better of two sets of wanted cards is `Less`: the one whose first card the plan
/// wants more, and of two alike the one that goes on.
fn compare_worth(left: &[usize], right: &[usize]) -> Ordering {
    left.iter()
        .zip(right)
        .map(|(left, right)| left.cmp(right))
        .find(|order| order.is_ne())
        .unwrap_or_else(|| right.len().cmp(&left.len()))
}

/// Puts a card where the bot can use it.
fn brings_a_card(effect: &Effect) -> bool {
    matches!(
        effect,
        Effect::ChangeZone {
            destination: Zone::Hand | Zone::Battlefield,
            ..
        }
    )
}

/// The answer to a search or another choice of cards that brings what the plan wants most;
/// `None` where the plan wants nothing of what can be taken. What else comes with it is
/// chosen as always.
pub(crate) fn choose_wanted_cards(
    state: &GameState,
    player: PlayerId,
    contract: &AiDecisionContract,
    session: &AiSession,
) -> Option<GameAction> {
    let plan = session.game_plan(player)?;
    let offered = cards_to_take(state, player)?;
    let position = Position {
        state,
        player,
        plan,
    };
    let mut wanted: Vec<(usize, ObjectId)> = position
        .wanted_places(offered)
        .into_iter()
        .zip(offered)
        .filter_map(|(place, card)| Some((place?, *card)))
        .collect();
    if wanted.is_empty() {
        return None;
    }
    wanted.sort_by_key(|(place, _)| *place);

    let issued: Vec<(&Vec<ObjectId>, Vec<usize>)> = contract
        .candidates
        .iter()
        .filter_map(|candidate| match &candidate.action {
            GameAction::SelectCards { cards } => Some((cards, position.worth(cards))),
            _ => None,
        })
        .collect();
    let best_worth = issued
        .iter()
        .map(|(_, worth)| worth)
        .min_by(|left, right| compare_worth(left, right))?;
    let best = issued
        .iter()
        .filter(|(_, worth)| worth == best_worth)
        .map(|(cards, _)| (*cards, score_search_choice_selection(state, player, cards)))
        .min_by(|(left, left_score), (right, right_score)| {
            right_score
                .total_cmp(left_score)
                .then_with(|| left.cmp(right))
        })
        .map(|(cards, _)| cards)?;

    // Of a search for several cards only a few selections are issued. A better one is
    // built from them.
    let most = issued.iter().map(|(cards, _)| cards.len()).max()?;
    (1..=most.min(wanted.len()))
        .rev()
        .map(|taken| {
            let mut cards: Vec<ObjectId> = wanted[..taken].iter().map(|(_, card)| *card).collect();
            for card in best {
                if cards.len() < most && !cards.contains(card) {
                    cards.push(*card);
                }
            }
            cards
        })
        .filter(|cards| compare_worth(&position.worth(cards), best_worth).is_lt())
        .map(|cards| GameAction::SelectCards { cards })
        .find(|action| contract.contains_action(state, action))
        .or_else(|| {
            (!best_worth.is_empty()).then(|| GameAction::SelectCards {
                cards: best.clone(),
            })
        })
}

/// Whether the cards that are being chosen go where the bot can't use them: to the
/// graveyard, or into exile unless they may be cast from there. `destination` is where the
/// choice itself puts them; without one the next instruction that moves them counts.
fn are_lost(state: &GameState, destination: Option<Zone>) -> bool {
    let next = state.active_ability_continuation();
    let effects = next.map_or_else(Vec::new, |next| collect_ability_effects(&next.chain));
    let destination = destination.or_else(|| {
        effects.iter().find_map(|effect| match effect {
            Effect::ChangeZone { destination, .. } => Some(*destination),
            _ => None,
        })
    });
    match destination {
        Some(Zone::Graveyard) => true,
        Some(Zone::Exile) => !effects.iter().any(|effect| {
            matches!(
                effect,
                Effect::CastFromZone { .. } | Effect::GrantCastingPermission { .. }
            )
        }),
        _ => false,
    }
}

/// The cards on offer, where the prompt is a choice of own cards that can be used after it:
/// a search, a look at the top cards, one of some cards for the hand or the battlefield.
fn cards_to_take(state: &GameState, player: PlayerId) -> Option<&[ObjectId]> {
    let is_own = |chooser: &PlayerId| *chooser == player;
    match &state.waiting_for {
        // The library is opened first; then the choice is among all there is.
        WaitingFor::SearchChoice {
            player: chooser,
            library_owner,
            unopened_library: None,
            split,
            cards,
            ..
        } => {
            let destination = split.as_ref().map(|split| split.primary_destination);
            (is_own(chooser)
                && library_owner.as_ref().is_none_or(is_own)
                && !are_lost(state, destination))
            .then_some(cards)
        }
        WaitingFor::DigChoice {
            player: chooser,
            library_owner,
            kept_destination,
            selectable_cards,
            ..
        } => (is_own(chooser) && is_own(library_owner) && !are_lost(state, *kept_destination))
            .then_some(selectable_cards),
        WaitingFor::EffectZoneChoice {
            player: chooser,
            zone,
            destination: Some(Zone::Hand | Zone::Battlefield),
            cards,
            ..
        } => (is_own(chooser) && *zone != Zone::Battlefield).then_some(cards),
        WaitingFor::ChooseFromZoneChoice {
            player: chooser,
            source_id,
            cards,
            ..
        } => {
            let next = state.active_ability_continuation()?;
            let brings_them = next.chain.source_id == *source_id
                && matches!(
                    next.chain.effect,
                    Effect::ChangeZone {
                        destination: Zone::Hand | Zone::Battlefield,
                        target: TargetFilter::ParentTarget,
                        ..
                    }
                );
            (is_own(chooser) && brings_them).then_some(cards)
        }
        _ => None,
    }
    .map(Vec::as_slice)
}

/// Puts the cards that the plan wants before the others, in its order. For the choices that
/// order cards instead of taking them.
pub(crate) fn put_wanted_first<T>(
    context: Option<&AiContext>,
    state: &GameState,
    player: PlayerId,
    ranked: &mut [T],
    card: impl Fn(&T) -> ObjectId,
) {
    let Some(plan) = context.and_then(|context| context.session.game_plan(player)) else {
        return;
    };
    let position = Position {
        state,
        player,
        plan,
    };
    let ids: Vec<ObjectId> = ranked.iter().map(&card).collect();
    let places: HashMap<ObjectId, usize> = ids
        .iter()
        .copied()
        .zip(position.wanted_places(&ids))
        .filter_map(|(id, place)| Some((id, place?)))
        .collect();
    ranked.sort_by_key(|entry| places.get(&card(entry)).copied().unwrap_or(usize::MAX));
}
