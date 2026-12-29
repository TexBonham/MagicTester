//! What draws and mills leave in the own library.

use engine::ai_support::legal_actions;
use engine::game::game_object::GameObject;
use engine::game::object_reads::Reader;
use engine::game::quantity::{resolve_quantity, resolve_quantity_with_targets};
use engine::types::ability::{
    quantity_expr_target_slot_filter, AbilityDefinition, Effect, ObjectScope, QuantityExpr,
    QuantityRef, ResolvedAbility, TargetFilter,
};
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::{GameState, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::player::PlayerId;
use engine::types::triggers::TriggerMode;
use engine::types::zones::Zone;

use crate::ability_chain::collect_chain_effects;
use crate::cast_facts::{cast_facts_for_object, is_cast_family_action};
use crate::policies::context::{collect_resolved_abilities, PolicyContext};
use crate::policies::game_plan::wins_by_the_plan;
use crate::policies::registry::{PolicyReason, PolicyVerdict};
use crate::projection::play_out;

/// What draws leave in the library, so that the deck lives through its next turns.
pub(in crate::policies) const CARDS_TO_KEEP: usize = 5;

/// With more cards than that no single move empties the library, whatever it sets off.
const SHORT_LIBRARY: usize = 40;
/// A move so far behind the best one is practically never made.
const NO_RIVAL: f64 = 1.0;
/// So many moves are played out for one decision. If all of them draw too much, the others
/// most likely do as well, and each takes its time on a board that sets off so much.
const MOST_PLAYED_OUT: usize = 8;

/// Whether the library is short and a permanent of the bot takes cards from it whenever the
/// bot does something ("whenever a land you control enters, draw a card"). Then each move
/// has to be looked at with all that it sets off.
pub(crate) fn is_drawn_empty_by_triggers(state: &GameState, player: PlayerId) -> bool {
    let takes_cards = |object: &GameObject| {
        object.trigger_definitions.iter_unchecked().any(|entry| {
            let trigger = &entry.definition;
            let is_by_the_way =
                !matches!(trigger.mode, TriggerMode::Phase | TriggerMode::DamageDone);
            let must_happen = |execute: &&AbilityDefinition| !trigger.optional && !execute.optional;
            is_by_the_way
                && trigger
                    .execute
                    .as_deref()
                    .filter(must_happen)
                    .is_some_and(|execute| {
                        collect_chain_effects(execute).into_iter().any(|effect| {
                            own_cards_moved(effect).is_some()
                                || matches!(effect, Effect::Dig { .. })
                        })
                    })
        })
    };
    state.players[usize::from(player.0)].library.len() <= SHORT_LIBRARY
        && state
            .battlefield
            .iter()
            .filter_map(|id| state.objects.get(id))
            .any(|object| object.controller == player && takes_cards(object))
}

/// Refuses the moves whose triggers would leave fewer than [`CARDS_TO_KEEP`] cards in the
/// library, or none to draw. Only the moves that the bot could choose are played out.
pub(super) fn spare_the_library(
    state: &GameState,
    player: PlayerId,
    scored: &mut [(GameAction, f64)],
) {
    if !state.stack.is_empty() || !is_drawn_empty_by_triggers(state, player) {
        return;
    }
    let mut looked_at = vec![false; scored.len()];
    let mut played_out = 0;
    loop {
        let best = scored
            .iter()
            .map(|(_, score)| *score)
            .fold(f64::NEG_INFINITY, f64::max);
        let next = (0..scored.len()).find(|&at| !looked_at[at] && scored[at].1 > best - NO_RIVAL);
        let Some(at) = next else {
            return;
        };
        looked_at[at] = true;
        if !can_set_something_off(&scored[at].0) {
            continue;
        }
        if played_out == MOST_PLAYED_OUT || draws_too_much(state, player, &scored[at].0) {
            scored[at].1 = f64::NEG_INFINITY;
        }
        played_out = (played_out + 1).min(MOST_PLAYED_OUT);
    }
}

fn can_set_something_off(action: &GameAction) -> bool {
    matches!(
        action,
        GameAction::PlayLand { .. } | GameAction::ActivateAbility { .. }
    ) || is_cast_family_action(action)
}

fn draws_too_much(state: &GameState, player: PlayerId, action: &GameAction) -> bool {
    let library = |state: &GameState| state.players[usize::from(player.0)].library.len();
    let is_out = |state: &GameState| state.players[usize::from(player.0)].is_eliminated;
    // The more a move sets off, the less certain it is how many cards it takes in the end.
    let runs_dry = |after: &GameState| {
        let taken = library(state).saturating_sub(library(after));
        taken > 0 && library(after) < CARDS_TO_KEEP + taken / 2
    };
    let answer = |now: &GameState| answer_of_the_bot(now, player);
    // With an empty library the next draw is what matters.
    let is_enough = |now: &GameState| is_out(now) || library(now) == 0 && library(state) > 0;
    let after = play_out(state, player, action, answer, is_enough);
    tracing::debug!(
        target: "phase_ai::decision_trace",
        ?action,
        library = library(state),
        after = ?after.as_ref().map(library),
        "a move is played out"
    );
    match after {
        Ok(after) => match after.waiting_for {
            WaitingFor::GameOver { winner } => winner != Some(player),
            _ => is_out(&after) || runs_dry(&after),
        },
        // Nobody knows, and there is little left to lose.
        Err(_) => library(state) <= 2 * CARDS_TO_KEEP,
    }
}

/// What the bot will answer when it is asked in earnest: it finds what it searches for, and it
/// accepts an offer that takes no card from the library by itself.
fn answer_of_the_bot(state: &GameState, player: PlayerId) -> Option<GameAction> {
    if state.waiting_for.acting_player() != Some(player) {
        return None;
    }
    match state.waiting_for {
        WaitingFor::SearchChoice { .. } => {
            legal_actions(state)
                .into_iter()
                .max_by_key(|action| match action {
                    GameAction::SelectCards { cards } => cards.len(),
                    _ => 0,
                })
        }
        WaitingFor::OptionalEffectChoice { .. } => {
            let takes_cards = state
                .active_optional_effect_frame()
                .is_some_and(|frame| cards_taken_by(state, player, &frame.ability) > 0);
            let accepts = GameAction::DecideOptionalEffect { accept: true };
            let is_accepted = !takes_cards && legal_actions(state).contains(&accepts);
            Some(GameAction::DecideOptionalEffect {
                accept: is_accepted,
            })
        }
        _ => None,
    }
}

/// The kind and number of counters that `effect` puts on the permanent it comes from.
pub(super) fn counters_put_on_itself<'a>(
    state: &GameState,
    player: PlayerId,
    source: ObjectId,
    effect: &'a Effect,
) -> Option<(&'a CounterType, i32)> {
    match effect {
        Effect::PutCounter {
            counter_type,
            count,
            target: TargetFilter::SelfRef,
        } => Some((counter_type, resolve_quantity(state, count, player, source))),
        _ => None,
    }
}

pub(super) fn counts_own_counters(amount: &QuantityExpr, counter: &CounterType) -> bool {
    amount.any_ref(&mut |quantity| {
        matches!(quantity, QuantityRef::CountersOn { scope: ObjectScope::Source, counter_type }
            if counter_type.as_ref().is_none_or(|counted| counted == counter))
    })
}

/// Refuses what takes so many cards of the own library that fewer than [`CARDS_TO_KEEP`]
/// stay. `None` if it doesn't, also for what takes none, and for a card that wins this turn
/// by the player's plan: nobody needs a library after that.
pub(super) fn empties_the_library(
    ctx: &PolicyContext<'_>,
    source: ObjectId,
    taken: u32,
) -> Option<PolicyVerdict> {
    let library = ctx.state.players[usize::from(ctx.ai_player.0)]
        .library
        .len();
    let stays = library.saturating_sub(taken as usize);
    (taken > 0 && stays < CARDS_TO_KEEP && !wins_by_the_plan(ctx, source)).then(|| {
        PolicyVerdict::reject(
            PolicyReason::new("win_fast_empties_the_library")
                .with_fact("library", library as i64)
                .with_fact("taken", i64::from(taken)),
        )
    })
}

/// What a spell takes from the own library, on resolving and when it enters.
pub(super) fn cards_taken_by_spell(ctx: &PolicyContext<'_>, spell: &GameObject) -> u32 {
    let facts = cast_facts_for_object(spell);
    let entering = facts
        .immediate_etb_triggers
        .iter()
        .filter_map(|trigger| trigger.execute.as_deref());
    let effects: Vec<&Effect> = facts
        .primary_effects
        .iter()
        .copied()
        .chain(entering)
        .flat_map(collect_chain_effects)
        .collect();
    cards_taken(ctx.state, ctx.ai_player, spell.id, &effects)
}

pub(super) fn cards_taken(
    state: &GameState,
    player: PlayerId,
    source: ObjectId,
    effects: &[&Effect],
) -> u32 {
    if effects.iter().any(|effect| wins(effect)) {
        return 0;
    }
    effects
        .iter()
        .enumerate()
        .filter_map(|(at, effect)| Some((at, own_cards_moved(effect)?)))
        .map(|(at, count)| {
            let added = added_to_the_count(state, player, source, &effects[..at], count);
            let cards = resolve_quantity(state, count, player, source) + added;
            if quantity_expr_target_slot_filter(count).is_some() {
                // The target is yet to be chosen: at most the strongest creature.
                cards.max(greatest_power(state, player))
            } else if count.contains_x() {
                // So is X, and with 0 nobody casts it.
                cards.max(1)
            } else {
                cards
            }
        })
        .fold(0, |total, cards| total + cards.max(0) as u32)
}

fn greatest_power(state: &GameState, player: PlayerId) -> i32 {
    state
        .battlefield
        .iter()
        .filter_map(|id| state.objects.get(id))
        .filter(|object| object.controller == player)
        .filter_map(|object| object.power(Reader::Outside))
        .max()
        .unwrap_or(0)
}

/// What the instructions `before` it add to a count: "put a counter on it, then draw a card
/// for each counter on it".
pub(in crate::policies) fn added_to_the_count(
    state: &GameState,
    player: PlayerId,
    source: ObjectId,
    before: &[&Effect],
    count: &QuantityExpr,
) -> i32 {
    before
        .iter()
        .filter_map(|effect| counters_put_on_itself(state, player, source, effect))
        .filter(|(counter, _)| counts_own_counters(count, counter))
        .map(|(_, added)| added)
        .sum()
}

/// The same for an ability that waits for an answer, with its X if it has one.
pub(in crate::policies) fn cards_taken_by(
    state: &GameState,
    player: PlayerId,
    ability: &ResolvedAbility,
) -> u32 {
    let steps = collect_resolved_abilities(ability);
    if ability.controller != player || steps.iter().any(|step| wins(&step.effect)) {
        return 0;
    }
    steps
        .into_iter()
        .filter_map(|step| {
            own_cards_moved(&step.effect)
                .map(|count| resolve_quantity_with_targets(state, count, step))
        })
        .fold(0, |total, cards| total + cards.max(0) as u32)
}

/// How many cards `effect` takes from the top of the own library, if any.
pub(super) fn own_cards_moved(effect: &Effect) -> Option<&QuantityExpr> {
    match effect {
        // "Target player draws" as well: the bot aims at itself.
        Effect::Draw {
            count,
            target: TargetFilter::Controller | TargetFilter::Player,
        }
        | Effect::Mill {
            count,
            target: TargetFilter::Controller,
            ..
        }
        | Effect::ExileTop {
            count,
            player: TargetFilter::Controller,
            ..
        }
        // "Reveal the top X cards ... put the rest into your graveyard."
        | Effect::Dig {
            count,
            player: TargetFilter::Controller,
            rest_destination: Some(Zone::Graveyard | Zone::Exile | Zone::Hand),
            ..
        } => Some(count),
        _ => None,
    }
}

fn wins(effect: &Effect) -> bool {
    matches!(effect, Effect::WinTheGame { .. })
}
