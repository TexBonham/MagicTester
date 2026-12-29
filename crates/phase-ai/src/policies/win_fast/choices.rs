//! What the bot answers when it is asked: offers, prices, targets and colors.

use engine::game::engine::apply_as_current_for_simulation;
use engine::game::mana_payment::compute_hand_color_demand;
use engine::types::ability::{BasicLandType, ChoiceType, CostCategory, Effect, TargetFilter};
use engine::types::card_type::CoreType;
use engine::types::game_state::{GameState, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaColor;
use engine::types::zones::Zone;

use super::gains::brings_something;
use super::library::{cards_taken_by, empties_the_library};
use super::life::costs_too_much_life;
use super::FOR_NOTHING;
use crate::ability_chain::collect_chain_effects;
use crate::policies::context::{collect_resolved_abilities, PolicyContext};
use crate::policies::land_animation::colors_produced_by_land;
use crate::policies::registry::{PolicyReason, PolicyVerdict};
use crate::search::deck_color_demand;

/// "You may": what brings something for nothing is accepted.
pub(super) fn offer_verdict(ctx: &PolicyContext<'_>) -> PolicyVerdict {
    let (state, player) = (ctx.state, ctx.ai_player);
    let na = || PolicyVerdict::neutral(PolicyReason::new("win_fast_na"));
    let Some(offer) = state
        .active_optional_effect_frame()
        .map(|frame| &*frame.ability)
        .filter(|ability| ability.controller == player)
    else {
        return na();
    };
    let taken = cards_taken_by(state, player, offer);
    if let Some(refused) = empties_the_library(ctx, offer.source_id, taken) {
        return refused;
    }
    let steps: Vec<&Effect> = collect_resolved_abilities(offer)
        .into_iter()
        .map(|step| &step.effect)
        .collect();
    if steps.iter().any(|effect| brings_something(ctx, effect))
        && !steps.iter().any(|effect| takes_a_card(effect))
    {
        return PolicyVerdict::preference(
            FOR_NOTHING,
            PolicyReason::new("win_fast_offer_for_nothing"),
        );
    }
    na()
}

/// "Create a Food token or a Treasure token": the one that is mana for the next spell.
pub(super) fn branch_verdict(ctx: &PolicyContext<'_>, index: usize) -> PolicyVerdict {
    let WaitingFor::ChooseOneOfBranch {
        controller,
        branches,
        ..
    } = &ctx.state.waiting_for
    else {
        return PolicyVerdict::neutral(PolicyReason::new("win_fast_na"));
    };
    let makes_a_treasure = |effect: &Effect| {
        matches!(effect, Effect::Token { types, owner: TargetFilter::Controller, .. }
            if types.iter().any(|kind| kind == "Treasure"))
    };
    let is_mana = *controller == ctx.ai_player
        && branches.get(index).is_some_and(|branch| {
            collect_chain_effects(branch)
                .into_iter()
                .any(makes_a_treasure)
        });
    if is_mana {
        PolicyVerdict::preference(FOR_NOTHING, PolicyReason::new("win_fast_a_treasure"))
    } else {
        PolicyVerdict::neutral(PolicyReason::new("win_fast_na"))
    }
}

/// "Up to three": a target that is left out brings nothing. One that would only do harm is
/// refused, or costs more than this, so the bot still leaves it out.
pub(super) fn left_out_verdict() -> PolicyVerdict {
    PolicyVerdict::preference(
        -FOR_NOTHING,
        PolicyReason::new("win_fast_leaves_a_target_out"),
    )
}

/// A choice with a price, made on a copy of the game: what counts is what it leaves the bot
/// in hand and in play. So a land is paid for and not sacrificed, enters ready to use if two
/// life or the order of two rules can have it so, and a new card is drawn rather than an old
/// one taken back in its place.
pub(super) fn outcome_verdict(ctx: &PolicyContext<'_>) -> PolicyVerdict {
    let (state, player) = (ctx.state, ctx.ai_player);
    let na = || PolicyVerdict::neutral(PolicyReason::new("win_fast_na"));
    let mut after = state.clone();
    if apply_as_current_for_simulation(&mut after, ctx.candidate.action.clone()).is_err() {
        return na();
    }
    let life = |state: &GameState| state.players[usize::from(player.0)].life;
    let paid = life(state) - life(&after);
    if paid > 0 && costs_too_much_life(2 * paid, life(state)) {
        return PolicyVerdict::reject(
            PolicyReason::new("win_fast_costs_too_much_life").with_fact("paid", i64::from(paid)),
        );
    }
    let has = |state: &GameState| {
        let lands_and_others = state
            .battlefield
            .iter()
            .filter_map(|id| state.objects.get(id))
            .filter(|object| object.controller == player);
        let (ready, all) = lands_and_others.fold((0, 0), |(ready, all), object| {
            let is_ready = !object.tapped && object.card_types.core_types.contains(&CoreType::Land);
            (ready + i32::from(is_ready), all + 1)
        });
        let hand = state.players[usize::from(player.0)].hand.len() as i32;
        (hand + all, ready)
    };
    let ((cards, ready), (cards_after, ready_after)) = (has(state), has(&after));
    let old_cards = after.players[usize::from(player.0)]
        .hand
        .iter()
        .any(|card| {
            state
                .objects
                .get(card)
                .is_some_and(|object| object.zone == Zone::Graveyard)
        });
    let left = cards_after - cards + i32::from(ready_after > ready) - i32::from(old_cards);
    PolicyVerdict::score(
        FOR_NOTHING * f64::from(left),
        PolicyReason::new("win_fast_what_it_leaves").with_fact("left", i64::from(left)),
    )
}

/// "As this enters, choose a color": the one that the bot's cards ask for and its lands
/// don't make yet.
pub(super) fn named_choice_verdict(ctx: &PolicyContext<'_>, choice: &str) -> PolicyVerdict {
    let WaitingFor::NamedChoice {
        player,
        choice_type,
        options,
        ..
    } = &ctx.state.waiting_for
    else {
        return PolicyVerdict::neutral(PolicyReason::new("win_fast_na"));
    };
    let color_of = |choice: &str| match choice_type {
        ChoiceType::Color { .. } => choice.parse::<ManaColor>().ok(),
        ChoiceType::BasicLandType => choice
            .parse::<BasicLandType>()
            .ok()
            .map(BasicLandType::mana_color),
        _ => None,
    };
    let (state, bot) = (ctx.state, ctx.ai_player);
    let of_the_hand = compute_hand_color_demand(state, bot, ObjectId(0));
    let of_the_deck = deck_color_demand(state, bot);
    let made: Vec<ManaColor> = state
        .battlefield
        .iter()
        .filter_map(|id| state.objects.get(id))
        .filter(|object| object.controller == bot)
        .flat_map(colors_produced_by_land)
        .collect();
    let wanted = |choice: &str| {
        let color = color_of(choice)?;
        let at = ManaColor::ALL.iter().position(|known| *known == color)?;
        let sources = made.iter().filter(|made| **made == color).count() as u32;
        let lacking = if sources == 0 { of_the_hand[at] } else { 0 };
        Some((lacking, of_the_deck[at] / (1 + sources)))
    };
    let best = options.iter().filter_map(|option| wanted(option)).max();
    if *player == bot && best.is_some() && wanted(choice) == best {
        PolicyVerdict::preference(FOR_NOTHING, PolicyReason::new("win_fast_color_that_lacks"))
    } else {
        PolicyVerdict::neutral(PolicyReason::new("win_fast_na"))
    }
}

/// Whether the effect asks for a card or a permanent of the bot.
fn takes_a_card(effect: &Effect) -> bool {
    match effect {
        Effect::Sacrifice { .. } | Effect::Discard { .. } => true,
        Effect::PayCost { cost, .. } => cost.categories().iter().any(|category| {
            !matches!(
                category,
                CostCategory::ManaOnly | CostCategory::PaysLife | CostCategory::PaysEnergy
            )
        }),
        _ => false,
    }
}
