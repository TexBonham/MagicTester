//! Follows the plan that the player gave for the deck ([`GamePlan`]).
//!
//! At priority [`Agenda`] reads the whole plan once for the decision: what comes next and
//! in which order, and what has to wait. [`keep_to_the_plan`] applies it when all moves are
//! scored: the next step of the plan is taken whatever the bot thinks of it, as long as no
//! policy rejects it, so the plan never makes the bot harm itself. Without a step the bot
//! goes its own way with the moves that don't have to wait, and the pass always stays.
//!
//! The prompts that a plan has a word on are answered here too: the X of a card that
//! waits for a number, a card to return from the graveyard, an ability that costs life,
//! a card to discard. Which cards to take from a search or another choice of cards is
//! [`choose_wanted_cards`], asked by the chooser before its own ranking.
//!
//! Cards go by the name of their front face. A seat without a plan pays for one look at
//! an empty map.

mod agenda;
mod cards;
mod notes;
mod position;

use engine::types::actions::GameAction;
use engine::types::game_state::{GameState, PayCostKind, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::player::PlayerId;

use crate::config::Goal;
use crate::context::AiContext;
use crate::features::DeckFeatures;
use crate::game_plan::{GamePlan, PlanRule, Until};

use self::agenda::{step_score, Move, Word};
use self::notes::with_notes;
use self::position::{goes_by, names_the_card, Position};
use super::context::{PolicyContext, PolicySweep};
use super::registry::{
    DecisionKind, PolicyId, PolicyReason, PolicyVerdict, TacticalPolicy, CRITICAL_MAX,
};
use super::x_value::best_x_to_win_fast;

pub(crate) use self::agenda::{keep_to_the_plan, Agenda, PlanSays};
pub(crate) use self::cards::{choose_wanted_cards, put_wanted_first};
pub(crate) use self::notes::PlanNotes;

/// What the plan is against where rejecting it could leave no answer at all.
const ONLY_IF_THERE_IS_NOTHING_ELSE: f64 = -CRITICAL_MAX;

/// Whether the plan has found in this turn that `card` wins the game.
pub(super) fn wins_by_the_plan(ctx: &PolicyContext<'_>, card: ObjectId) -> bool {
    let session = &ctx.context.session;
    session.game_plan(ctx.ai_player).is_some()
        && with_notes(session, |notes| {
            notes.winner == Some((ctx.state.turn_number, card))
        }) == Some(true)
}

/// Whether the plan has the mana for this move of the bot: as a step of its own, or as what is
/// left at the end.
pub(super) fn has_mana_by_the_plan(ctx: &PolicyContext<'_>) -> bool {
    let (Some(plan), Some(mv)) = (
        ctx.context.session.game_plan(ctx.ai_player),
        Move::of(&ctx.candidate.action),
    ) else {
        return false;
    };
    let word = Position::of(ctx, plan).word_on(ctx, mv, ctx.candidate);
    matches!(word, Some(Word::Now(_) | Word::Spare(_)))
}

/// Whether the plan says at what life the bot stops using `card`.
pub(super) fn has_a_life_limit(ctx: &PolicyContext<'_>, card: ObjectId) -> bool {
    let (Some(plan), Some(object)) = (
        ctx.context.session.game_plan(ctx.ai_player),
        ctx.state.objects.get(&card),
    ) else {
        return false;
    };
    plan.rules
        .iter()
        .any(|rule| matches!(rule, PlanRule::StopAtLife { card, .. } if card == goes_by(object)))
}

pub struct GamePlanPolicy;

impl TacticalPolicy for GamePlanPolicy {
    fn id(&self) -> PolicyId {
        PolicyId::GamePlan
    }

    fn decision_kinds(&self) -> &'static [DecisionKind] {
        &[
            DecisionKind::PlayLand,
            DecisionKind::CastSpell,
            DecisionKind::ActivateAbility,
            DecisionKind::SelectTarget,
            DecisionKind::ChooseX,
        ]
    }

    fn activation(
        &self,
        _features: &DeckFeatures,
        _state: &GameState,
        _player: PlayerId,
    ) -> Option<f32> {
        // A plan holds in every phase of the game.
        // activation-constant: the verdict of a seat without a plan is a look at an empty map.
        Some(1.0)
    }

    fn verdict(&self, ctx: &PolicyContext<'_>) -> PolicyVerdict {
        self.verdict_in_sweep(ctx, &mut PolicySweep::new(ctx.state, ctx.decision))
    }

    fn verdict_in_sweep(
        &self,
        ctx: &PolicyContext<'_>,
        sweep: &mut PolicySweep<'_>,
    ) -> PolicyVerdict {
        ctx.context
            .session
            .game_plan(ctx.ai_player)
            .and_then(|plan| verdict_by(plan, ctx, sweep))
            .unwrap_or_else(|| PolicyVerdict::neutral(PolicyReason::new("game_plan_na")))
    }
}

fn verdict_by(
    plan: &GamePlan,
    ctx: &PolicyContext<'_>,
    sweep: &mut PolicySweep<'_>,
) -> Option<PolicyVerdict> {
    let position = Position::of(ctx, plan);
    match &ctx.decision.waiting_for {
        WaitingFor::Priority { player } if *player == ctx.ai_player => sweep
            .agenda
            .get_or_insert_with(|| Agenda::of(ctx, plan))
            .verdict(ctx),
        WaitingFor::ChooseXValue {
            max, pending_cast, ..
        } => {
            let GameAction::ChooseX { value } = &ctx.candidate.action else {
                return None;
            };
            let name = goes_by(ctx.state.objects.get(&pending_cast.object_id)?);
            let is_cast = pending_cast.activation_ability_index.is_none();
            let mut is_spare = false;
            let least = position
                .rules()
                .filter(|(_, rule)| names_the_card(rule, name))
                .find_map(|(_, rule)| match rule {
                    PlanRule::SaveUntil { until, .. } if is_cast => Some(match until {
                        Until::XIsAtLeast { x } => *x,
                        Until::ItWins | Until::Creatures { .. } | Until::Turn { .. } => 0,
                    }),
                    PlanRule::SpareMana { .. } if !is_cast => {
                        is_spare = true;
                        Some(0)
                    }
                    _ => None,
                })?;
            let best = match ctx.config.goal {
                Goal::WinFast if !wins_by_the_plan(ctx, pending_cast.object_id) => {
                    best_x_to_win_fast(ctx, &pending_cast.ability, *max)
                }
                Goal::WinFast | Goal::BeatOpponents => *max,
            };
            let best = if is_spare {
                (1..=best)
                    .rev()
                    .find(|x| position.spares_what_stays(&GameAction::ChooseX { value: *x }))
                    .unwrap_or(best)
            } else {
                best
            };
            if *value == best {
                // The moment was measured with it, and spare mana is all that is left.
                Some(PolicyVerdict::critical(
                    step_score(1),
                    PolicyReason::new("game_plan_greatest_x"),
                ))
            } else {
                (*value < least).then(|| {
                    PolicyVerdict::critical(
                        ONLY_IF_THERE_IS_NOTHING_ELSE,
                        PolicyReason::new("game_plan_x_too_small"),
                    )
                })
            }
        }
        WaitingFor::TargetSelection { .. }
        | WaitingFor::TriggerTargetSelection { .. }
        | WaitingFor::MultiTargetSelection { .. } => position.returning(ctx),
        WaitingFor::OptionalEffectChoice {
            player, source_id, ..
        } if *player == ctx.ai_player => {
            let accepts = matches!(
                ctx.candidate.action,
                GameAction::DecideOptionalEffect { accept: true }
            );
            let name = goes_by(ctx.state.objects.get(source_id)?);
            let stops = position.rules().any(|(_, rule)| {
                matches!(rule, PlanRule::StopAtLife { card, life }
                    if card == name && position.is_at_life(*life))
            });
            (accepts && stops)
                .then(|| PolicyVerdict::reject(PolicyReason::new("game_plan_life_is_low")))
        }
        WaitingFor::DiscardChoice { player, .. }
        | WaitingFor::PayCost {
            player,
            kind: PayCostKind::Discard,
            ..
        } if *player == ctx.ai_player => {
            let GameAction::SelectCards { cards } = &ctx.candidate.action else {
                return None;
            };
            let kept = cards
                .iter()
                .filter(|card| position.stays_in_hand(**card))
                .count();
            (kept > 0).then(|| {
                PolicyVerdict::critical(
                    ONLY_IF_THERE_IS_NOTHING_ELSE,
                    PolicyReason::new("game_plan_keeps_it"),
                )
            })
        }
        _ => None,
    }
}

/// Whether the plan saves this card, so that it is the last to be thrown away.
pub(crate) fn is_saved_by_the_plan(
    context: Option<&AiContext>,
    state: &GameState,
    player: PlayerId,
    card: ObjectId,
) -> bool {
    context
        .and_then(|context| context.session.game_plan(player))
        .is_some_and(|plan| {
            Position {
                state,
                player,
                plan,
            }
            .stays_in_hand(card)
        })
}

/// Whether the plan may have something to do before the land of the turn, or keeps that land
/// or the spell on its front: then the land isn't played without looking at the rest.
pub(crate) fn has_a_word_before_the_land(
    context: Option<&AiContext>,
    state: &GameState,
    player: PlayerId,
    actions: &[GameAction],
) -> bool {
    let Some(plan) = context.and_then(|context| context.session.game_plan(player)) else {
        return false;
    };
    actions.iter().filter_map(Move::of).any(|mv| {
        let Some(name) = state.objects.get(&mv.object()).map(goes_by) else {
            return false;
        };
        plan.rules
            .iter()
            .filter(|rule| names_the_card(rule, name))
            .any(|rule| {
                matches!(
                    (rule, mv),
                    (PlanRule::UseEveryTurn { .. }, Move::Use { .. })
                        | (PlanRule::PlayEarly { .. }, Move::Play(_))
                        | (PlanRule::SaveUntil { .. }, Move::Play(_) | Move::Cast(_))
                )
            })
    })
}
