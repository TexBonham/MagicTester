//! What a card or an ability brings the bot.

use engine::game::filter::{matches_target_filter, FilterContext};
use engine::types::ability::{AbilityCost, ControllerRef, Effect, TargetFilter};
use engine::types::game_state::GameState;
use engine::types::identifiers::ObjectId;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

use super::attack::is_harm_that_can_be_left_out;
use super::library::own_cards_moved;
use crate::answers::{answer_targets, AnswerTargets};
use crate::cast_facts::{collect_definition_effects, collect_definitions, is_cast_family_action};
use crate::policies::anti_self_harm::untargeted_effect_confirms_ai_payoff;
use crate::policies::context::PolicyContext;
use crate::policies::effect_classify::{effect_polarity, EffectPolarity};

/// "Return this land to its owner's hand": it isn't lost, and it can be played again.
pub(super) fn returns_only_the_source(cost: &AbilityCost) -> bool {
    match cost {
        AbilityCost::ReturnToHand { filter, .. } => *filter == Some(TargetFilter::SelfRef),
        AbilityCost::Composite { costs } | AbilityCost::OneOf { costs } => {
            costs.iter().all(returns_only_the_source)
        }
        _ => true,
    }
}

/// Whether the effect brings the bot a card, a token, a permanent, a counter or the like.
pub(super) fn brings_something(ctx: &PolicyContext<'_>, effect: &Effect) -> bool {
    untargeted_effect_confirms_ai_payoff(ctx, effect)
        || match effect {
            Effect::Proliferate
            | Effect::Investigate
            | Effect::Scry { .. }
            | Effect::CastFromZone {
                without_paying_mana_cost: true,
                ..
            } => true,
            Effect::PutCounter { .. } | Effect::PutCounterAll { .. } => {
                effect_polarity(effect) == EffectPolarity::Beneficial
            }
            // From the hand, the library or a graveyard, for the bot itself.
            Effect::ChangeZone {
                destination: Zone::Battlefield,
                enters_under,
                ..
            } => {
                let source = ctx.source_object().map_or(ObjectId(0), |object| object.id);
                enters_under
                    .as_ref()
                    .is_none_or(|who| *who == ControllerRef::You)
                    && !moves_no_card(ctx.state, ctx.ai_player, source, effect)
            }
            _ => false,
        }
}

/// Whether one of the effects would move a card from a hand or a graveyard, and there is none
/// that it means. After a draw or a mill there can be one.
pub(super) fn finds_no_card(
    state: &GameState,
    player: PlayerId,
    source: ObjectId,
    effects: &[&Effect],
) -> bool {
    effects
        .iter()
        .take_while(|effect| own_cards_moved(effect).is_none())
        .any(|effect| moves_no_card(state, player, source, effect))
}

fn moves_no_card(state: &GameState, player: PlayerId, source: ObjectId, effect: &Effect) -> bool {
    let Effect::ChangeZone { origin, target, .. } = effect else {
        return false;
    };
    let context = FilterContext::from_source_with_controller(source, player);
    let is_meant = |card: &ObjectId| matches_target_filter(state, *card, target, &context);
    if target.is_context_ref() {
        return false;
    }
    match origin.or_else(|| target.extract_in_zone()) {
        Some(Zone::Hand) => !state.players[usize::from(player.0)]
            .hand
            .iter()
            .any(is_meant),
        Some(Zone::Graveyard) => !state
            .players
            .iter()
            .any(|seat| state.graveyard_of(seat.id).iter().any(is_meant)),
        _ => false,
    }
}

/// Whether the spell has a part that brings the bot something, so that it is worth casting
/// when another part finds nothing: one of the modes to choose from, an instruction of what
/// happens when the permanent enters, or what comes with harm to "up to one target".
pub(in crate::policies) fn has_a_part_worth_casting(ctx: &PolicyContext<'_>) -> bool {
    if !is_cast_family_action(&ctx.candidate.action) {
        return false;
    }
    let Some(facts) = ctx.cast_facts() else {
        return false;
    };
    let can_leave_out_the_harm = facts
        .primary_effects
        .iter()
        .copied()
        .flat_map(collect_definitions)
        .any(is_harm_that_can_be_left_out)
        && answer_targets(ctx.state, ctx.ai_player, facts.object.id) == AnswerTargets::NotAnAnswer;
    if facts.object.modal.is_none() && can_leave_out_the_harm {
        return true;
    }
    let modes = facts
        .object
        .modal
        .is_some()
        .then_some(&facts.primary_effects);
    let on_entry = facts
        .immediate_etb_triggers
        .iter()
        .filter_map(|trigger| trigger.execute.as_deref());
    modes
        .into_iter()
        .flatten()
        .copied()
        .chain(on_entry)
        .flat_map(collect_definition_effects)
        .any(|effect| brings_something(ctx, effect))
}

/// Whether the effect leaves the bot with one more card, in hand or in play. That is worth
/// more mana than a token or a counter.
pub(super) fn brings_a_card(ctx: &PolicyContext<'_>, effect: &Effect) -> bool {
    matches!(effect, Effect::Draw { .. } | Effect::SearchLibrary { .. })
        && untargeted_effect_confirms_ai_payoff(ctx, effect)
}
