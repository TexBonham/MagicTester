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

use engine::game::casting::effective_spell_cost;
use engine::game::game_object::GameObject;
use engine::game::hand_card::can_cast_from_hand;
use engine::game::mana_sources::unused_mana;
use engine::game::turns::unspent_mana_stays;
use engine::types::ability::{
    AbilityKind, ActivationRestriction, ControllerRef, CostCategory, Effect,
};
use engine::types::actions::GameAction;
use engine::types::card_type::CoreType;
use engine::types::game_state::{GameState, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::ManaType;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

use super::anti_self_harm::untargeted_effect_confirms_ai_payoff;
use super::context::PolicyContext;
use super::effect_classify::{effect_polarity, EffectPolarity};
use super::fetch_land_patience::fetches_an_untapped_land;
use super::registry::{DecisionKind, PolicyId, PolicyReason, PolicyVerdict, TacticalPolicy};
use super::x_cast_gate::activated_x_manacost;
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
/// How far above passing a spell stays at least, whatever its place among the others is.
const STILL_WANTED: f64 = 0.5;
/// How far below passing a move goes that has to wait for another.
const WAITS_ITS_TURN: f64 = 5.0;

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
        if ctx.config.goal != Goal::WinFast {
            return PolicyVerdict::neutral(PolicyReason::new("win_fast_na"));
        }
        match &ctx.candidate.action {
            GameAction::CastSpell { object_id, .. } => cast_verdict(ctx, *object_id),
            GameAction::ActivateAbility { .. } => activation_verdict(ctx),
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
    if answer_targets(state, player, spell) == AnswerTargets::Missing {
        return PolicyVerdict::reject(PolicyReason::new("win_fast_nothing_to_answer"));
    }
    if object.mana_cost.has_x() && !can_cast_from_hand(state, player, spell) {
        return PolicyVerdict::reject(PolicyReason::new("win_fast_x_would_be_zero"));
    }
    if would_only_be_evoked(ctx, object) {
        return PolicyVerdict::reject(PolicyReason::new("win_fast_only_to_be_sacrificed"));
    }
    if waits_for_a_better_moment(state, player)
        && !object.abilities.iter().any(ability_interacts_with_stack)
    {
        return PolicyVerdict::reject(PolicyReason::new("win_fast_wait_for_the_main_phase"));
    }
    PolicyVerdict::neutral(PolicyReason::new("win_fast_na"))
}

fn activation_verdict(ctx: &PolicyContext<'_>) -> PolicyVerdict {
    let (state, player) = (ctx.state, ctx.ai_player);
    let na = || PolicyVerdict::neutral(PolicyReason::new("win_fast_na"));
    let Some(ability) = ctx.effective_activated_ability() else {
        return na();
    };
    let costs = ability.cost_categories();
    if costs.contains(&CostCategory::ManaOnly)
        && waits_for_a_better_moment(state, player)
        && !ability_interacts_with_stack(&ability)
        && !ability
            .activation_restrictions
            .contains(&ActivationRestriction::DuringYourUpkeep)
    {
        return PolicyVerdict::reject(PolicyReason::new("win_fast_wait_for_the_main_phase"));
    }
    na()
}

// ---- Mana ----

/// The spells that the bot wants to cast now, and the mana for them.
struct WantedSpells {
    mana: u32,
    /// With what each of them costs, an X spell all that there is.
    spells: Vec<(ObjectId, u32)>,
    /// Those with an X.
    for_x: Vec<ObjectId>,
}

impl WantedSpells {
    fn of(state: &GameState, player: PlayerId, wanted: impl Iterator<Item = ObjectId>) -> Self {
        let mana = mana_to_spend(state, player);
        let mut spells: Vec<(ObjectId, u32)> = Vec::new();
        let mut for_x = Vec::new();
        for spell in wanted {
            if spells.iter().any(|(known, _)| *known == spell) {
                continue;
            }
            let cost = match effective_spell_cost(state, player, spell) {
                Some(cost) if cost.has_x() => {
                    for_x.push(spell);
                    mana
                }
                Some(cost) => cost.mana_value().min(mana),
                None => continue,
            };
            spells.push((spell, cost));
        }
        Self {
            mana,
            spells,
            for_x,
        }
    }

    /// What a spell's place among them is worth: the ones that use the turn's mana best come
    /// first, X takes the rest, and in the first turns the mana makers come before all.
    fn place_of(&self, state: &GameState, player: PlayerId, spell: ObjectId) -> f64 {
        let wasted = self.most_mana_used(None) - self.most_mana_used(Some(spell));
        let is_early = state.players[usize::from(player.0)].turns_taken <= MANA_MAKER_TURNS;
        let first = if is_early && state.objects.get(&spell).is_some_and(makes_mana) {
            MANA_MAKER_FIRST
        } else {
            0.0
        };
        let last = if self.for_x.contains(&spell) && self.has_another(spell) {
            X_COMES_LAST
        } else {
            0.0
        };
        first - last - WASTED_MANA * f64::from(wasted)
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
    order_the_spells(state, player, pass, scored);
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
    if wants(scored, &is_free) {
        hold_back(scored, pass, |action| {
            costs_mana(action) || (is_cast_family_action(action) && !is_a_payoff(action))
        });
    }
    if wants(scored, &is_cast_family_action) {
        hold_back(scored, pass, costs_mana);
    }
    // What costs X takes all the mana there is.
    let costs_x = |action: &GameAction| {
        effective_activated_ability(state, action)
            .and_then(|ability| {
                ability
                    .cost
                    .as_ref()
                    .map(|cost| activated_x_manacost(cost).is_some())
            })
            .unwrap_or(false)
    };
    if wants(scored, &|action| costs_mana(action) && !costs_x(action)) {
        hold_back(scored, pass, costs_x);
    }
}

/// Puts the spells in order that the bot wants anyway, so that none falls below passing.
fn order_the_spells(
    state: &GameState,
    player: PlayerId,
    pass: f64,
    scored: &mut [(GameAction, f64)],
) {
    let wanted = |(action, score): &(GameAction, f64)| match action {
        GameAction::CastSpell { object_id, .. } if *score > pass => Some(*object_id),
        _ => None,
    };
    let spells = WantedSpells::of(state, player, scored.iter().filter_map(wanted));
    for entry in scored {
        if let Some(spell) = wanted(entry) {
            entry.1 = (entry.1 + spells.place_of(state, player, spell)).max(pass + STILL_WANTED);
        }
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

// ---- What things bring ----

/// Whether the effect brings the bot a card, a token, a permanent, a counter or the like.
fn brings_something(ctx: &PolicyContext<'_>, effect: &Effect) -> bool {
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
            } => enters_under
                .as_ref()
                .is_none_or(|who| *who == ControllerRef::You),
            _ => false,
        }
}
