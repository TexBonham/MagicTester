//! CR 704.5a: the answers that a player would pay for with the last life.
//!
//! A payment without a payment window is made automatically: one inside a resolving effect
//! ("you may pay {5}{R}{R}", "unless you pay {2}"), a tax on attacking, a special action
//! (foretelling, "suspend X"). It takes the last life if nothing else pays. So the player is
//! told before the answer, and a bot doesn't give it.
//!
//! The payment itself is asked, with the last life held back and then as it is
//! ([`only_with_the_last_life`]). Its cost is only read for a first question that tries nothing
//! ([`life_is_short_for`]): with life to spare no answer can take the last of it, and a player's
//! every "you may pay" is asked about here.
//!
//! The life that a spell costs besides its mana is asked for by a question too: a Phyrexian pip,
//! an additional cost, a Defiler. The mana itself, of a spell or an ability, the player pays by
//! hand ([`casting::cast_takes_the_last_life`]).

use std::borrow::Cow;
use std::collections::HashSet;

use crate::types::ability::{AbilityCost, Effect, ReplacementMode, ResolvedAbility};
use crate::types::actions::{GameAction, UnlessCostBranch};
use crate::types::game_state::{
    AutoMayChoice, GameState, PayableResource, PendingCast, PhyrexianShard,
    ResolutionPaymentOrigin, ShardChoice, WaitingFor,
};
use crate::types::identifiers::ObjectId;
use crate::types::mana::{ManaCost, SpecialAction};
use crate::types::player::PlayerId;
use crate::types::resolution::{OptionalEffectFrame, OptionalEffectPromptOwner};
use crate::types::ResolutionOptionalPaymentChoice;

use super::casting_costs::{
    auto_payment_keeps_elected_life, holding_back_the_last_life, last_life_is_held_back,
    life_in_cost, life_in_mana_cost, life_is_short_for, life_to_spare, only_with_the_last_life,
    optional_cost_options, OptionalCostOption,
};
use super::cost_payability::AbilityCostPayability;
use super::engine_payment_choices::{optional_prompt_owner, OptionalPromptOwner};
use super::mana_abilities::is_mana_ability;
use super::morph::{turn_face_up_offer, turn_face_up_prepare, TurnFaceUpCost};
use super::{casting, combat, companion, costs, effects, end_continuous_effect};
use super::{life_costs, mana_sources, planechase, quantity, replacement, room, static_abilities};

/// The answers to the standing question that are paid for with the last life of the player
/// who gives them.
pub fn answers_for_the_last_life(state: &GameState) -> Vec<GameAction> {
    let Some(player) = state.waiting_for.acting_player() else {
        return Vec::new();
    };
    match &state.waiting_for {
        WaitingFor::PayAmountChoice { min, max, .. } => {
            let answer = |amount| GameAction::SubmitPayAmount { amount };
            return amounts_for_the_last_life(state, player, *min, *max, answer);
        }
        WaitingFor::ChooseXValue {
            min,
            max,
            pending_cast,
            ..
        } => {
            if !x_is_paid_without_a_window(pending_cast, player) {
                return Vec::new();
            }
            let answer = |value| GameAction::ChooseX { value };
            return amounts_for_the_last_life(state, player, *min, *max, answer);
        }
        _ => {}
    }
    paid_answers(state, player)
        .into_iter()
        .filter(|answer| takes_the_last_life(state, answer))
        .collect()
}

/// Whether `answer` to the standing question is paid for with the last life. An answer that
/// can't be paid for at all isn't.
pub fn takes_the_last_life(state: &GameState, answer: &GameAction) -> bool {
    state.waiting_for.acting_player().is_some_and(|player| {
        life_is_short_for(state, player, life_in_answer(state, player, answer))
            && only_with_the_last_life(|| can_be_paid(state, player, answer))
    })
}

/// [`takes_the_last_life`] for the yes to `ability`, the offer of an optional payment.
pub(super) fn offer_takes_the_last_life(state: &GameState, ability: &ResolvedAbility) -> bool {
    let Effect::PayCost { payer, .. } = &ability.effect else {
        return false;
    };
    super::targeting::resolve_effect_player_ref(state, ability, payer).is_some_and(|payer| {
        life_is_short_for(state, payer, life_in_offer(state, payer, ability))
            && only_with_the_last_life(|| effects::optional_payment_can_be_made(state, ability))
    })
}

/// CR 116.2f: whether the mana for `pending`, whose X is asked for, is paid without a payment
/// window. "Suspend X" is a special action, whose automatic payment takes the last life too;
/// that of a spell or an ability leaves it to the player.
fn x_is_paid_without_a_window(pending: &PendingCast, player: PlayerId) -> bool {
    casting::pending_suspend(pending, player).is_some()
        && !casting::payment_mode_pays_mana_manually(pending.payment_mode)
}

/// CR 107.1c + CR 107.3f: the amounts from `min` to `max`, each given by `answer`, that take the
/// last life. A larger amount never costs less, so they stand together at the end, and halving
/// finds the first.
fn amounts_for_the_last_life(
    state: &GameState,
    player: PlayerId,
    min: u32,
    max: u32,
    answer: impl Fn(u32) -> GameAction,
) -> Vec<GameAction> {
    let own = life_in_answer(state, player, &answer(max));
    if !life_is_short_for(state, player, own) {
        return Vec::new();
    }
    // The first amount from `low` on that can't be paid.
    let end_of_the_payable = |low: u32| {
        if can_be_paid(state, player, &answer(max)) {
            return max.saturating_add(1);
        }
        let (mut low, mut high) = (low, max);
        while low < high {
            let middle = low + (high - low) / 2;
            if can_be_paid(state, player, &answer(middle)) {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        low
    };
    let first = holding_back_the_last_life(|| end_of_the_payable(min));
    if first > max {
        return Vec::new();
    }
    (first..end_of_the_payable(first)).map(&answer).collect()
}

/// The answers to the standing question that may cost life, payable or not.
fn paid_answers(state: &GameState, player: PlayerId) -> Vec<GameAction> {
    match &state.waiting_for {
        WaitingFor::Priority { .. } => actions_for_life(state, player),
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
        WaitingFor::PhyrexianPayment { shards, .. } => {
            // As many answers as there are ways to pay the pips.
            if life_is_short_for(state, player, Some(life_of_pips(shards.len()))) {
                PhyrexianShard::answers(shards)
                    .into_iter()
                    .map(|choices| GameAction::SubmitPhyrexianChoices { choices })
                    .collect()
            } else {
                Vec::new()
            }
        }
        WaitingFor::DefilerPayment { .. } => vec![GameAction::DecideOptionalCost { index: 0 }],
        WaitingFor::OptionalCostChoice { cost, .. } => (0..optional_cost_options(cost).len())
            .map(|index| GameAction::DecideOptionalCost { index })
            .collect(),
        WaitingFor::DrawnThisTurnTopdeckChoice {
            cards,
            count,
            min_count,
            life_payment,
            ..
        } => {
            let most = life_for_kept_cards(*count, *min_count, *life_payment);
            if life_is_short_for(state, player, Some(most)) {
                crate::ai_support::card_selections(cards, *min_count..*count)
                    .into_iter()
                    .map(|cards| GameAction::SelectCards { cards })
                    .collect()
            } else {
                Vec::new()
            }
        }
        // "You may": the offer that is asked, if one is.
        _ => vec![GameAction::DecideOptionalEffect { accept: true }],
    }
}

fn activation(source_id: ObjectId, ability_index: usize) -> GameAction {
    GameAction::ActivateAbility {
        source_id,
        ability_index,
        payment_mode: Default::default(),
    }
}

/// CR 107.4f: 2 life for each of `pips`.
fn life_of_pips(pips: usize) -> u32 {
    u32::try_from(pips).map_or(u32::MAX, |pips| pips.saturating_mul(2))
}

/// The life for the cards that Sylvan Library lets a player keep, where `returned` of `count` go
/// back.
fn life_for_kept_cards(count: usize, returned: usize, life_payment: u32) -> u32 {
    u32::try_from(count.saturating_sub(returned))
        .map_or(u32::MAX, |kept| kept.saturating_mul(life_payment))
}

/// What `player` can do for life while nothing is asked: the abilities that name it ("{T}, Pay 1
/// life, Sacrifice this land") and the special actions, paid with mana or in another way
/// (CR 116.2).
///
/// Asked at every step of the game, so nothing is looked at that can't cost life here: most
/// boards have no such land, no K'rrik and no face-down permanent.
fn actions_for_life(state: &GameState, player: PlayerId) -> Vec<GameAction> {
    let permanents = || state.battlefield.iter().copied();
    let activated = permanents()
        .filter_map(|source_id| Some((source_id, state.objects.get(&source_id)?)))
        .filter(|(_, source)| source.controller == player)
        .flat_map(|(source_id, source)| {
            source
                .abilities
                .iter()
                .enumerate()
                .filter(|(_, ability)| {
                    ability.cost.as_ref().is_some_and(names_life) && !is_mana_ability(ability)
                })
                .map(move |(ability_index, _)| activation(source_id, ability_index))
        });
    let turned_up = permanents().filter_map(|object_id| {
        let object = state.objects.get(&object_id)?;
        if !object.face_down || object.controller != player {
            return None;
        }
        let (_, cost) = turn_face_up_prepare(state, object_id, player).ok()?;
        let asks_for_x =
            matches!(&cost, TurnFaceUpCost::Mana(cost) if super::casting_costs::cost_has_x(cost));
        let x = (!asks_for_x).then_some(0);
        Some(GameAction::TurnFaceUp { object_id, x })
    });
    if !mana_sources::life_is_short_for_mana(state, player)
        && static_abilities::player_life_payment_colors(state, player).is_empty()
    {
        return activated.chain(turned_up).collect();
    }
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
            .map(move |ability_index| activation(source_id, ability_index))
    });
    let unlocked = permanents().flat_map(|object_id| {
        room::eligible_doors(state, object_id, crate::types::ability::DoorLockOp::Unlock)
            .into_iter()
            .map(move |(_, door)| GameAction::UnlockRoomDoor { object_id, door })
    });
    let ended = end_continuous_effect::permissions_for(state, player)
        .into_iter()
        .map(|offer| GameAction::EndContinuousEffect {
            group: offer.group,
            source_name: offer.source_name,
            cost: offer.cost,
        });
    activated
        .chain(foretold)
        .chain(suspended)
        .chain(turned_up)
        .chain(unlocked)
        .chain(ended)
        .chain([GameAction::CompanionToHand, GameAction::RollPlanarDie])
        .collect()
}

/// The most life that `answer` takes itself, besides the lands that pay for it ([`life_in_cost`]).
fn life_in_answer(state: &GameState, player: PlayerId, answer: &GameAction) -> Option<u32> {
    let mana = |cost: &ManaCost| life_in_mana_cost(state, player, cost);
    // Asked for by a permanent or a spell, and by a resolving ability.
    let of = |source: ObjectId, cost: &AbilityCost| life_in_cost(state, player, cost, Some(source));
    let any = |cost: &AbilityCost| life_in_cost(state, player, cost, None);
    match (&state.waiting_for, answer) {
        (WaitingFor::Priority { .. }, GameAction::TurnFaceUp { object_id, .. }) => {
            match turn_face_up_prepare(state, *object_id, player) {
                Ok((_, TurnFaceUpCost::Mana(cost))) => mana(&cost),
                Ok((_, TurnFaceUpCost::NonMana(cost))) => of(*object_id, &cost),
                Err(_) => Some(0),
            }
        }
        (
            WaitingFor::Priority { .. },
            GameAction::ActivateAbility {
                source_id,
                ability_index,
                ..
            },
        ) => casting::activated_cost(state, *source_id, *ability_index)
            .map_or(Some(0), |cost| of(*source_id, &cost)),
        (WaitingFor::Priority { .. }, GameAction::UnlockRoomDoor { object_id, door }) => {
            room::unlock_cost(state, player, *object_id, *door).map_or(Some(0), |cost| mana(&cost))
        }
        (WaitingFor::Priority { .. }, GameAction::EndContinuousEffect { cost, .. }) => mana(cost),
        (
            WaitingFor::ResolutionOptionalPaymentChoice { costs, .. },
            GameAction::ChooseResolutionOptionalPaymentBranch {
                choice: ResolutionOptionalPaymentChoice::Pay { index },
            },
        ) => costs
            .iter()
            .find(|option| option.index == *index)
            .map_or(Some(0), |option| any(&option.cost)),
        (WaitingFor::UnlessPayment { cost, .. }, GameAction::PayUnlessCost { pay: true }) => {
            any(cost)
        }
        (
            WaitingFor::UnlessPaymentChooseCost { costs, .. },
            GameAction::ChooseUnlessCostBranch {
                choice: UnlessCostBranch::Pay { index },
            },
        ) => costs.get(*index).map_or(Some(0), any),
        (
            WaitingFor::CombatTaxPayment { total_cost, .. },
            GameAction::PayCombatTax { accept: true },
        ) => mana(total_cost),
        (WaitingFor::ReplacementChoice { .. }, GameAction::ChooseReplacement { index: 0 }) => {
            entry_cost(state, player).map_or(Some(0), |(cost, source)| of(source, cost))
        }
        (WaitingFor::PayAmountChoice { resource, .. }, GameAction::SubmitPayAmount { amount }) => {
            match resource {
                PayableResource::Life => Some(*amount),
                PayableResource::Mana {
                    base_cost,
                    composition,
                    ..
                } => mana(&composition.cost_of(base_cost, *amount)),
                PayableResource::Energy
                | PayableResource::Counters
                | PayableResource::TapCountX
                | PayableResource::Speed => Some(0),
            }
        }
        (WaitingFor::ChooseXValue { pending_cast, .. }, GameAction::ChooseX { value }) => mana(
            &casting::announced_mana_for_x(state, player, pending_cast, *value),
        ),
        (WaitingFor::PhyrexianPayment { .. }, GameAction::SubmitPhyrexianChoices { choices }) => {
            Some(life_of_pips(paid_with_life(choices)))
        }
        (
            WaitingFor::DefilerPayment { life_cost, .. },
            GameAction::DecideOptionalCost { index: 0 },
        ) => Some(*life_cost),
        (
            WaitingFor::OptionalCostChoice {
                cost, pending_cast, ..
            },
            GameAction::DecideOptionalCost { index },
        ) => match optional_cost_options(cost).get(*index) {
            Some(OptionalCostOption::Pay(cost)) => of(pending_cast.object_id, cost),
            Some(OptionalCostOption::Decline) | None => Some(0),
        },
        (
            WaitingFor::DrawnThisTurnTopdeckChoice {
                count,
                life_payment,
                ..
            },
            GameAction::SelectCards { cards },
        ) => Some(life_for_kept_cards(*count, cards.len(), *life_payment)),
        (
            _,
            GameAction::DecideOptionalEffect { accept: true }
            | GameAction::DecideOptionalEffectAndRemember {
                choice: AutoMayChoice::Accept,
                ..
            },
        ) => match optional_prompt_owner(state) {
            Some(OptionalPromptOwner::RepeatedPayment(payment)) => {
                life_in_offer(state, player, payment)
            }
            Some(OptionalPromptOwner::Frame(_)) => asked_offer(state).map_or(Some(0), |frame| {
                life_in_offer(state, player, &frame.ability)
            }),
            Some(OptionalPromptOwner::ScopedSearch(..) | OptionalPromptOwner::ModalTrigger(_))
            | None => Some(0),
        },
        _ => Some(0),
    }
}

/// [`life_in_cost`] of the payment that `ability` offers.
fn life_in_offer(state: &GameState, payer: PlayerId, ability: &ResolvedAbility) -> Option<u32> {
    let Effect::PayCost { cost, scale, .. } = &ability.effect else {
        return Some(0);
    };
    match (life_in_cost(state, payer, cost, None)?, scale) {
        (life, None) => Some(life),
        // However many times it is paid.
        (0, Some(_)) => Some(0),
        (_, Some(_)) => None,
    }
}

/// How many of the pips are paid with life.
fn paid_with_life(choices: &[ShardChoice]) -> usize {
    choices
        .iter()
        .filter(|choice| matches!(choice, ShardChoice::PayLife))
        .count()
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
        ) => special_action_can_be_paid(state, player, answer),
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
            entry_cost(state, player).is_some_and(|(cost, source)| {
                cost.is_payable_for_replacement(state, player, source)
            })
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
        (WaitingFor::ChooseXValue { pending_cast, .. }, GameAction::ChooseX { value }) => {
            x_is_paid_without_a_window(pending_cast, player)
                && casting::announced_x_mana_is_payable(
                    state,
                    player,
                    pending_cast,
                    *value,
                    &HashSet::new(),
                )
        }
        // CR 118.13a: a pip that is only announced isn't paid yet. The payment asks again.
        (
            WaitingFor::PhyrexianPayment {
                spell_object,
                shards,
                ..
            },
            GameAction::SubmitPhyrexianChoices { choices },
        ) => {
            choices.len() == shards.len()
                && paid_with_life(choices) > 0
                && match casting::manual_activation_phyrexian_prompt_kind(state) {
                    Some(casting::ManualPhyrexianPrompt::Announcement) => false,
                    Some(casting::ManualPhyrexianPrompt::Payment) => life_costs::can_pay_life_cost(
                        state,
                        player,
                        life_of_pips(paid_with_life(choices)),
                    ),
                    None => state
                        .pending_cast
                        .as_deref()
                        .and_then(|pending| {
                            auto_payment_keeps_elected_life(state, player, pending, choices)
                        })
                        .unwrap_or_else(|| {
                            casting::pending_phyrexian_route_is_payable(
                                state,
                                player,
                                *spell_object,
                                choices,
                            )
                        }),
                }
        }
        (
            WaitingFor::DefilerPayment { life_cost, .. },
            GameAction::DecideOptionalCost { index: 0 },
        ) => life_costs::can_pay_life_cast_or_activation_cost(state, player, *life_cost),
        // The mana of an additional cost is paid with the spell's.
        (
            WaitingFor::OptionalCostChoice {
                cost, pending_cast, ..
            },
            GameAction::DecideOptionalCost { index },
        ) => match optional_cost_options(cost).get(*index) {
            Some(OptionalCostOption::Pay(cost)) => {
                names_life(cost) && cost.is_payable_for_spell(state, player, pending_cast.object_id)
            }
            Some(OptionalCostOption::Decline) | None => false,
        },
        (
            WaitingFor::DrawnThisTurnTopdeckChoice {
                count,
                life_payment,
                ..
            },
            GameAction::SelectCards { cards },
        ) => {
            let life = life_for_kept_cards(*count, cards.len(), *life_payment);
            life > 0 && life_costs::can_pay_life_cost(state, player, life)
        }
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
    effect: &ResolvedAbility,
    cost: &AbilityCost,
) -> bool {
    match cost {
        // CR 120.3: "unless they have it deal 5 damage to them" (Blazing Salvo) can always be
        // chosen, and spares the last life only where more is left.
        AbilityCost::EffectCost {
            effect: instruction,
        } => match instruction.as_ref() {
            Effect::DealDamage { amount, .. } => {
                let damage = quantity::resolve_quantity_with_targets(state, amount, effect);
                !last_life_is_held_back()
                    || u32::try_from(damage).unwrap_or(0) <= life_to_spare(state, player)
            }
            _ => false,
        },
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
        // What else a player pays here takes no life: "unless they discard a card".
        _ => false,
    }
}

/// Whether `cost` names life, alone or among other parts.
fn names_life(cost: &AbilityCost) -> bool {
    match cost {
        AbilityCost::PayLife { .. } => true,
        AbilityCost::Composite { costs } => costs.iter().any(names_life),
        _ => false,
    }
}

/// CR 614.12a: the cost of "as this enters, you may pay", with the permanent that asks for it,
/// if the standing question is about one that `player` pays.
fn entry_cost(state: &GameState, player: PlayerId) -> Option<(&AbilityCost, ObjectId)> {
    let pending = state.pending_replacement.as_ref()?;
    let ([id], false, None) = (
        pending.candidates.as_slice(),
        pending.may_cost_paid,
        &pending.may_cost_remaining,
    ) else {
        return None;
    };
    if replacement::pending_replacement_cost_payer(state, pending) != Some(player) {
        return None;
    }
    match &replacement::replacement_definition_for_id(state, *id)?.mode {
        ReplacementMode::MayCost { cost, .. } => Some((cost, id.source)),
        _ => None,
    }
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
            turn_face_up_offer(state, player, *object_id).is_some()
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
            // The mana of an ability is paid by hand where it takes the last life.
            let names_life = || {
                casting::activated_cost(state, *source_id, *ability_index)
                    .is_some_and(|cost| names_life(&cost))
            };
            (names_life()
                || casting::suspend_ability_indices(state, *source_id).contains(ability_index))
                && casting::can_activate_ability_now(state, player, *source_id, *ability_index)
        }
        _ => false,
    }
}
