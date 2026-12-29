//! What someone does who tests a deck and wants to win fast.
//!
//! Only for a seat with [`Goal::WinFast`]: the tested deck of a solo run, whose opponents
//! only play lands. Its results say how fast the deck can win, so mana and cards that the
//! bot wastes make them worthless. Everything here reads what a card does, never its name.
//!
//! * **Cards before abilities.** Mana goes into the hand first. Among the spells the ones
//!   that use the turn's mana best come first, and mana makers before the rest while the
//!   game is young. An ability gets what no spell can use
//!   ([`put_in_order`]).
//! * **Nothing is spent on nothing.** An answer waits until an opponent has something to
//!   answer, an X spell until X can be 1, a bonus until an attacker gets it. Mana that a
//!   creature grows with isn't poured into an X, and no creature is sacrificed for mana.
//! * **What costs only the tap is used.** Each turn. An offer that brings something for
//!   nothing is accepted, and a spell is cast for the part of it that does something.
//! * **Abilities go by what they bring.** One that finds nothing isn't used, one that brings
//!   a card comes before the others, and a weapon that adds a point of power for each mana
//!   is picked up before the next spell.
//! * **A choice counts by what it leaves.** A land that is there to use, a card in hand, a
//!   target that isn't left out, a color that the lands don't make yet.
//! * **The deck doesn't kill its own player.** Draws leave a few cards in the library, and
//!   a permanent that takes more life each turn isn't fed when it takes too much.

mod attack;
mod choices;
mod gains;
mod library;
mod life;
mod mana;
mod order;

use engine::game::casting::spell_cost_is_payable_from_pool;
use engine::types::ability::{AbilityCost, ActivationRestriction, CostCategory};
use engine::types::actions::GameAction;
use engine::types::game_state::{GameState, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::player::PlayerId;

use self::attack::{attacks_first, hits_harder, is_a_bonus_for_nobody};
use self::choices::{
    branch_verdict, left_out_verdict, named_choice_verdict, offer_verdict, outcome_verdict,
};
use self::gains::{brings_a_card, brings_something, finds_no_card, returns_only_the_source};
use self::library::{cards_taken, cards_taken_by_spell, empties_the_library};
use self::life::{costs_too_much_life, life_price_of_feeding};
use self::mana::{
    costs_a_permanent, grows_with_the_mana_that_stays, is_paid_by_the_pool,
    waits_for_a_better_moment, would_only_be_evoked, x_would_be_zero,
};
use super::context::PolicyContext;
use super::game_plan::{has_a_life_limit, has_mana_by_the_plan, wins_by_the_plan};
use super::registry::{DecisionKind, PolicyId, PolicyReason, PolicyVerdict, TacticalPolicy};
use super::strategy_helpers::is_own_main_phase;
use super::x_cast_gate::activated_x_manacost;
use crate::ability_chain::collect_chain_effects;
use crate::answers::{answer_targets, answer_targets_of_ability, AnswerTargets};
use crate::cast_facts::{cast_facts_for_object, collect_definitions};
use crate::config::Goal;
use crate::features::DeckFeatures;
use crate::search::ability_interacts_with_stack;

pub(super) use self::gains::has_a_part_worth_casting;
pub(crate) use self::library::is_drawn_empty_by_triggers;
pub(super) use self::library::{added_to_the_count, cards_taken_by, CARDS_TO_KEEP};
pub(super) use self::mana::without_altars;
pub(crate) use self::order::put_in_order;

/// A card, or something like it, that costs nothing, or only the tap.
const FOR_NOTHING: f64 = 1.5;
/// More than what the other policies see in a creature, less than a mana maker in the first
/// turns gets.
const HITS_HARDER: f64 = 3.0;

pub struct WinFastPolicy;

impl TacticalPolicy for WinFastPolicy {
    fn id(&self) -> PolicyId {
        PolicyId::WinFast
    }

    fn decision_kinds(&self) -> &'static [DecisionKind] {
        &[
            DecisionKind::CastSpell,
            DecisionKind::ActivateAbility,
            DecisionKind::SelectTarget,
        ]
    }

    fn activation(
        &self,
        _features: &DeckFeatures,
        _state: &GameState,
        _player: PlayerId,
    ) -> Option<f32> {
        // activation-constant: the seat's goal decides, and only the verdict sees it.
        Some(1.0)
    }

    fn verdict(&self, ctx: &PolicyContext<'_>) -> PolicyVerdict {
        if ctx.config.goal != Goal::WinFast {
            return PolicyVerdict::neutral(PolicyReason::new("win_fast_na"));
        }
        match &ctx.candidate.action {
            GameAction::CastSpell { object_id, .. } => cast_verdict(ctx, *object_id),
            GameAction::ActivateAbility { source_id, .. } => activation_verdict(ctx, *source_id),
            GameAction::DecideOptionalEffect { accept: true } => offer_verdict(ctx),
            GameAction::ChooseBranch { index } => branch_verdict(ctx, *index),
            GameAction::ChooseReplacement { .. } | GameAction::PayUnlessCost { .. } => {
                outcome_verdict(ctx)
            }
            GameAction::SelectCards { .. }
                if matches!(
                    ctx.state.waiting_for,
                    WaitingFor::DrawnThisTurnTopdeckChoice { .. }
                ) =>
            {
                outcome_verdict(ctx)
            }
            GameAction::ChooseOption { choice } => named_choice_verdict(ctx, choice),
            GameAction::ChooseTarget { target: None } => left_out_verdict(),
            GameAction::SelectTargets { targets } if targets.is_empty() => left_out_verdict(),
            _ => PolicyVerdict::neutral(PolicyReason::new("win_fast_na")),
        }
    }
}

/// Whether `policy` only holds something back for what opponents could do, which costs a seat
/// turns that plays to win fast against opponents who do nothing. When they do act, it is
/// `ReactiveSelfProtection` that answers.
pub(super) fn has_no_say(goal: Goal, policy: PolicyId) -> bool {
    goal == Goal::WinFast
        && matches!(
            policy,
            PolicyId::HoldManaUpForInteraction
                | PolicyId::InteractionReservation
                | PolicyId::BoardWipeTelegraph
        )
}

fn cast_verdict(ctx: &PolicyContext<'_>, spell: ObjectId) -> PolicyVerdict {
    let (state, player) = (ctx.state, ctx.ai_player);
    let Some(object) = state.objects.get(&spell) else {
        return PolicyVerdict::neutral(PolicyReason::new("win_fast_na"));
    };
    if wins_by_the_plan(ctx, spell) {
        return PolicyVerdict::neutral(PolicyReason::new("win_fast_the_plan_wins"));
    }
    if answer_targets(state, player, spell) == AnswerTargets::Missing {
        return PolicyVerdict::reject(PolicyReason::new("win_fast_nothing_to_answer"));
    }
    if object.mana_cost.has_x() && x_would_be_zero(state, player, spell) {
        return PolicyVerdict::reject(PolicyReason::new("win_fast_x_would_be_zero"));
    }
    if would_only_be_evoked(ctx, object) {
        return PolicyVerdict::reject(PolicyReason::new("win_fast_only_to_be_sacrificed"));
    }
    if costs_a_permanent(state, player, spell) {
        return PolicyVerdict::reject(PolicyReason::new("win_fast_costs_a_permanent"));
    }
    if object.modal.is_none() {
        let facts = cast_facts_for_object(object);
        let steps: Vec<_> = facts
            .primary_effects
            .iter()
            .copied()
            .flat_map(collect_definitions)
            .collect();
        if is_a_bonus_for_nobody(state, player, object, &steps) {
            return PolicyVerdict::reject(PolicyReason::new("win_fast_bonus_for_nobody"));
        }
    }
    let pool_pays = || spell_cost_is_payable_from_pool(state, player, spell);
    if waits_for_a_better_moment(state, player, pool_pays)
        && !object.abilities.iter().any(ability_interacts_with_stack)
    {
        return PolicyVerdict::reject(PolicyReason::new("win_fast_wait_for_the_main_phase"));
    }
    if let Some(refused) = empties_the_library(ctx, spell, cards_taken_by_spell(ctx, object)) {
        return refused;
    }
    PolicyVerdict::neutral(PolicyReason::new("win_fast_na"))
}

fn activation_verdict(ctx: &PolicyContext<'_>, source: ObjectId) -> PolicyVerdict {
    let (state, player) = (ctx.state, ctx.ai_player);
    let na = || PolicyVerdict::neutral(PolicyReason::new("win_fast_na"));
    let (Some(object), Some(ability)) = (
        state.objects.get(&source),
        ctx.effective_activated_ability(),
    ) else {
        return na();
    };
    let costs = ability.cost_categories();
    if costs.contains(&CostCategory::ManaOnly)
        && waits_for_a_better_moment(state, player, || {
            is_paid_by_the_pool(state, player, &ability)
        })
        && !ability_interacts_with_stack(&ability)
        && !ability
            .activation_restrictions
            .contains(&ActivationRestriction::DuringYourUpkeep)
    {
        return PolicyVerdict::reject(PolicyReason::new("win_fast_wait_for_the_main_phase"));
    }
    let effects = collect_chain_effects(&ability);
    // A planeswalker's loyalty grows, whatever else its ability finds.
    if !costs.contains(&CostCategory::PaysLoyalty) {
        if answer_targets_of_ability(state, player, source, &ability) == AnswerTargets::Missing {
            return PolicyVerdict::reject(PolicyReason::new("win_fast_nothing_to_answer"));
        }
        if finds_no_card(state, player, source, &effects)
            && !effects.iter().any(|effect| brings_something(ctx, effect))
        {
            return PolicyVerdict::reject(PolicyReason::new("win_fast_finds_no_card"));
        }
        if is_a_bonus_for_nobody(state, player, object, &collect_definitions(&ability)) {
            return PolicyVerdict::reject(PolicyReason::new("win_fast_bonus_for_nobody"));
        }
    }
    let costs_x = ability
        .cost
        .as_ref()
        .is_some_and(|cost| activated_x_manacost(cost).is_some());
    if costs_x && grows_with_the_mana_that_stays(state, player) && !has_mana_by_the_plan(ctx) {
        return PolicyVerdict::reject(PolicyReason::new("win_fast_keeps_the_mana"));
    }
    // Where the player has said how far to go, that counts.
    let price = life_price_of_feeding(state, player, object, &ability)
        .filter(|_| !has_a_life_limit(ctx, source));
    if let Some(price) = price {
        let life = state.players[usize::from(player.0)].life;
        if costs_too_much_life(price, life) {
            return PolicyVerdict::reject(
                PolicyReason::new("win_fast_costs_too_much_life")
                    .with_fact("next_two_payments", i64::from(price))
                    .with_fact("life", i64::from(life)),
            );
        }
    }
    let taken = cards_taken(state, player, source, &effects);
    if let Some(refused) = empties_the_library(ctx, source, taken) {
        return refused;
    }
    if costs == [CostCategory::TapsSelf] && is_own_main_phase(ctx) {
        if attacks_first(state, object) {
            return PolicyVerdict::preference(
                -FOR_NOTHING,
                PolicyReason::new("win_fast_attacks_first"),
            );
        }
        if effects.iter().any(|effect| brings_something(ctx, effect)) {
            return PolicyVerdict::preference(
                FOR_NOTHING,
                PolicyReason::new("win_fast_costs_only_the_tap"),
            );
        }
    }
    if hits_harder(state, player, object, &ability) {
        return PolicyVerdict::strong(
            HITS_HARDER,
            PolicyReason::new("win_fast_hits_harder_this_turn"),
        );
    }
    let gives_up_another = costs.iter().any(|cost| match cost {
        CostCategory::SacrificesPermanent => !ability
            .cost
            .as_ref()
            .is_some_and(AbilityCost::sacrifices_only_source),
        CostCategory::ReturnsToHand => !ability.cost.as_ref().is_some_and(returns_only_the_source),
        CostCategory::Discards | CostCategory::ExilesCards => true,
        _ => false,
    });
    if costs.contains(&CostCategory::ManaOnly)
        && !gives_up_another
        && effects.iter().any(|effect| brings_a_card(ctx, effect))
    {
        return PolicyVerdict::preference(FOR_NOTHING, PolicyReason::new("win_fast_a_card"));
    }
    na()
}
