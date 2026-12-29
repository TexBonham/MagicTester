//! Life as a price.

use engine::game::game_object::GameObject;
use engine::game::quantity::resolve_quantity;
use engine::types::ability::{AbilityDefinition, Effect, TargetFilter};
use engine::types::game_state::GameState;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::triggers::TriggerMode;

use super::library::{counters_put_on_itself, counts_own_counters};
use crate::ability_chain::collect_chain_effects;

/// Whether two more such payments would take half of the life that is left.
pub(super) fn costs_too_much_life(next_two_payments: i32, life: i32) -> bool {
    2 * next_two_payments >= life
}

/// What the permanent's next two upkeeps would cost if it gets a counter now and another
/// one in the next turn, for a permanent that takes life for each of them. `None` for
/// anything else.
pub(super) fn life_price_of_feeding(
    state: &GameState,
    player: PlayerId,
    object: &GameObject,
    ability: &AbilityDefinition,
) -> Option<i32> {
    let (counter, added) = collect_chain_effects(ability)
        .into_iter()
        .find_map(|effect| counters_put_on_itself(state, player, object.id, effect))?;
    let paid_now: i32 = object
        .trigger_definitions
        .iter_unchecked()
        .map(|entry| &entry.definition)
        .filter(|trigger| {
            trigger.mode == TriggerMode::Phase && trigger.phase == Some(Phase::Upkeep)
        })
        .filter_map(|trigger| trigger.execute.as_deref())
        .flat_map(collect_chain_effects)
        .filter_map(|effect| match effect {
            Effect::LoseLife { amount, target }
                if target
                    .as_ref()
                    .is_none_or(|who| *who == TargetFilter::Controller) =>
            {
                Some(amount)
            }
            Effect::DealDamage {
                amount,
                target: TargetFilter::Controller,
                ..
            } => Some(amount),
            _ => None,
        })
        .filter(|amount| counts_own_counters(amount, counter))
        .map(|amount| resolve_quantity(state, amount, player, object.id))
        // So that one with no counter yet has a price as well.
        .fold(None, |total: Option<i32>, amount| {
            Some(total.unwrap_or(0) + amount)
        })?;
    Some((paid_now + added) + (paid_now + 2 * added))
}
