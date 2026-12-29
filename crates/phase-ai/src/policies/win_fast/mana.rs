//! What mana is not spent on, and when it waits.

use std::sync::Arc;

use engine::game::casting::effective_spell_cost;
use engine::game::game_object::GameObject;
use engine::game::hand_card::can_cast_from_hand;
use engine::game::mana_payment::can_pay;
use engine::game::max_x_value;
use engine::game::turns::unspent_mana_stays;
use engine::types::ability::{
    AbilityCost, AbilityDefinition, ContinuousModification, CostCategory, Effect, FilterProp,
    QuantityRef, TargetFilter, TypedFilter,
};
use engine::types::card_type::CoreType;
use engine::types::game_state::GameState;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::{ManaCost, ManaType, StepEndManaAction};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

use super::gains::brings_something;
use crate::ability_chain::collect_chain_effects;
use crate::cast_facts::cast_facts_for_object;
use crate::policies::context::PolicyContext;

/// Whether the creature could only be cast for its evoke cost, which sacrifices it, and it
/// neither brings the bot anything when it enters nor finds anything of an opponent.
pub(super) fn would_only_be_evoked(ctx: &PolicyContext<'_>, spell: &GameObject) -> bool {
    let is_evoke = |keyword: &Keyword| matches!(keyword, Keyword::Evoke(_));
    if !spell.keywords.iter().any(is_evoke) {
        return false;
    }
    let mut without_evoke = ctx.state.clone();
    if let Some(spell) = without_evoke.objects.get_mut(&spell.id) {
        spell.keywords.retain(|keyword| !is_evoke(keyword));
    }
    let has_a_target = ctx.state.battlefield.iter().any(|id| {
        ctx.state.objects.get(id).is_some_and(|object| {
            object.controller != ctx.ai_player
                && object
                    .card_types
                    .core_types
                    .iter()
                    .any(|kind| *kind != CoreType::Land)
        })
    });
    !can_cast_from_hand(&without_evoke, ctx.ai_player, spell.id)
        && !has_a_target
        && !cast_facts_for_object(spell)
            .immediate_etb_triggers
            .iter()
            .filter_map(|trigger| trigger.execute.as_deref())
            .flat_map(collect_chain_effects)
            .any(|effect| brings_something(ctx, effect))
}

/// A moment of the own turn at which spending mana gains nothing over the main phase with an
/// empty stack: the bot has not seen its card yet, or what it has done has yet to resolve.
/// Floating mana can't wait, if the pool alone pays, and neither can an answer to what an
/// opponent does.
pub(super) fn waits_for_a_better_moment(
    state: &GameState,
    player: PlayerId,
    pool_pays: impl FnOnce() -> bool,
) -> bool {
    let only_the_own_things = state.stack.iter().all(|entry| entry.controller == player);
    let is_too_early = match state.phase {
        Phase::Upkeep | Phase::Draw => true,
        Phase::PreCombatMain | Phase::PostCombatMain => !state.stack.is_empty(),
        _ => false,
    };
    state.active_player == player
        && only_the_own_things
        && is_too_early
        && !(loses_floating_mana(state, player) && pool_pays())
}

/// Whether the mana that is in the pool is enough for the ability.
pub(super) fn is_paid_by_the_pool(
    state: &GameState,
    player: PlayerId,
    ability: &AbilityDefinition,
) -> bool {
    fn mana(cost: &AbilityCost) -> Option<&ManaCost> {
        match cost {
            AbilityCost::Mana { cost } => Some(cost),
            AbilityCost::Composite { costs } => costs.iter().find_map(mana),
            _ => None,
        }
    }
    let pool = &state.players[usize::from(player.0)].mana_pool;
    ability
        .cost
        .as_ref()
        .and_then(mana)
        .is_some_and(|cost| !cost.has_x() && can_pay(pool, cost))
}

/// Whether a creature of the bot grows with mana that stays in the pool as it is. An X takes
/// it all, turn after turn.
pub(super) fn grows_with_the_mana_that_stays(state: &GameState, player: PlayerId) -> bool {
    let stays =
        |mana: ManaType| unspent_mana_stays(state, player, mana) == Some(StepEndManaAction::Retain);
    let counts_it = |quantity: &QuantityRef| match quantity {
        QuantityRef::UnspentMana { color: Some(color) } => stays(ManaType::from(*color)),
        QuantityRef::UnspentMana { color: None } => ManaType::ALL.into_iter().any(stays),
        _ => false,
    };
    state
        .battlefield
        .iter()
        .filter_map(|id| state.objects.get(id))
        .filter(|object| object.controller == player)
        .flat_map(|object| object.static_definitions.as_slice())
        .flat_map(|gives| &gives.modifications)
        .any(|modification| {
            matches!(modification, ContinuousModification::AddDynamicPower { value }
                if value.any_ref(&mut |quantity| counts_it(quantity)))
        })
}

/// With an X of 0 a spell does next to nothing. What the spell costs now counts, with a
/// commander's tax.
pub(super) fn x_would_be_zero(state: &GameState, player: PlayerId, spell: ObjectId) -> bool {
    !can_cast_from_hand(state, player, spell)
        || effective_spell_cost(state, player, spell)
            .is_some_and(|cost| cost.has_x() && max_x_value(state, player, &cost, Some(spell)) == 0)
}

/// Whether the spell can only be paid for by sacrificing another permanent for its mana. A
/// token may go.
pub(super) fn costs_a_permanent(state: &GameState, player: PlayerId, spell: ObjectId) -> bool {
    without_altars(state, player).is_some_and(|state| !can_cast_from_hand(&state, player, spell))
}

/// The game with abilities like "Sacrifice a creature: Add {G}{G}" only taking tokens; `None`
/// if the bot has none.
pub(in crate::policies) fn without_altars(
    state: &GameState,
    player: PlayerId,
) -> Option<GameState> {
    let gives_up_another = |ability: &AbilityDefinition| {
        matches!(*ability.effect, Effect::Mana { .. })
            && ability.cost.as_ref().is_some_and(|cost| {
                cost.categories()
                    .contains(&CostCategory::SacrificesPermanent)
                    && !cost.sacrifices_only_source()
            })
    };
    let altars: Vec<ObjectId> = state
        .battlefield
        .iter()
        .copied()
        .filter(|id| {
            state.objects.get(id).is_some_and(|object| {
                object.controller == player && object.abilities.iter().any(gives_up_another)
            })
        })
        .collect();
    if altars.is_empty() {
        return None;
    }
    let mut without = state.clone();
    for altar in altars {
        if let Some(object) = without.objects.get_mut(&altar) {
            for ability in Arc::make_mut(&mut object.abilities) {
                if gives_up_another(ability) {
                    ability.cost.iter_mut().for_each(asks_for_a_token);
                }
            }
        }
    }
    Some(without)
}

fn asks_for_a_token(cost: &mut AbilityCost) {
    match cost {
        AbilityCost::Sacrifice(sacrifice) if sacrifice.target != TargetFilter::SelfRef => {
            let token = TypedFilter {
                properties: vec![FilterProp::Token],
                ..TypedFilter::default()
            };
            sacrifice.target = TargetFilter::And {
                filters: vec![sacrifice.target.clone(), TargetFilter::Typed(token)],
            };
        }
        AbilityCost::Composite { costs } | AbilityCost::OneOf { costs } => {
            costs.iter_mut().for_each(asks_for_a_token);
        }
        _ => {}
    }
}

/// Whether mana in the pool is lost with this step.
fn loses_floating_mana(state: &GameState, player: PlayerId) -> bool {
    let pool = &state.players[usize::from(player.0)].mana_pool;
    ManaType::ALL
        .into_iter()
        .any(|mana| pool.count_color(mana) > 0 && unspent_mana_stays(state, player, mana).is_none())
}
