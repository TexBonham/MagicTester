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
//!   answer, an X spell until X can be 1.
//! * **What costs only the tap is used.** Each turn.
//! * **The deck doesn't kill its own player.** Draws leave a few cards in the library, and
//!   a permanent that takes more life each turn isn't fed when it takes too much.

use engine::game::casting::effective_spell_cost;
use engine::game::commander::commander_tax;
use engine::game::game_object::GameObject;
use engine::game::hand_card::can_cast_from_hand;
use engine::game::mana_sources::unused_mana;
use engine::game::object_reads::Reader;
use engine::game::quantity::{resolve_quantity, resolve_quantity_with_targets};
use engine::game::turns::unspent_mana_stays;
use engine::types::ability::{
    AbilityDefinition, AbilityKind, ControllerRef, CostCategory, Effect, ObjectScope, QuantityExpr,
    QuantityRef, ResolvedAbility, TargetFilter,
};
use engine::types::actions::GameAction;
use engine::types::card_type::CoreType;
use engine::types::counter::CounterType;
use engine::types::game_state::{GameState, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::ManaType;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::triggers::TriggerMode;
use engine::types::zones::Zone;

use super::anti_self_harm::untargeted_effect_confirms_ai_payoff;
use super::context::{collect_resolved_abilities, PolicyContext, PolicySweep};
use super::effect_classify::{effect_polarity, EffectPolarity};
use super::fetch_land_patience::fetches_an_untapped_land;
use super::registry::{DecisionKind, PolicyId, PolicyReason, PolicyVerdict, TacticalPolicy};
use super::strategy_helpers::is_own_main_phase;
use crate::ability_chain::collect_chain_effects;
use crate::answers::{answer_targets, AnswerTargets};
use crate::cast_facts::{
    cast_facts_for_object, effective_activated_ability, is_cast_family_action,
};
use crate::config::Goal;
use crate::features::landfall::ability_searches_library_for_land;
use crate::features::mana_ramp::{chain_has_mana_effect, is_ramp_piece_parts};
use crate::features::DeckFeatures;
use crate::search::ability_interacts_with_stack;

/// For each mana that would be left over although another choice of spells uses it. More than
/// what the other policies' opinions about two spells usually differ by.
const WASTED_MANA: f64 = 1.0;
/// An X spell takes what the others leave: it grows with the mana of later turns.
const X_COMES_LAST: f64 = 1.0;
/// For a mana maker in the first turns: more than what a creature brings by the other
/// policies, and three mana that are left over this turn.
const MANA_MAKER_FIRST: f64 = 4.0;
/// So many own turns a mana maker comes before everything else. It pays for itself in the
/// turns after it, and there must be some.
const MANA_MAKER_TURNS: u32 = 4;
/// A card, or something like it, that costs nothing, or only the tap.
const FOR_NOTHING: f64 = 1.5;
/// A creature with that much power attacks before it is tapped for an ability.
const POWER_TO_ATTACK_WITH: i32 = 3;
/// What draws leave in the library, so that the deck lives through its next turns.
pub(super) const CARDS_TO_KEEP: usize = 5;
/// How far below passing a move goes that has to wait for another.
const WAITS_ITS_TURN: f64 = 5.0;

pub(crate) fn on(habit: char) -> bool {
    // TRIAL
    static HABITS: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new(); // TRIAL
    HABITS
        .get_or_init(|| std::env::var("HABITS").ok())
        .as_ref()
        .is_none_or(|on| on.contains(habit)) // TRIAL
} // TRIAL
pub struct WinFastPolicy;

impl TacticalPolicy for WinFastPolicy {
    fn id(&self) -> PolicyId {
        PolicyId::WinFast
    }

    fn decision_kinds(&self) -> &'static [DecisionKind] {
        &[DecisionKind::CastSpell, DecisionKind::ActivateAbility]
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
        self.verdict_in_sweep(ctx, &mut PolicySweep::new(ctx.state, ctx.decision))
    }

    fn verdict_in_sweep(
        &self,
        ctx: &PolicyContext<'_>,
        sweep: &mut PolicySweep<'_>,
    ) -> PolicyVerdict {
        if ctx.config.goal != Goal::WinFast {
            return PolicyVerdict::neutral(PolicyReason::new("win_fast_na"));
        }
        match &ctx.candidate.action {
            GameAction::CastSpell { object_id, .. } => cast_verdict(ctx, sweep, *object_id),
            GameAction::ActivateAbility { source_id, .. } => activation_verdict(ctx, *source_id),
            GameAction::DecideOptionalEffect { accept: true } => offer_verdict(ctx),
            GameAction::ChooseBranch { index } => branch_verdict(ctx, *index),
            _ => PolicyVerdict::neutral(PolicyReason::new("win_fast_na")),
        }
    }
}

/// Whether `policy` only holds something back for what opponents could do, which costs a seat
/// turns that plays to win fast against opponents who do nothing. When they do act, it is
/// `ReactiveSelfProtection` that answers.
pub(super) fn has_no_say(goal: Goal, policy: PolicyId) -> bool {
    goal == Goal::WinFast
        && on('h') // TRIAL
        && matches!(
            policy,
            PolicyId::HoldManaUpForInteraction
                | PolicyId::InteractionReservation
                | PolicyId::BoardWipeTelegraph
        )
}

fn cast_verdict(
    ctx: &PolicyContext<'_>,
    sweep: &mut PolicySweep<'_>,
    spell: ObjectId,
) -> PolicyVerdict {
    let (state, player) = (ctx.state, ctx.ai_player);
    let Some(object) = state.objects.get(&spell) else {
        return PolicyVerdict::neutral(PolicyReason::new("win_fast_na"));
    };
    if on('4') && // TRIAL
    answer_targets(state, player, spell) == AnswerTargets::Missing
    {
        return PolicyVerdict::reject(PolicyReason::new("win_fast_nothing_to_answer"));
    }
    if on('x') && // TRIAL
    object.mana_cost.has_x() && !can_cast_from_hand(state, player, spell)
    {
        return PolicyVerdict::reject(PolicyReason::new("win_fast_x_would_be_zero"));
    }
    if on('4') && // TRIAL
    would_only_be_evoked(ctx, object)
    {
        return PolicyVerdict::reject(PolicyReason::new("win_fast_only_to_be_sacrificed"));
    }
    if on('3') && // TRIAL
    waits_for_a_better_moment(state, player)
        && !object.abilities.iter().any(ability_interacts_with_stack)
    {
        return PolicyVerdict::reject(PolicyReason::new("win_fast_wait_for_the_main_phase"));
    }
    if on('6') {
        // TRIAL
        if let Some(refused) = empties_the_library(state, player, cards_taken_by_spell(ctx, object))
        {
            return refused;
        }
    } // TRIAL
    if !is_own_main_phase(ctx) {
        return PolicyVerdict::neutral(PolicyReason::new("win_fast_na"));
    }
    let hand = sweep.hand.get_or_insert_with(|| CastableHand::of(ctx));
    let wasted = hand.most_mana_used(None) - hand.most_mana_used(Some(spell));
    let wasted = if on('o') { wasted } else { 0 }; // TRIAL
    let is_early = state.players[usize::from(player.0)].turns_taken <= MANA_MAKER_TURNS;
    let is_early = is_early && on('r'); // TRIAL
    let first = if is_early && makes_mana(object) {
        let ramp = std::env::var("RAMP")
            .ok()
            .and_then(|w| w.parse().ok())
            .unwrap_or(MANA_MAKER_FIRST); // TRIAL
        ramp // TRIAL
    } else {
        0.0
    };
    let last = if object.mana_cost.has_x() && hand.has_another(spell) {
        X_COMES_LAST
    } else {
        0.0
    };
    let last = if on('o') { last } else { 0.0 }; // TRIAL
    let per_mana = std::env::var("WASTE")
        .ok()
        .and_then(|w| w.parse().ok())
        .unwrap_or(WASTED_MANA); // TRIAL
    let delta = first - last - per_mana * f64::from(wasted);
    PolicyVerdict::score(
        delta,
        PolicyReason::new("win_fast_order_of_spells")
            .with_fact("mana", i64::from(hand.mana))
            .with_fact("wasted", i64::from(wasted)),
    )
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
    if on('3') && // TRIAL
    costs.contains(&CostCategory::ManaOnly)
        && waits_for_a_better_moment(state, player)
        && has_a_card_for_the_mana(state, player)
        && !ability_interacts_with_stack(&ability)
    {
        return PolicyVerdict::reject(PolicyReason::new("win_fast_wait_for_the_main_phase"));
    }
    if let Some(price) = life_price_of_feeding(state, player, object, &ability) {
        let life = state.players[usize::from(player.0)].life;
        if on('7') && // TRIAL
        2 * price >= life
        {
            return PolicyVerdict::reject(
                PolicyReason::new("win_fast_costs_too_much_life")
                    .with_fact("next_two_payments", i64::from(price))
                    .with_fact("life", i64::from(life)),
            );
        }
    }
    let taken = cards_taken(state, player, source, &collect_chain_effects(&ability));
    let taken = if on('6') { taken } else { 0 }; // TRIAL
    if let Some(refused) = empties_the_library(state, player, taken) {
        return refused;
    }
    if on('8') && // TRIAL
    costs == [CostCategory::TapsSelf] && is_own_main_phase(ctx)
    {
        if attacks_first(state, object) {
            return PolicyVerdict::preference(
                -FOR_NOTHING,
                PolicyReason::new("win_fast_attacks_first"),
            );
        }
        if collect_chain_effects(&ability)
            .into_iter()
            .any(|effect| brings_something(ctx, effect))
        {
            return PolicyVerdict::preference(
                FOR_NOTHING,
                PolicyReason::new("win_fast_costs_only_the_tap"),
            );
        }
    }
    na()
}

/// "You may": what brings something for nothing is accepted.
fn offer_verdict(ctx: &PolicyContext<'_>) -> PolicyVerdict {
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
    let taken = if on('6') { taken } else { 0 }; // TRIAL
    if let Some(refused) = empties_the_library(state, player, taken) {
        return refused;
    }
    let steps: Vec<&Effect> = collect_resolved_abilities(offer)
        .into_iter()
        .map(|step| &step.effect)
        .collect();
    if on('m') && // TRIAL
    steps.iter().any(|effect| brings_something(ctx, effect))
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
fn branch_verdict(ctx: &PolicyContext<'_>, index: usize) -> PolicyVerdict {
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
    let is_mana = on('m') && // TRIAL
        *controller == ctx.ai_player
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

// ---- Mana ----

/// The spells that could be cast now, and the mana for them.
pub(crate) struct CastableHand {
    mana: u32,
    /// With what each of them costs, an X spell all that there is.
    spells: Vec<(ObjectId, u32)>,
    /// Those with an X.
    for_x: Vec<ObjectId>,
}

impl CastableHand {
    fn of(ctx: &PolicyContext<'_>) -> Self {
        let (state, player) = (ctx.state, ctx.ai_player);
        let mana = mana_to_spend(state, player);
        let mut spells: Vec<(ObjectId, u32)> = Vec::new();
        let mut for_x = Vec::new();
        for candidate in &ctx.decision.candidates {
            let GameAction::CastSpell { object_id, .. } = &candidate.action else {
                continue;
            };
            let is_known = spells.iter().any(|(spell, _)| spell == object_id);
            if is_known || !has_a_point(state, player, *object_id) {
                continue;
            }
            let cost = match effective_spell_cost(state, player, *object_id) {
                Some(cost) if cost.has_x() => {
                    for_x.push(*object_id);
                    mana
                }
                Some(cost) => cost.mana_value().min(mana),
                None => continue,
            };
            spells.push((*object_id, cost));
        }
        Self {
            mana,
            spells,
            for_x,
        }
    }

    /// Whether there is a spell besides this one that isn't cast for X.
    fn has_another(&self, spell: ObjectId) -> bool {
        self.spells
            .iter()
            .any(|(other, _)| *other != spell && !self.for_x.contains(other))
    }

    /// The most mana that the spells can use together, `first` being one of them.
    fn most_mana_used(&self, first: Option<ObjectId>) -> u32 {
        const HIGHEST: u32 = u128::BITS - 1;
        let cost_of_first = first
            .and_then(|first| self.spells.iter().find(|(spell, _)| *spell == first))
            .map_or(0, |(_, cost)| *cost);
        // Bit n is set if some of them cost n mana together.
        let sums = self
            .spells
            .iter()
            .filter(|(spell, _)| Some(*spell) != first)
            .fold(1_u128 << cost_of_first.min(HIGHEST), |sums, (_, cost)| {
                sums | sums.checked_shl(*cost).unwrap_or(0)
            });
        let too_much = HIGHEST.saturating_sub(self.mana);
        (sums << too_much)
            .checked_ilog2()
            .map_or(0, |highest| highest - too_much)
    }
}

/// What the bot can still spend this turn.
fn mana_to_spend(state: &GameState, player: PlayerId) -> u32 {
    let floating = state.players[usize::from(player.0)].mana_pool.total() as u32;
    unused_mana(state, player).saturating_add(floating)
}

/// Whether there is a reason to cast the spell at all, whatever it costs.
fn has_a_point(state: &GameState, player: PlayerId, spell: ObjectId) -> bool {
    answer_targets(state, player, spell) != AnswerTargets::Missing
        && state.objects.get(&spell).is_some_and(|object| {
            !object.mana_cost.has_x() || can_cast_from_hand(state, player, spell)
        })
}

/// Whether the creature could only be cast for its evoke cost, which sacrifices it, and it
/// neither brings the bot anything when it enters nor finds anything of an opponent.
fn would_only_be_evoked(ctx: &PolicyContext<'_>, spell: &GameObject) -> bool {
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
/// Floating mana can't wait, and neither can an answer to what an opponent does.
fn waits_for_a_better_moment(state: &GameState, player: PlayerId) -> bool {
    let only_the_own_things = state.stack.iter().all(|entry| entry.controller == player);
    let is_too_early = match state.phase {
        Phase::Upkeep | Phase::Draw => true,
        Phase::PreCombatMain | Phase::PostCombatMain => !state.stack.is_empty(),
        _ => false,
    };
    state.active_player == player
        && only_the_own_things
        && is_too_early
        && !loses_floating_mana(state, player)
}

/// Whether mana in the pool is lost with this step.
fn loses_floating_mana(state: &GameState, player: PlayerId) -> bool {
    let pool = &state.players[usize::from(player.0)].mana_pool;
    ManaType::ALL
        .into_iter()
        .any(|mana| pool.count_color(mana) > 0 && unspent_mana_stays(state, player, mana).is_none())
}

/// Whether the mana of the turn could pay for a card in hand or for the commander.
fn has_a_card_for_the_mana(state: &GameState, player: PlayerId) -> bool {
    let mana = mana_to_spend(state, player);
    let hand = state.players[usize::from(player.0)].hand.iter();
    let commanders = state.command_zone.iter();
    hand.chain(commanders).any(|&card| {
        state.objects.get(&card).is_some_and(|object| {
            let tax = if object.is_commander {
                commander_tax(state, card)
            } else {
                0
            };
            object.owner == player
                && !object.card_types.core_types.contains(&CoreType::Land)
                && (1..=mana).contains(&(object.mana_cost.mana_value() + tax))
                && answer_targets(state, player, card) != AnswerTargets::Missing
        })
    })
}

/// A permanent or spell that leaves its player with more mana in the turns after it.
fn makes_mana(object: &GameObject) -> bool {
    is_ramp_piece_parts(
        &object.card_types.core_types,
        &object.abilities,
        object.static_definitions.as_slice(),
    ) || object.abilities.iter().any(|ability| {
        ability.kind == AbilityKind::Activated && ability_searches_library_for_land(ability)
    }) || object
        .trigger_definitions
        .iter_unchecked()
        .filter_map(|entry| entry.definition.execute.as_deref())
        .any(|execute| chain_has_mana_effect(execute) || ability_searches_library_for_land(execute))
}

/// Puts the moves of an own main phase in order. First comes what costs no mana and changes
/// what the mana can do: the land of the turn, a fetch land, an ability for the tap alone.
/// Then come the spells that the bot wants, and what else costs mana only gets what they
/// leave. `scored` are all moves that the bot allows itself, so one that something forbids
/// holds up nothing.
pub(crate) fn put_in_order(
    state: &GameState,
    player: PlayerId,
    features: &DeckFeatures,
    scored: &mut [(GameAction, f64)],
) {
    let is_own_main_phase = matches!(state.waiting_for, WaitingFor::Priority { .. })
        && state.active_player == player
        && matches!(state.phase, Phase::PreCombatMain | Phase::PostCombatMain)
        && state.stack.is_empty();
    let pass = scored
        .iter()
        .find(|(action, _)| *action == GameAction::PassPriority)
        .map(|(_, score)| *score);
    let Some(pass) = pass.filter(|_| is_own_main_phase) else {
        return;
    };
    let wants = |scored: &[(GameAction, f64)], is_it: &dyn Fn(&GameAction) -> bool| {
        scored
            .iter()
            .any(|(action, score)| *score > pass && is_it(action))
    };
    let costs = |action: &GameAction| {
        effective_activated_ability(state, action)
            .map(|ability| ability.cost_categories())
            .unwrap_or_default()
    };
    let costs_mana = |action: &GameAction| costs(action).contains(&CostCategory::ManaOnly);
    let is_free = |action: &GameAction| {
        matches!(action, GameAction::PlayLand { .. })
            || fetches_an_untapped_land(state, action)
            || costs(action) == [CostCategory::TapsSelf]
    };
    // What a land triggers is better cast before it.
    let is_a_payoff = |action: &GameAction| {
        matches!(action, GameAction::CastSpell { object_id, .. }
        if state.objects.get(object_id).is_some_and(|spell| {
            features.landfall.payoff_names.contains(&spell.name)
        }))
    };
    if on('l') // TRIAL
        && wants(scored, &is_free)
    {
        hold_back(scored, pass, |action| {
            costs_mana(action) || (is_cast_family_action(action) && !is_a_payoff(action))
        });
    }
    if on('3') // TRIAL
        && wants(scored, &is_cast_family_action)
    {
        hold_back(scored, pass, costs_mana);
    }
}

/// Makes the bot rather pass than take one of these moves.
fn hold_back(scored: &mut [(GameAction, f64)], pass: f64, is_held: impl Fn(&GameAction) -> bool) {
    for (action, score) in scored {
        if is_held(action) {
            *score = score.min(pass - WAITS_ITS_TURN);
        }
    }
}

// ---- Free abilities ----

/// Whether the effect brings the bot a card, a token, a permanent, a counter or the like.
fn brings_something(ctx: &PolicyContext<'_>, effect: &Effect) -> bool {
    untargeted_effect_confirms_ai_payoff(ctx, effect)
        || match effect {
            Effect::Proliferate | Effect::Investigate | Effect::Scry { .. } => true,
            Effect::PutCounter { .. } | Effect::PutCounterAll { .. } => {
                effect_polarity(effect) == EffectPolarity::Beneficial
            }
            // From the hand, the library or a graveyard, for the bot itself.
            Effect::ChangeZone {
                destination: Zone::Battlefield,
                enters_under,
                ..
            } => enters_under
                .as_ref()
                .is_none_or(|who| *who == ControllerRef::You),
            _ => false,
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

/// Whether the permanent is a creature that is better used in the coming combat.
fn attacks_first(state: &GameState, object: &GameObject) -> bool {
    state.phase == Phase::PreCombatMain
        && object.card_types.core_types.contains(&CoreType::Creature)
        && object.power(Reader::Outside).unwrap_or(0) >= POWER_TO_ATTACK_WITH
}

// ---- Life as a price ----

/// What the permanent's next two upkeeps would cost if it gets a counter now and another
/// one in the next turn, for a permanent that takes life for each of them. `None` for
/// anything else.
fn life_price_of_feeding(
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

/// The kind and number of counters that `effect` puts on the permanent it comes from.
fn counters_put_on_itself<'a>(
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

fn counts_own_counters(amount: &QuantityExpr, counter: &CounterType) -> bool {
    amount.any_ref(&mut |quantity| {
        matches!(quantity, QuantityRef::CountersOn { scope: ObjectScope::Source, counter_type }
            if counter_type.as_ref().is_none_or(|counted| counted == counter))
    })
}

// ---- The own library ----

/// Refuses what takes so many cards of the own library that fewer than [`CARDS_TO_KEEP`]
/// stay. `None` if it doesn't, also for what takes none.
fn empties_the_library(state: &GameState, player: PlayerId, taken: u32) -> Option<PolicyVerdict> {
    let library = state.players[usize::from(player.0)].library.len();
    let stays = library.saturating_sub(taken as usize);
    (taken > 0 && stays < CARDS_TO_KEEP).then(|| {
        PolicyVerdict::reject(
            PolicyReason::new("win_fast_empties_the_library")
                .with_fact("library", library as i64)
                .with_fact("taken", i64::from(taken)),
        )
    })
}

/// What a spell takes from the own library, on resolving and when it enters.
fn cards_taken_by_spell(ctx: &PolicyContext<'_>, spell: &GameObject) -> u32 {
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

fn cards_taken(state: &GameState, player: PlayerId, source: ObjectId, effects: &[&Effect]) -> u32 {
    if effects.iter().any(|effect| wins(effect)) {
        return 0;
    }
    effects
        .iter()
        .enumerate()
        .filter_map(|(at, effect)| Some((at, own_cards_moved(effect)?)))
        .map(|(at, count)| {
            let added = added_to_the_count(state, player, source, &effects[..at], count);
            resolve_quantity(state, count, player, source) + added
        })
        .fold(0, |total, cards| total + cards.max(0) as u32)
}

/// What the instructions `before` it add to a count: "put a counter on it, then draw a card
/// for each counter on it".
pub(super) fn added_to_the_count(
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
pub(super) fn cards_taken_by(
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
fn own_cards_moved(effect: &Effect) -> Option<&QuantityExpr> {
    match effect {
        Effect::Draw {
            count,
            target: TargetFilter::Controller,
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
