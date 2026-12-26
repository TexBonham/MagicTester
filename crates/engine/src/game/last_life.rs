//! CR 704.5a: the answers that a player would pay for with the last life.
//!
//! A payment without a payment window is made automatically: one inside a resolving effect
//! ("you may pay {5}{R}{R}", "unless you pay {2}"), a tax on attacking, a special action
//! (foretelling). It takes the last life if nothing else pays. So the player is told before
//! the answer, and a bot doesn't give it.
//!
//! The payment itself is asked twice, as it is and with the last life held back
//! ([`only_with_the_last_life`]). No cost is read a second time here.

use std::borrow::Cow;

use crate::types::ability::{AbilityCost, ReplacementMode};
use crate::types::actions::{GameAction, UnlessCostBranch};
use crate::types::game_state::{
    AutoMayChoice, GameState, PayableResource, ResolutionPaymentOrigin, WaitingFor,
};
use crate::types::identifiers::ObjectId;
use crate::types::mana::SpecialAction;
use crate::types::player::PlayerId;
use crate::types::resolution::{OptionalEffectFrame, OptionalEffectPromptOwner};
use crate::types::ResolutionOptionalPaymentChoice;

use super::casting_costs::only_with_the_last_life;
use super::engine_payment_choices::{optional_prompt_owner, OptionalPromptOwner};
use super::{casting, combat, companion, costs, effects, end_continuous_effect, morph};
use super::{life_costs, mana_sources, planechase, replacement, room};

/// The answers to the standing question that are paid for with the last life of the player
/// who gives them.
pub fn answers_for_the_last_life(state: &GameState) -> Vec<GameAction> {
    let Some(player) = state.waiting_for.acting_player() else {
        return Vec::new();
    };
    paid_answers(state, player)
        .into_iter()
        .filter(|answer| takes_the_last_life(state, answer))
        .collect()
}

/// Whether `answer` to the standing question is paid for with the last life. An answer that
/// can't be paid for at all isn't, and neither is a spell or an ability: the player pays for
/// those by hand ([`casting::cast_takes_the_last_life`]).
pub fn takes_the_last_life(state: &GameState, answer: &GameAction) -> bool {
    state
        .waiting_for
        .acting_player()
        .is_some_and(|player| only_with_the_last_life(|| can_be_paid(state, player, answer)))
}

/// The answers to the standing question that may cost something, payable or not.
fn paid_answers(state: &GameState, player: PlayerId) -> Vec<GameAction> {
    match &state.waiting_for {
        // Asked at every step of the game, and only lands and the like cost life here.
        WaitingFor::Priority { .. } => {
            if mana_sources::life_is_short_for_mana(state, player) {
                special_actions(state, player)
            } else {
                Vec::new()
            }
        }
        WaitingFor::ResolutionOptionalPaymentChoice { costs, .. } => costs
            .iter()
            .map(|option| GameAction::ChooseResolutionOptionalPaymentBranch {
                choice: ResolutionOptionalPaymentChoice::Pay {
                    index: option.index,
                },
            })
            .collect(),
        WaitingFor::UnlessPayment { .. } => vec![GameAction::PayUnlessCost { pay: true }],
        WaitingFor::UnlessPaymentChooseCost { costs, .. } => (0..costs.len())
            .map(|index| GameAction::ChooseUnlessCostBranch {
                choice: UnlessCostBranch::Pay { index },
            })
            .collect(),
        WaitingFor::CombatTaxPayment { .. } => vec![GameAction::PayCombatTax { accept: true }],
        WaitingFor::ReplacementChoice { .. } => vec![GameAction::ChooseReplacement { index: 0 }],
        WaitingFor::PayAmountChoice {
            min,
            max,
            resource: PayableResource::Mana { .. } | PayableResource::Life,
            pending_mana_ability: None,
            ..
        } => {
            // A larger amount never costs less.
            let mut amounts: Vec<GameAction> = (*min..=*max)
                .rev()
                .map(|amount| GameAction::SubmitPayAmount { amount })
                .take_while(|answer| takes_the_last_life(state, answer))
                .collect();
            amounts.reverse();
            amounts
        }
        // "You may": the offer that is asked, if one is.
        _ => vec![GameAction::DecideOptionalEffect { accept: true }],
    }
}

/// The special actions that `player` can pay mana for (CR 116.2).
fn special_actions(state: &GameState, player: PlayerId) -> Vec<GameAction> {
    let hand = || {
        state
            .players
            .iter()
            .filter(move |candidate| candidate.id == player)
            .flat_map(|candidate| candidate.hand.iter().copied())
    };
    let foretold = hand().filter_map(|object_id| {
        let card_id = state.objects.get(&object_id)?.card_id;
        Some(GameAction::Foretell { object_id, card_id })
    });
    let suspended = hand().flat_map(|source_id| {
        casting::suspend_ability_indices(state, source_id)
            .into_iter()
            .map(move |ability_index| GameAction::ActivateAbility {
                source_id,
                ability_index,
                payment_mode: Default::default(),
            })
    });
    let permanents = || state.battlefield.iter().copied();
    let turned_up = permanents().filter_map(|object_id| {
        let x = match morph::turn_face_up_offer(state, player, object_id)? {
            morph::TurnFaceUpOffer::Ready => Some(0),
            morph::TurnFaceUpOffer::RequiresChosenX(_) => None,
        };
        Some(GameAction::TurnFaceUp { object_id, x })
    });
    let unlocked = permanents().flat_map(|object_id| {
        room::eligible_doors(state, object_id, crate::types::ability::DoorLockOp::Unlock)
            .into_iter()
            .map(move |(_, door)| GameAction::UnlockRoomDoor { object_id, door })
    });
    let ended = end_continuous_effect::end_continuous_effect_candidates(state, player)
        .into_iter()
        .map(|offer| GameAction::EndContinuousEffect {
            group: offer.group,
            source_name: offer.source_name,
            cost: offer.cost,
        });
    foretold
        .chain(suspended)
        .chain(turned_up)
        .chain(unlocked)
        .chain(ended)
        .chain([GameAction::CompanionToHand, GameAction::RollPlanarDie])
        .collect()
}

/// Whether `player` can pay for `answer` now, asked of the payment that would be made. False
/// for an answer that isn't paid for without a payment window.
fn can_be_paid(state: &GameState, player: PlayerId, answer: &GameAction) -> bool {
    match (&state.waiting_for, answer) {
        (
            WaitingFor::Priority { .. },
            GameAction::Foretell { .. }
            | GameAction::TurnFaceUp { .. }
            | GameAction::UnlockRoomDoor { .. }
            | GameAction::EndContinuousEffect { .. }
            | GameAction::CompanionToHand
            | GameAction::RollPlanarDie
            | GameAction::ActivateAbility { .. },
        ) => {
            mana_sources::life_is_short_for_mana(state, player)
                && special_action_can_be_paid(state, player, answer)
        }
        (
            WaitingFor::ResolutionOptionalPaymentChoice { .. },
            GameAction::ChooseResolutionOptionalPaymentBranch {
                choice: ResolutionOptionalPaymentChoice::Pay { index },
            },
        ) => asked_offer(state).is_some_and(|frame| {
            effects::resolution_optional_payment_options(
                &at_the_offer(state, frame),
                &frame.ability,
            )
            .is_some_and(|(_, options)| options.iter().any(|option| option.index == *index))
        }),
        (
            WaitingFor::UnlessPayment {
                cost,
                pending_effect,
                ..
            },
            GameAction::PayUnlessCost { pay: true },
        ) => unless_cost_can_be_paid(state, player, pending_effect, cost),
        (
            WaitingFor::UnlessPaymentChooseCost {
                costs,
                pending_effect,
                ..
            },
            GameAction::ChooseUnlessCostBranch {
                choice: UnlessCostBranch::Pay { index },
            },
        ) => costs
            .get(*index)
            .is_some_and(|cost| unless_cost_can_be_paid(state, player, pending_effect, cost)),
        (
            WaitingFor::CombatTaxPayment { total_cost, .. },
            GameAction::PayCombatTax { accept: true },
        ) => combat::combat_tax_can_be_paid(state, player, total_cost),
        (WaitingFor::ReplacementChoice { .. }, GameAction::ChooseReplacement { index: 0 }) => {
            entry_cost_can_be_paid(state, player)
        }
        (
            WaitingFor::PayAmountChoice {
                resource,
                source_id,
                pending_mana_ability: None,
                ..
            },
            GameAction::SubmitPayAmount { amount },
        ) => amount_can_be_paid(state, player, *source_id, resource, *amount),
        (
            _,
            GameAction::DecideOptionalEffect { accept: true }
            | GameAction::DecideOptionalEffectAndRemember {
                choice: AutoMayChoice::Accept,
                ..
            },
        ) => match optional_prompt_owner(state) {
            Some(OptionalPromptOwner::RepeatedPayment(payment)) => {
                effects::optional_payment_can_be_made(state, payment)
            }
            Some(OptionalPromptOwner::Frame(_)) => asked_offer(state).is_some_and(|frame| {
                let state = at_the_offer(state, frame);
                if frame.ability.optional_for.is_some() {
                    effects::seat_can_pay_offered_cost(&state, &frame.ability, player)
                } else {
                    effects::optional_payment_can_be_made(&state, &frame.ability)
                }
            }),
            Some(OptionalPromptOwner::ScopedSearch(..) | OptionalPromptOwner::ModalTrigger(_))
            | None => false,
        },
        _ => false,
    }
}

/// The offer that owns the standing question.
fn asked_offer(state: &GameState) -> Option<&OptionalEffectFrame> {
    state.active_optional_effect_frame().filter(|frame| {
        frame.parked_poll.is_none() && frame.prompt_owner == OptionalEffectPromptOwner::Frame
    })
}

/// CR 608.2: the board on which `frame`'s answer is carried out, with the event that its
/// trigger reads.
fn at_the_offer<'a>(state: &'a GameState, frame: &OptionalEffectFrame) -> Cow<'a, GameState> {
    if frame.trigger_event.is_none() && frame.trigger_events.is_empty() {
        return Cow::Borrowed(state);
    }
    let mut board = state.clone();
    board.current_trigger_event = frame.trigger_event.clone();
    board.current_trigger_events = frame.trigger_events.clone();
    board.current_trigger_match_count = frame.trigger_match_count;
    board.current_trigger_damage_total = frame.damage_total;
    Cow::Owned(board)
}

/// CR 118.12: whether `player` can pay `cost` of "unless you pay".
fn unless_cost_can_be_paid(
    state: &GameState,
    player: PlayerId,
    effect: &crate::types::ability::ResolvedAbility,
    cost: &AbilityCost,
) -> bool {
    match cost {
        AbilityCost::Composite { .. } => {
            costs::can_pay_unless_composite(state, player, effect, cost)
        }
        AbilityCost::Mana { .. }
        | AbilityCost::ManaDynamic { .. }
        | AbilityCost::PayLife { .. } => costs::can_pay(
            state,
            player,
            effect.source_id,
            cost,
            &costs::PaymentScope::Resolution {
                ability: effect,
                cost_move_root: costs::ResolutionCostMoveRoot::EffectPayCost,
                origin: ResolutionPaymentOrigin::FreshChoice,
            },
        ),
        // No other cost can take life.
        _ => false,
    }
}

/// CR 614.12a: whether `player` can pay the cost of "as this enters, you may pay".
fn entry_cost_can_be_paid(state: &GameState, player: PlayerId) -> bool {
    let Some(pending) = state.pending_replacement.as_ref() else {
        return false;
    };
    let ([id], false, None) = (
        pending.candidates.as_slice(),
        pending.may_cost_paid,
        &pending.may_cost_remaining,
    ) else {
        return false;
    };
    replacement::pending_replacement_cost_payer(state, pending) == Some(player)
        && replacement::replacement_definition_for_id(state, *id).is_some_and(|definition| {
            match &definition.mode {
                ReplacementMode::MayCost { cost, .. } => {
                    use super::cost_payability::AbilityCostPayability;
                    cost.is_payable_for_replacement(state, player, id.source)
                }
                _ => false,
            }
        })
}

/// CR 107.1c + CR 107.3f: whether `player` can pay the chosen `amount`.
fn amount_can_be_paid(
    state: &GameState,
    player: PlayerId,
    source_id: ObjectId,
    resource: &PayableResource,
    amount: u32,
) -> bool {
    match resource {
        PayableResource::Life => life_costs::can_pay_life_cost(state, player, amount),
        PayableResource::Mana {
            base_cost,
            composition,
            turn_face_up,
        } => {
            let cost = composition.cost_of(base_cost, amount);
            match turn_face_up {
                Some(_) => casting::can_pay_special_action_mana_cost_after_auto_tap(
                    state,
                    player,
                    Some(source_id),
                    &cost,
                    SpecialAction::TurnFaceUp,
                    casting::PausedManaPayment::Resumable,
                ),
                None => casting::can_pay_effect_mana_cost_after_auto_tap(
                    state,
                    player,
                    source_id,
                    &cost,
                    casting::PausedManaPayment::Unresumable,
                ),
            }
        }
        PayableResource::Energy
        | PayableResource::Counters
        | PayableResource::TapCountX
        | PayableResource::Speed => false,
    }
}

/// CR 116.2: whether `player` can take the special action `answer`, its mana cost included.
fn special_action_can_be_paid(state: &GameState, player: PlayerId, answer: &GameAction) -> bool {
    match answer {
        GameAction::Foretell { object_id, .. } => {
            casting::can_foretell_card(state, player, *object_id)
        }
        GameAction::TurnFaceUp { object_id, .. } => {
            morph::turn_face_up_offer(state, player, *object_id).is_some()
        }
        GameAction::UnlockRoomDoor { object_id, door } => {
            room::can_unlock_door(state, player, *object_id, *door)
        }
        GameAction::EndContinuousEffect { group, .. } => {
            end_continuous_effect::end_continuous_effect_candidates(state, player)
                .iter()
                .any(|offer| offer.group == *group)
        }
        GameAction::CompanionToHand => companion::can_activate_companion(state, player),
        GameAction::RollPlanarDie => planechase::can_roll_planar_die(state, player),
        GameAction::ActivateAbility {
            source_id,
            ability_index,
            ..
        } => {
            casting::suspend_ability_indices(state, *source_id).contains(ability_index)
                && casting::can_activate_ability_now(state, player, *source_id, *ability_index)
        }
        _ => false,
    }
}
