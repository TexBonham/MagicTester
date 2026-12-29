//! Follows the plan that the player gave for the deck ([`GamePlan`]).
//!
//! At priority [`Agenda`] reads the whole plan once for the decision: what comes next and
//! in which order, and what has to wait. [`keep_to_the_plan`] applies it when all moves are
//! scored: the next step of the plan is taken whatever the bot thinks of it, as long as no
//! policy rejects it, so the plan never makes the bot harm itself. Without a step the bot
//! goes its own way with the moves that don't have to wait, and the pass always stays.
//!
//! The prompts that a plan has a word on are answered here too: the X of a card that
//! waits for a number, a card to return from the graveyard, an ability that costs life,
//! a card to discard. Which cards to take from a search or another choice of cards is
//! [`choose_wanted_cards`], asked by the chooser before its own ranking.
//!
//! Cards go by the name of their front face. A seat without a plan pays for one look at
//! an empty map.

use std::cmp::Ordering;
use std::collections::HashMap;

use engine::ai_support::{AiDecisionContract, CandidateAction};
use engine::game::casting::effective_spell_cost;
use engine::game::engine::apply_as_current_for_simulation;
use engine::game::game_object::GameObject;
use engine::game::mana_abilities::is_mana_ability;
use engine::game::mana_sources::{activatable_mana_options, max_mana_yield};
use engine::game::players;
use engine::game::restrictions::ability_usage_key;
use engine::game::turns::unspent_mana_stays;
use engine::game::{extract_x_mana_cost, max_x_value};
use engine::types::ability::{
    AbilityDefinition, AbilityKind, CostCategory, Effect, TargetFilter, TargetRef,
};
use engine::types::actions::GameAction;
use engine::types::card_type::CoreType;
use engine::types::game_state::{GameState, PayCostKind, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaType;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

use crate::cast_facts::{effective_activated_ability, is_cast_family_action};
use crate::combat_ai::unblocked_attack_beats;
use crate::config::Goal;
use crate::context::AiContext;
use crate::features::DeckFeatures;
use crate::game_plan::{GamePlan, PlanRule, Until, Wanted};
use crate::projection::settle_after;
use crate::search::land_to_play_at_once;
use crate::session::{AiSession, PolicyState};

use super::context::{collect_ability_effects, PolicyContext, PolicySweep};
use super::effect_classify::ability_is_temporary_combat_modifier;
use super::fetch_land_patience::finds_an_untapped_land;
use super::registry::{
    DecisionKind, PolicyId, PolicyReason, PolicyVerdict, TacticalPolicy, CRITICAL_MAX, STRONG_MAX,
};
use super::tutor::score_search_choice_selection;
use super::win_fast::without_altars;
use super::x_value::best_x_to_win_fast;

/// What a step is worth to a bot that searches, where the plan is one opinion among others:
/// the first one the most that a policy can give, each later one less.
const FIRST_STEP: f64 = CRITICAL_MAX;
const STEP_DOWN: f64 = 3.0;
const LAST_STEP: f64 = STRONG_MAX + 0.5;
/// What the plan is against where rejecting it could leave no answer at all.
const ONLY_IF_THERE_IS_NOTHING_ELSE: f64 = -CRITICAL_MAX;

/// So many times a card has to win with other libraries and other dice before it counts as
/// winning. Otherwise a card that wins now and then would be cast after a few turns.
const ATTEMPTS_THAT_AGREE: u64 = 3;

/// In so many own turns a saved card could be paid and the bot had nothing else to cast: then
/// it is cast although its moment hasn't come.
const TURNS_OF_WAITING: usize = 3;

fn step_score(place: usize) -> f64 {
    (FIRST_STEP - STEP_DOWN * place as f64).max(LAST_STEP)
}

/// What a candidate at priority does with one object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Move {
    Play(ObjectId),
    Cast(ObjectId),
    Use {
        source: ObjectId,
        ability: usize,
    },
    /// It leaves the hand without being what it is: foretold, or face down.
    PutAway(ObjectId),
}

impl Move {
    fn of(action: &GameAction) -> Option<Self> {
        match action {
            GameAction::PlayLand { object_id, .. } => Some(Self::Play(*object_id)),
            GameAction::ActivateAbility {
                source_id,
                ability_index,
                ..
            } => Some(Self::Use {
                source: *source_id,
                ability: *ability_index,
            }),
            GameAction::Foretell { object_id, .. } | GameAction::PlayFaceDown { object_id, .. } => {
                Some(Self::PutAway(*object_id))
            }
            action if is_cast_family_action(action) => action.source_object().map(Self::Cast),
            _ => None,
        }
    }

    fn object(self) -> ObjectId {
        match self {
            Self::Play(object)
            | Self::Cast(object)
            | Self::Use { source: object, .. }
            | Self::PutAway(object) => object,
        }
    }
}

/// What the first rule that has a word on a move says about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Word {
    /// Now, by the rule at this place of the plan.
    Now(usize),
    /// It wins the game, so nothing comes before it.
    Wins,
    /// Its moment hasn't come and may never come.
    Saved(usize),
    /// Not before a turn that is sure to come.
    Later,
    /// Never now, for this reason.
    No(&'static str),
    /// With the mana that is left at the end.
    Spare(usize),
}

/// How far the turn has come, for what the plan does with the mana.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Moment {
    MainPhaseBeforeCombat,
    MainPhaseAfterCombat,
    /// Any other, also a main phase in which something waits to resolve.
    Other,
}

/// What the plan says about one decision at priority.
#[derive(Debug)]
pub(crate) struct Agenda {
    moment: Moment,
    /// What comes next, with its place.
    steps: Vec<(Move, usize)>,
    /// The saved cards that can be given up on, in the order of the rules.
    saved: Vec<(usize, Move)>,
    /// The abilities for the spare mana, in the order of the rules.
    spare: Vec<(usize, Move)>,
    /// Everything that has to wait, those two among it.
    waiting: Vec<(Move, &'static str)>,
}

impl Agenda {
    fn of(ctx: &PolicyContext<'_>, plan: &GamePlan) -> Self {
        let position = Position::of(ctx, plan);
        let mut agenda = Self {
            moment: position.moment(),
            steps: Vec::new(),
            saved: Vec::new(),
            spare: Vec::new(),
            waiting: Vec::new(),
        };
        let (mut wins, mut now, mut lands) = (Vec::new(), Vec::new(), Vec::new());
        let mut fetches = Vec::new();
        let mut seen: Vec<Move> = Vec::new();
        for candidate in &ctx.decision.candidates {
            let Some(mv) = Move::of(&candidate.action).filter(|mv| !seen.contains(mv)) else {
                continue;
            };
            seen.push(mv);
            let is_a_land = matches!(mv, Move::Play(_));
            if finds_an_untapped_land(ctx, &candidate.action) {
                fetches.push(mv);
            }
            match position.word_on(ctx, mv, candidate) {
                Some(Word::Wins) => wins.push(mv),
                Some(Word::Now(rule)) => {
                    now.push((rule, mv));
                    lands.extend(is_a_land.then_some(mv));
                }
                Some(Word::Saved(rule)) => {
                    agenda.saved.push((rule, mv));
                    agenda.waiting.push((mv, "game_plan_saved_for_later"));
                }
                Some(Word::Later) => agenda.waiting.push((mv, "game_plan_saved_for_later")),
                Some(Word::Spare(rule)) => {
                    agenda.spare.push((rule, mv));
                    agenda.waiting.push((mv, "game_plan_spare_mana_comes_last"));
                }
                Some(Word::No(reason)) => agenda.waiting.push((mv, reason)),
                None => lands.extend(is_a_land.then_some(mv)),
            }
        }
        for rules in [&mut now, &mut agenda.saved, &mut agenda.spare] {
            rules.sort_by_key(|(rule, mv)| (*rule, mv.object()));
        }

        // The abilities that head the list come before the land: a land that returns to
        // the hand for its ability can then be the land of the turn. But the mana for a
        // card of a higher rule may only be there with the land.
        let (early_lands, mut now): (Vec<_>, Vec<_>) = now
            .into_iter()
            .partition(|(_, mv)| matches!(mv, Move::Play(_)));
        let after_the_land = now
            .iter()
            .position(|(rule, mv)| {
                matches!(mv, Move::Cast(_)) || position.a_card_is_due_before(*rule)
            })
            .map_or_else(Vec::new, |first| now.split_off(first));
        let mut order: Vec<Vec<Move>> = vec![wins];
        order.extend(card_by_card(now));
        order.extend(card_by_card(early_lands));
        let without_a_plan = !lands.is_empty() && plays_the_land_anyway(ctx);
        let the_others_count = without_a_plan || !after_the_land.is_empty();
        order.extend(position.lands_in_order(lands, the_others_count));
        // One that lies there to be fetched is a land too.
        if !after_the_land.is_empty() {
            order.push(fetches);
        }
        order.extend(card_by_card(after_the_land));
        for (place, step) in order.iter().filter(|step| !step.is_empty()).enumerate() {
            for mv in step {
                if agenda.place_of(*mv).is_none() {
                    agenda.steps.push((*mv, place));
                }
            }
        }
        agenda
    }

    fn place_of(&self, mv: Move) -> Option<usize> {
        self.steps
            .iter()
            .find_map(|(step, place)| (*step == mv).then_some(*place))
    }

    /// The place of a move among the steps that come next, 0 for the first.
    pub(crate) fn place(&self, action: &GameAction) -> Option<usize> {
        self.place_of(Move::of(action)?)
    }

    fn why_it_waits(&self, action: &GameAction) -> Option<&'static str> {
        let mv = Move::of(action)?;
        self.waiting
            .iter()
            .find_map(|(held, reason)| (*held == mv).then_some(*reason))
    }

    /// What a bot that weighs its moves against each other makes of the agenda. For one that
    /// takes the best at once [`keep_to_the_plan`] settles what waits, and only there it can
    /// be told whether anything else is left to do.
    fn verdict(&self, ctx: &PolicyContext<'_>) -> Option<PolicyVerdict> {
        let action = &ctx.candidate.action;
        if let Some(place) = self.place(action) {
            return Some(PolicyVerdict::critical(
                step_score(place),
                PolicyReason::new("game_plan_next_step"),
            ));
        }
        let reason = PolicyReason::new(self.why_it_waits(action)?);
        Some(if ctx.config.search.enabled {
            PolicyVerdict::reject(reason)
        } else {
            PolicyVerdict::neutral(reason)
        })
    }

    /// The saved cards to give up on in this turn, in the order of the rules. To be asked when
    /// nothing else in hand is worth casting: the turn then counts for each saved card, unless
    /// the bot has cast a spell in it.
    fn given_up(&self, position: &Position<'_>, session: &AiSession) -> Vec<(usize, Move)> {
        let turn = position.own_turns();
        let has_cast = position
            .state
            .spells_cast_this_turn_by_player
            .get(&position.player)
            .is_some_and(|spells| !spells.is_empty());
        if has_cast {
            // It may have counted before the spell could be cast.
            with_notes(session, |notes| notes.did_not_wait(position.player, turn));
            return Vec::new();
        }
        let waited = |mv: Move| {
            with_notes(session, |notes| {
                notes.waited(position.player, mv.object(), turn)
            })
        };
        self.saved
            .iter()
            .copied()
            .filter(|(_, mv)| waited(*mv).is_some_and(|turns| turns >= TURNS_OF_WAITING))
            .collect()
    }
}

/// Whether the plan has settled what comes next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlanSays {
    ThisNext,
    /// Everything that is left can be ranked as if there were no plan.
    NothingNow,
}

/// Refuses all `scored` moves but what the plan wants next. If that is nothing, refuses only
/// what has to wait. `scored` is what the bot thinks of its moves, so a move that another
/// policy or a guard refuses holds nothing up, and "worth it" means what it means for the bot:
/// better than passing.
///
/// A refused move stays in the list. So the bot draws once for each decision with a plan as
/// without one, and two runs of a deck with and without its plan differ by the plan alone.
pub(crate) fn keep_to_the_plan(
    state: &GameState,
    player: PlayerId,
    session: &AiSession,
    agenda: Option<&Agenda>,
    scored: &mut [(GameAction, f64)],
) -> PlanSays {
    let (Some(plan), Some(agenda)) = (session.game_plan(player), agenda) else {
        return PlanSays::NothingNow;
    };
    let possible: Vec<(&GameAction, f64)> = scored
        .iter()
        .filter(|(_, score)| score.is_finite())
        .map(|(action, score)| (action, *score))
        .collect();
    let next = possible
        .iter()
        .filter_map(|(action, _)| agenda.place(action))
        .min();
    if let Some(next) = next {
        refuse_all_but(scored, |action| agenda.place(action) == Some(next));
        return PlanSays::ThisNext;
    }

    let pass = possible
        .iter()
        .find(|(action, _)| **action == GameAction::PassPriority)
        .map_or(f64::NEG_INFINITY, |(_, score)| *score);
    let something_is_worth_it = possible.iter().any(|(action, score)| {
        *score > pass
            && matches!(Move::of(action), Some(Move::Play(_) | Move::Cast(_)))
            && agenda.why_it_waits(action).is_none()
    });
    let action_for = |mv: Move| {
        let mut actions = possible.iter().map(|(action, _)| *action);
        actions.find(|action| Move::of(action) == Some(mv))
    };
    let position = Position {
        state,
        player,
        plan,
    };
    let is_quiet = agenda.moment != Moment::Other && !something_is_worth_it;
    let given_up = if is_quiet {
        agenda.given_up(&position, session)
    } else {
        Vec::new()
    };
    // Before combat, creatures that make mana may still want to attack.
    let spare = if is_quiet && agenda.moment == Moment::MainPhaseAfterCombat {
        agenda.spare.as_slice()
    } else {
        &[]
    };
    let last_resort = given_up
        .iter()
        .map(|(_, mv)| *mv)
        .find(|mv| action_for(*mv).is_some())
        .or_else(|| {
            spare
                .iter()
                .map(|(_, mv)| *mv)
                .find(|mv| action_for(*mv).is_some_and(|action| position.spares_what_stays(action)))
        });
    match last_resort {
        Some(chosen) => {
            // Which of several abilities of the card to use is left to the other policies.
            let is_the_card = |action: &GameAction| {
                Move::of(action).is_some_and(|mv| {
                    mv.object() == chosen.object()
                        && agenda
                            .saved
                            .iter()
                            .chain(&agenda.spare)
                            .any(|(_, held)| *held == mv)
                })
            };
            refuse_all_but(scored, is_the_card);
            PlanSays::ThisNext
        }
        None => {
            // The pass goes on too. Should it be missing, the bot still needs a move.
            let goes_on = |action: &GameAction| agenda.why_it_waits(action).is_none();
            if possible.iter().any(|(action, _)| goes_on(action)) {
                refuse_all_but(scored, goes_on);
            }
            PlanSays::NothingNow
        }
    }
}

fn refuse_all_but(scored: &mut [(GameAction, f64)], stays: impl Fn(&GameAction) -> bool) {
    for (action, score) in scored {
        if !stays(action) {
            *score = f64::NEG_INFINITY;
        }
    }
}

/// Whether the bot without a plan would play the only land without a look at the rest.
fn plays_the_land_anyway(ctx: &PolicyContext<'_>) -> bool {
    let actions = ctx.decision.candidates.iter();
    let lands: Vec<GameAction> = actions
        .map(|candidate| &candidate.action)
        .filter(|action| matches!(action, GameAction::PlayLand { .. }))
        .cloned()
        .collect();
    land_to_play_at_once(ctx.state, ctx.ai_player, ctx.config.goal, &lands).is_some()
}

/// One step for each card, in the order of the rules. Which of several abilities of a card
/// to use, or in which way to cast it, is left to the other policies.
fn card_by_card(due: impl IntoIterator<Item = (usize, Move)>) -> Vec<Vec<Move>> {
    let mut steps: Vec<Vec<Move>> = Vec::new();
    let mut last = None;
    for (rule, mv) in due {
        let this = Some((rule, mv.object()));
        match steps.last_mut() {
            Some(step) if last == this => step.push(mv),
            _ => steps.push(vec![mv]),
        }
        last = this;
    }
    steps
}

/// The plan and the position it is read against.
struct Position<'a> {
    state: &'a GameState,
    player: PlayerId,
    plan: &'a GamePlan,
}

impl<'a> Position<'a> {
    fn of(ctx: &PolicyContext<'a>, plan: &'a GamePlan) -> Self {
        Self {
            state: ctx.state,
            player: ctx.ai_player,
            plan,
        }
    }

    fn rules(&self) -> impl Iterator<Item = (usize, &'a PlanRule)> {
        self.plan.rules.iter().enumerate()
    }

    fn is_own_turn(&self) -> bool {
        self.state.active_player == self.player
    }

    fn moment(&self) -> Moment {
        match self.state.phase {
            _ if !self.is_own_turn() || !self.state.stack.is_empty() => Moment::Other,
            Phase::PreCombatMain => Moment::MainPhaseBeforeCombat,
            Phase::PostCombatMain => Moment::MainPhaseAfterCombat,
            _ => Moment::Other,
        }
    }

    fn is_own_main_phase(&self) -> bool {
        self.moment() != Moment::Other
    }

    /// The bot's turns so far, this one included if it is one.
    fn own_turns(&self) -> u32 {
        self.state.players[usize::from(self.player.0)].turns_taken
    }

    /// Whether a rule above the one at this place names a card to cast that the bot has in
    /// hand or in the command zone, castable or not.
    fn a_card_is_due_before(&self, rule: usize) -> bool {
        let hand = self.state.players[usize::from(self.player.0)].hand.iter();
        let mut at_hand = hand
            .chain(self.state.command_zone.iter())
            .filter_map(|id| self.state.objects.get(id))
            .filter(|object| object.owner == self.player && !is_a_land(object));
        at_hand.any(|object| {
            self.plan.rules[..rule].iter().any(|rule| match rule {
                PlanRule::PlayEarly { card } | PlanRule::SaveUntil { card, .. } => {
                    card == goes_by(object)
                }
                PlanRule::FindFirst { .. }
                | PlanRule::UseEveryTurn { .. }
                | PlanRule::SpareMana { .. }
                | PlanRule::StopAtLife { .. } => false,
            })
        })
    }

    /// What the first rule with a word on `mv` says.
    fn word_on(
        &self,
        ctx: &PolicyContext<'_>,
        mv: Move,
        candidate: &CandidateAction,
    ) -> Option<Word> {
        let object = self.state.objects.get(&mv.object())?;
        let name = goes_by(object);
        self.rules()
            .filter(|(_, rule)| names_the_card(rule, name))
            .find_map(|(place, rule)| match (rule, mv) {
                // The rule means the spell, not the land on its back.
                (PlanRule::PlayEarly { .. } | PlanRule::SaveUntil { .. }, Move::Play(_))
                    if !is_a_land(object) =>
                {
                    Some(Word::No("game_plan_wanted_for_its_front"))
                }
                (PlanRule::PlayEarly { .. }, Move::Play(_) | Move::Cast(_)) => {
                    self.is_own_main_phase().then_some(Word::Now(place))
                }
                (PlanRule::SaveUntil { until, .. }, Move::Play(_) | Move::Cast(_)) => {
                    match (until, self.has_come(ctx, until, object, mv, candidate)) {
                        (Until::ItWins, true) => Some(Word::Wins),
                        (_, true) => self.is_own_main_phase().then_some(Word::Now(place)),
                        (Until::Turn { .. }, false) => Some(Word::Later),
                        (
                            Until::ItWins | Until::XIsAtLeast { .. } | Until::Creatures { .. },
                            false,
                        ) => Some(Word::Saved(place)),
                    }
                }
                // Neither cycled nor put away.
                (PlanRule::SaveUntil { .. }, Move::Use { .. }) if object.zone == Zone::Hand => {
                    Some(Word::No("game_plan_stays_in_hand"))
                }
                (PlanRule::SaveUntil { .. }, Move::PutAway(_)) => {
                    Some(Word::No("game_plan_stays_in_hand"))
                }
                (PlanRule::UseEveryTurn { .. }, Move::Use { source, ability }) => {
                    let definition = self.definition(&candidate.action)?;
                    let is_due = self.is_own_main_phase()
                        && object.zone != Zone::Hand
                        && is_meant_by_use(object, &definition)
                        && !self.was_used_this_turn(source, ability)
                        && self.has_mana_for_x(&definition);
                    is_due.then_some(Word::Now(place))
                }
                (PlanRule::SpareMana { .. }, Move::Use { .. }) => {
                    let definition = self.definition(&candidate.action)?;
                    // A bonus until end of turn is of no use after combat. The bot has its
                    // own eye for the moment of those.
                    let gets_the_mana = self.is_own_turn()
                        && object.zone != Zone::Hand
                        && costs_mana(&definition)
                        && !ability_is_temporary_combat_modifier(&definition)
                        && self.has_mana_for_x(&definition);
                    gets_the_mana.then_some(Word::Spare(place))
                }
                (PlanRule::StopAtLife { life, .. }, Move::Use { .. }) => self
                    .is_at_life(*life)
                    .then_some(Word::No("game_plan_life_is_low")),
                (
                    PlanRule::FindFirst { .. }
                    | PlanRule::PlayEarly { .. }
                    | PlanRule::SaveUntil { .. }
                    | PlanRule::UseEveryTurn { .. }
                    | PlanRule::SpareMana { .. }
                    | PlanRule::StopAtLife { .. },
                    _,
                ) => None,
            })
    }

    fn definition(&self, action: &GameAction) -> Option<AbilityDefinition> {
        effective_activated_ability(self.state, action)
    }

    /// Whether an ability that is paid with X would get more than nothing.
    fn has_mana_for_x(&self, ability: &AbilityDefinition) -> bool {
        ability
            .cost
            .as_ref()
            .and_then(extract_x_mana_cost)
            .is_none_or(|(cost, _)| max_x_value(self.state, self.player, &cost, None) > 0)
    }

    /// Whether the bot can do this and pay for it with mana that would go away. Mana that an
    /// effect keeps in the pool when the steps end isn't spare. Asked on a copy of the game,
    /// because which mana pays is the engine's choice: if that takes some that stays, the
    /// ability waits. What costs X is asked for the least that does something.
    fn spares_what_stays(&self, action: &GameAction) -> bool {
        let kept: Vec<ManaType> = ManaType::ALL
            .into_iter()
            .filter(|mana| unspent_mana_stays(self.state, self.player, *mana).is_some())
            .collect();
        if kept.is_empty() {
            return true;
        }
        let mut after = self.state.clone();
        if apply_as_current_for_simulation(&mut after, action.clone()).is_err() {
            return false;
        }
        if let WaitingFor::ChooseXValue { min, .. } = after.waiting_for {
            let least = GameAction::ChooseX { value: min.max(1) };
            if apply_as_current_for_simulation(&mut after, least).is_err() {
                return false;
            }
        }
        // Another question comes before the payment: it can't be told yet.
        matches!(after.waiting_for, WaitingFor::Priority { .. })
            && mana_that_stays(&after, self.player, &kept)
                >= mana_that_stays(self.state, self.player, &kept)
    }

    fn was_used_this_turn(&self, source: ObjectId, ability: usize) -> bool {
        ability_usage_key(self.state, source, ability)
            .and_then(|key| self.state.activated_abilities_this_turn.get(&key).copied())
            .is_some_and(|times| times > 0)
    }

    fn is_at_life(&self, life: u32) -> bool {
        i64::from(self.state.players[usize::from(self.player.0)].life) <= i64::from(life)
    }

    /// Whether the moment for a saved card has come.
    fn has_come(
        &self,
        ctx: &PolicyContext<'_>,
        until: &Until,
        card: &GameObject,
        mv: Move,
        candidate: &CandidateAction,
    ) -> bool {
        match until {
            // Only the decision that is really taken is worth playing the card out.
            Until::ItWins => ctx.at_root() && self.wins_with(ctx, mv, &candidate.action),
            Until::XIsAtLeast { x } => self.greatest_x(card, ctx.config.goal) >= *x,
            Until::Creatures { count } => {
                let creatures = self
                    .state
                    .battlefield
                    .iter()
                    .filter_map(|id| self.state.objects.get(id))
                    .filter(|object| {
                        object.controller == self.player
                            && object.is_phased_in_permanent()
                            && object.card_types.core_types.contains(&CoreType::Creature)
                    })
                    .count();
                creatures as u64 >= u64::from(*count)
            }
            Until::Turn { turn } => self.own_turns() >= *turn,
        }
    }

    /// Without the mana that the bot will not pay with when it chooses X.
    fn greatest_x(&self, card: &GameObject, goal: Goal) -> u32 {
        let cost = effective_spell_cost(self.state, self.player, card.id)
            .unwrap_or_else(|| card.mana_cost.clone());
        let without_altars = match goal {
            Goal::WinFast => without_altars(self.state, self.player),
            Goal::BeatOpponents => None,
        };
        let state = without_altars.as_ref().unwrap_or(self.state);
        max_x_value(state, self.player, &cost, Some(card.id))
    }

    /// Whether an opponent loses this turn if the card is played now. Asked once in a
    /// position, because it plays the card out on a copy of the game.
    fn wins_with(&self, ctx: &PolicyContext<'_>, mv: Move, action: &GameAction) -> bool {
        let asked_at = crate::planner::cached_position_hash(self.state);
        let session = &ctx.context.session;
        if let Some(answer) = with_notes(session, |notes| notes.answer(asked_at, mv)).flatten() {
            return answer;
        }
        let answer = players::opponents(self.state, self.player)
            .into_iter()
            .any(|opponent| {
                (0..ATTEMPTS_THAT_AGREE).all(|attempt| {
                    settle_after(self.state, self.player, opponent, action, attempt)
                        .is_some_and(|after| self.has_beaten(opponent, &after))
                })
            });
        with_notes(session, |notes| {
            notes.keep(asked_at, mv, answer);
            if answer {
                notes.winner = Some((self.state.turn_number, mv.object()));
            }
        });
        answer
    }

    /// Whether `opponent` has lost in `after`, or loses to the attack that is still to
    /// come in this turn.
    fn has_beaten(&self, opponent: PlayerId, after: &GameState) -> bool {
        if let WaitingFor::GameOver { winner } = &after.waiting_for {
            return *winner == Some(self.player);
        }
        if after.players[usize::from(self.player.0)].is_eliminated {
            return false;
        }
        after.players[usize::from(opponent.0)].is_eliminated
            || (self.is_own_turn()
                && matches!(
                    self.state.phase,
                    Phase::Upkeep | Phase::Draw | Phase::PreCombatMain | Phase::BeginCombat
                )
                && unblocked_attack_beats(after, self.player, opponent))
    }

    /// The lands that can be played, the wanted ones first. The others only count when a
    /// card waits to be cast after the land, or when the bot would play the only one before
    /// it looks at anything else. A spell with a land on its back is wanted for the spell.
    fn lands_in_order(&self, lands: Vec<Move>, the_others_count: bool) -> Vec<Vec<Move>> {
        let ids: Vec<ObjectId> = lands
            .iter()
            .map(|mv| mv.object())
            .filter(|id| self.state.objects.get(id).is_some_and(is_a_land))
            .collect();
        let mut wanted: Vec<(usize, ObjectId)> = self
            .wanted_places(&ids)
            .into_iter()
            .zip(ids)
            .filter_map(|(place, land)| Some((place?, land)))
            .collect();
        wanted.sort_by_key(|(place, _)| *place);
        let mut order: Vec<Vec<Move>> = wanted
            .into_iter()
            .map(|(_, land)| vec![Move::Play(land)])
            .collect();
        if the_others_count {
            order.push(lands);
        }
        order
    }

    /// For each of `cards`, how early the plan wants it; `None` if it doesn't. A card is
    /// wanted while the bot neither controls one of that name nor has one in hand; for a
    /// card that is in the hand itself, only what is in play counts. Of several with one
    /// name the first is wanted.
    fn wanted_places(&self, cards: &[ObjectId]) -> Vec<Option<usize>> {
        let wanted: Vec<&Wanted> = self
            .plan
            .rules
            .iter()
            .filter_map(|rule| match rule {
                PlanRule::FindFirst { wanted } => Some(wanted),
                PlanRule::PlayEarly { .. }
                | PlanRule::SaveUntil { .. }
                | PlanRule::UseEveryTurn { .. }
                | PlanRule::SpareMana { .. }
                | PlanRule::StopAtLife { .. } => None,
            })
            .flatten()
            .collect();
        if wanted.is_empty() {
            return vec![None; cards.len()];
        }
        let names_of = |ids: &mut dyn Iterator<Item = &ObjectId>| -> Vec<&str> {
            ids.filter_map(|id| self.state.objects.get(id))
                .filter(|object| object.controller == self.player)
                .map(goes_by)
                .collect()
        };
        let in_play = names_of(&mut self.state.battlefield.iter());
        let in_hand = names_of(
            &mut self.state.players[usize::from(self.player.0)]
                .hand
                .iter()
                .filter(|id| !cards.contains(id)),
        );
        let mut taken: Vec<&str> = Vec::new();
        cards
            .iter()
            .map(|id| {
                let card = self.state.objects.get(id)?;
                let name = goes_by(card);
                let is_there = in_play.contains(&name)
                    || (card.zone != Zone::Hand && in_hand.contains(&name))
                    || taken.contains(&name);
                if is_there {
                    return None;
                }
                let place = wanted.iter().position(|wanted| match wanted {
                    Wanted::Card { name: wanted } => wanted == name,
                    Wanted::NewOfType { subtype } => {
                        card.card_types.subtypes.iter().any(|own| own == subtype)
                    }
                })?;
                taken.push(name);
                Some(place)
            })
            .collect()
    }

    /// The places of the wanted cards among `cards`, best first.
    fn worth(&self, cards: &[ObjectId]) -> Vec<usize> {
        let mut places: Vec<usize> = self.wanted_places(cards).into_iter().flatten().collect();
        places.sort_unstable();
        places
    }
}

/// How much mana of these types there is: in the pool, and what the untapped sources of them
/// can still add.
fn mana_that_stays(state: &GameState, player: PlayerId, kept: &[ManaType]) -> u32 {
    let pool = &state.players[usize::from(player.0)].mana_pool;
    let floating: usize = kept.iter().map(|mana| pool.count_color(*mana)).sum();
    let makes_it = |source: &ObjectId| {
        activatable_mana_options(state, *source, player)
            .iter()
            .any(|option| kept.contains(&option.mana_type))
    };
    let to_come = state
        .battlefield
        .iter()
        .filter(|source| makes_it(source))
        .map(|source| max_mana_yield(state, *source, player))
        .sum::<u32>();
    floating as u32 + to_come
}

/// The better of two sets of wanted cards is `Less`: the one whose first card the plan
/// wants more, and of two alike the one that goes on.
fn compare_worth(left: &[usize], right: &[usize]) -> Ordering {
    left.iter()
        .zip(right)
        .map(|(left, right)| left.cmp(right))
        .find(|order| order.is_ne())
        .unwrap_or_else(|| right.len().cmp(&left.len()))
}

/// The name of the face that the card has in every other zone: the front one. A copy goes
/// by the name it has copied.
fn goes_by(object: &GameObject) -> &str {
    let shows_the_back = object.transformed != object.modal_back_face;
    match &object.back_face {
        Some(front) if shows_the_back || object.face_down => &front.name,
        _ => &object.name,
    }
}

/// Of a card in hand: whether its front is a land.
fn is_a_land(card: &GameObject) -> bool {
    card.card_types.core_types.contains(&CoreType::Land)
}

fn names_the_card(rule: &PlanRule, name: &str) -> bool {
    match rule {
        PlanRule::FindFirst { .. } => false,
        PlanRule::PlayEarly { card }
        | PlanRule::SaveUntil { card, .. }
        | PlanRule::UseEveryTurn { card }
        | PlanRule::SpareMana { card }
        | PlanRule::StopAtLife { card, .. } => card == name,
    }
}

fn costs_mana(ability: &AbilityDefinition) -> bool {
    ability.cost_categories().contains(&CostCategory::ManaOnly)
}

/// Which ability "use it each turn" means: those that cost mana, or any that isn't for
/// mana when the card has none of that kind.
fn is_meant_by_use(object: &GameObject, ability: &AbilityDefinition) -> bool {
    let counts = |ability: &AbilityDefinition| {
        ability.kind == AbilityKind::Activated && !is_mana_ability(ability)
    };
    counts(ability)
        && (costs_mana(ability)
            || !object
                .abilities
                .iter()
                .any(|other| counts(other) && costs_mana(other)))
}

/// What the bot remembers from one decision to the next while it follows a plan.
#[derive(Debug, Clone, Default)]
pub struct PlanNotes {
    /// The own turns in which a saved card could be paid and nothing else was worth casting.
    waiting: HashMap<(PlayerId, ObjectId), Vec<u32>>,
    /// The position in which it was last asked what wins, and the answers there.
    asked_at: Option<u64>,
    answers: HashMap<Move, bool>,
    /// The card that was last found to win, and the turn in which it was.
    winner: Option<(u32, ObjectId)>,
}

impl PlanNotes {
    fn answer(&self, position: u64, mv: Move) -> Option<bool> {
        (self.asked_at == Some(position))
            .then(|| self.answers.get(&mv).copied())
            .flatten()
    }

    fn keep(&mut self, position: u64, mv: Move, answer: bool) {
        if self.asked_at != Some(position) {
            self.asked_at = Some(position);
            self.answers.clear();
        }
        self.answers.insert(mv, answer);
    }

    /// The player had something else to cast in this turn.
    fn did_not_wait(&mut self, player: PlayerId, turn: u32) {
        for ((waiting, _), turns) in &mut self.waiting {
            if *waiting == player {
                turns.retain(|waited| *waited != turn);
            }
        }
    }

    /// In how many own turns the card has waited, this one included.
    fn waited(&mut self, player: PlayerId, card: ObjectId, turn: u32) -> usize {
        let turns = self.waiting.entry((player, card)).or_default();
        if turns.last() != Some(&turn) {
            turns.push(turn);
        }
        turns.len()
    }
}

fn with_notes<T>(session: &AiSession, note: impl FnOnce(&mut PlanNotes) -> T) -> Option<T> {
    let mut memory = session.memory.write().ok()?;
    let kept = memory
        .by_policy
        .entry(PolicyId::GamePlan)
        .or_insert_with(|| PolicyState::GamePlan(PlanNotes::default()));
    match kept {
        PolicyState::GamePlan(notes) => Some(note(notes)),
        PolicyState::None | PolicyState::LandfallTiming { .. } => None,
    }
}

/// Whether the plan has found in this turn that `card` wins the game.
pub(super) fn wins_by_the_plan(ctx: &PolicyContext<'_>, card: ObjectId) -> bool {
    let session = &ctx.context.session;
    session.game_plan(ctx.ai_player).is_some()
        && with_notes(session, |notes| {
            notes.winner == Some((ctx.state.turn_number, card))
        }) == Some(true)
}

/// Whether the plan has the mana for this move of the bot: as a step of its own, or as what is
/// left at the end.
pub(super) fn has_mana_by_the_plan(ctx: &PolicyContext<'_>) -> bool {
    let (Some(plan), Some(mv)) = (
        ctx.context.session.game_plan(ctx.ai_player),
        Move::of(&ctx.candidate.action),
    ) else {
        return false;
    };
    let word = Position::of(ctx, plan).word_on(ctx, mv, ctx.candidate);
    matches!(word, Some(Word::Now(_) | Word::Spare(_)))
}

/// Whether the plan says at what life the bot stops using `card`.
pub(super) fn has_a_life_limit(ctx: &PolicyContext<'_>, card: ObjectId) -> bool {
    let (Some(plan), Some(object)) = (
        ctx.context.session.game_plan(ctx.ai_player),
        ctx.state.objects.get(&card),
    ) else {
        return false;
    };
    plan.rules
        .iter()
        .any(|rule| matches!(rule, PlanRule::StopAtLife { card, .. } if card == goes_by(object)))
}

pub struct GamePlanPolicy;

impl TacticalPolicy for GamePlanPolicy {
    fn id(&self) -> PolicyId {
        PolicyId::GamePlan
    }

    fn decision_kinds(&self) -> &'static [DecisionKind] {
        &[
            DecisionKind::PlayLand,
            DecisionKind::CastSpell,
            DecisionKind::ActivateAbility,
            DecisionKind::SelectTarget,
            DecisionKind::ChooseX,
        ]
    }

    fn activation(
        &self,
        _features: &DeckFeatures,
        _state: &GameState,
        _player: PlayerId,
    ) -> Option<f32> {
        // A plan holds in every phase of the game.
        // activation-constant: the verdict of a seat without a plan is a look at an empty map.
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
        ctx.context
            .session
            .game_plan(ctx.ai_player)
            .and_then(|plan| verdict_by(plan, ctx, sweep))
            .unwrap_or_else(|| PolicyVerdict::neutral(PolicyReason::new("game_plan_na")))
    }
}

fn verdict_by(
    plan: &GamePlan,
    ctx: &PolicyContext<'_>,
    sweep: &mut PolicySweep<'_>,
) -> Option<PolicyVerdict> {
    let position = Position::of(ctx, plan);
    match &ctx.decision.waiting_for {
        WaitingFor::Priority { player } if *player == ctx.ai_player => sweep
            .agenda
            .get_or_insert_with(|| Agenda::of(ctx, plan))
            .verdict(ctx),
        WaitingFor::ChooseXValue {
            max, pending_cast, ..
        } => {
            let GameAction::ChooseX { value } = &ctx.candidate.action else {
                return None;
            };
            let name = goes_by(ctx.state.objects.get(&pending_cast.object_id)?);
            let is_cast = pending_cast.activation_ability_index.is_none();
            let mut is_spare = false;
            let least = position
                .rules()
                .filter(|(_, rule)| names_the_card(rule, name))
                .find_map(|(_, rule)| match rule {
                    PlanRule::SaveUntil { until, .. } if is_cast => Some(match until {
                        Until::XIsAtLeast { x } => *x,
                        Until::ItWins | Until::Creatures { .. } | Until::Turn { .. } => 0,
                    }),
                    PlanRule::SpareMana { .. } if !is_cast => {
                        is_spare = true;
                        Some(0)
                    }
                    _ => None,
                })?;
            let best = match ctx.config.goal {
                Goal::WinFast if !wins_by_the_plan(ctx, pending_cast.object_id) => {
                    best_x_to_win_fast(ctx, &pending_cast.ability, *max)
                }
                Goal::WinFast | Goal::BeatOpponents => *max,
            };
            let best = if is_spare {
                (1..=best)
                    .rev()
                    .find(|x| position.spares_what_stays(&GameAction::ChooseX { value: *x }))
                    .unwrap_or(best)
            } else {
                best
            };
            if *value == best {
                // The moment was measured with it, and spare mana is all that is left.
                Some(PolicyVerdict::critical(
                    step_score(1),
                    PolicyReason::new("game_plan_greatest_x"),
                ))
            } else {
                (*value < least).then(|| {
                    PolicyVerdict::critical(
                        ONLY_IF_THERE_IS_NOTHING_ELSE,
                        PolicyReason::new("game_plan_x_too_small"),
                    )
                })
            }
        }
        WaitingFor::TargetSelection { .. }
        | WaitingFor::TriggerTargetSelection { .. }
        | WaitingFor::MultiTargetSelection { .. } => position.returning(ctx),
        WaitingFor::OptionalEffectChoice {
            player, source_id, ..
        } if *player == ctx.ai_player => {
            let accepts = matches!(
                ctx.candidate.action,
                GameAction::DecideOptionalEffect { accept: true }
            );
            let name = goes_by(ctx.state.objects.get(source_id)?);
            let stops = position.rules().any(|(_, rule)| {
                matches!(rule, PlanRule::StopAtLife { card, life }
                    if card == name && position.is_at_life(*life))
            });
            (accepts && stops)
                .then(|| PolicyVerdict::reject(PolicyReason::new("game_plan_life_is_low")))
        }
        WaitingFor::DiscardChoice { player, .. }
        | WaitingFor::PayCost {
            player,
            kind: PayCostKind::Discard,
            ..
        } if *player == ctx.ai_player => {
            let GameAction::SelectCards { cards } = &ctx.candidate.action else {
                return None;
            };
            let kept = cards
                .iter()
                .filter(|card| position.stays_in_hand(**card))
                .count();
            (kept > 0).then(|| {
                PolicyVerdict::critical(
                    ONLY_IF_THERE_IS_NOTHING_ELSE,
                    PolicyReason::new("game_plan_keeps_it"),
                )
            })
        }
        _ => None,
    }
}

impl Position<'_> {
    /// Of the cards in the own graveyard that can be returned, the most wanted one.
    fn returning(&self, ctx: &PolicyContext<'_>) -> Option<PolicyVerdict> {
        let targets = |action: &GameAction| -> Vec<ObjectId> {
            let targets: &[TargetRef] = match action {
                GameAction::ChooseTarget {
                    target: Some(target),
                } => std::slice::from_ref(target),
                GameAction::SelectTargets { targets } => targets,
                _ => &[],
            };
            targets
                .iter()
                .filter_map(|target| match target {
                    TargetRef::Object(id) => Some(*id),
                    TargetRef::Player(_) => None,
                })
                .filter(|id| {
                    self.state.objects.get(id).is_some_and(|object| {
                        object.zone == Zone::Graveyard && object.owner == self.player
                    })
                })
                .collect()
        };
        let own = targets(&ctx.candidate.action);
        if own.is_empty() || !ctx.effects().into_iter().any(brings_a_card) {
            return None;
        }
        let worth = self.worth(&own);
        if worth.is_empty() {
            return None;
        }
        let better = ctx
            .decision
            .candidates
            .iter()
            .filter(|other| compare_worth(&self.worth(&targets(&other.action)), &worth).is_lt())
            .count();
        Some(PolicyVerdict::critical(
            step_score(better),
            PolicyReason::new("game_plan_wanted_from_graveyard"),
        ))
    }

    /// Whether the plan saves the card for later.
    fn stays_in_hand(&self, card: ObjectId) -> bool {
        self.state.objects.get(&card).is_some_and(|object| {
            self.plan.rules.iter().any(
                |rule| matches!(rule, PlanRule::SaveUntil { card, .. } if card == goes_by(object)),
            )
        })
    }
}

/// Puts a card where the bot can use it.
fn brings_a_card(effect: &Effect) -> bool {
    matches!(
        effect,
        Effect::ChangeZone {
            destination: Zone::Hand | Zone::Battlefield,
            ..
        }
    )
}

/// The answer to a search or another choice of cards that brings what the plan wants most;
/// `None` where the plan wants nothing of what can be taken. What else comes with it is
/// chosen as always.
pub(crate) fn choose_wanted_cards(
    state: &GameState,
    player: PlayerId,
    contract: &AiDecisionContract,
    session: &AiSession,
) -> Option<GameAction> {
    let plan = session.game_plan(player)?;
    let offered = cards_to_take(state, player)?;
    let position = Position {
        state,
        player,
        plan,
    };
    let mut wanted: Vec<(usize, ObjectId)> = position
        .wanted_places(offered)
        .into_iter()
        .zip(offered)
        .filter_map(|(place, card)| Some((place?, *card)))
        .collect();
    if wanted.is_empty() {
        return None;
    }
    wanted.sort_by_key(|(place, _)| *place);

    let issued: Vec<(&Vec<ObjectId>, Vec<usize>)> = contract
        .candidates
        .iter()
        .filter_map(|candidate| match &candidate.action {
            GameAction::SelectCards { cards } => Some((cards, position.worth(cards))),
            _ => None,
        })
        .collect();
    let best_worth = issued
        .iter()
        .map(|(_, worth)| worth)
        .min_by(|left, right| compare_worth(left, right))?;
    let best = issued
        .iter()
        .filter(|(_, worth)| worth == best_worth)
        .map(|(cards, _)| (*cards, score_search_choice_selection(state, player, cards)))
        .min_by(|(left, left_score), (right, right_score)| {
            right_score
                .total_cmp(left_score)
                .then_with(|| left.cmp(right))
        })
        .map(|(cards, _)| cards)?;

    // Of a search for several cards only a few selections are issued. A better one is
    // built from them.
    let most = issued.iter().map(|(cards, _)| cards.len()).max()?;
    (1..=most.min(wanted.len()))
        .rev()
        .map(|taken| {
            let mut cards: Vec<ObjectId> = wanted[..taken].iter().map(|(_, card)| *card).collect();
            for card in best {
                if cards.len() < most && !cards.contains(card) {
                    cards.push(*card);
                }
            }
            cards
        })
        .filter(|cards| compare_worth(&position.worth(cards), best_worth).is_lt())
        .map(|cards| GameAction::SelectCards { cards })
        .find(|action| contract.contains_action(state, action))
        .or_else(|| {
            (!best_worth.is_empty()).then(|| GameAction::SelectCards {
                cards: best.clone(),
            })
        })
}

/// Whether the cards that are being chosen go where the bot can't use them: to the
/// graveyard, or into exile unless they may be cast from there. `destination` is where the
/// choice itself puts them; without one the next instruction that moves them counts.
fn are_lost(state: &GameState, destination: Option<Zone>) -> bool {
    let next = state.active_ability_continuation();
    let effects = next.map_or_else(Vec::new, |next| collect_ability_effects(&next.chain));
    let destination = destination.or_else(|| {
        effects.iter().find_map(|effect| match effect {
            Effect::ChangeZone { destination, .. } => Some(*destination),
            _ => None,
        })
    });
    match destination {
        Some(Zone::Graveyard) => true,
        Some(Zone::Exile) => !effects.iter().any(|effect| {
            matches!(
                effect,
                Effect::CastFromZone { .. } | Effect::GrantCastingPermission { .. }
            )
        }),
        _ => false,
    }
}

/// The cards on offer, where the prompt is a choice of own cards that can be used after it:
/// a search, a look at the top cards, one of some cards for the hand or the battlefield.
fn cards_to_take(state: &GameState, player: PlayerId) -> Option<&[ObjectId]> {
    let is_own = |chooser: &PlayerId| *chooser == player;
    match &state.waiting_for {
        // The library is opened first; then the choice is among all there is.
        WaitingFor::SearchChoice {
            player: chooser,
            library_owner,
            unopened_library: None,
            split,
            cards,
            ..
        } => {
            let destination = split.as_ref().map(|split| split.primary_destination);
            (is_own(chooser)
                && library_owner.as_ref().is_none_or(is_own)
                && !are_lost(state, destination))
            .then_some(cards)
        }
        WaitingFor::DigChoice {
            player: chooser,
            library_owner,
            kept_destination,
            selectable_cards,
            ..
        } => (is_own(chooser) && is_own(library_owner) && !are_lost(state, *kept_destination))
            .then_some(selectable_cards),
        WaitingFor::EffectZoneChoice {
            player: chooser,
            zone,
            destination: Some(Zone::Hand | Zone::Battlefield),
            cards,
            ..
        } => (is_own(chooser) && *zone != Zone::Battlefield).then_some(cards),
        WaitingFor::ChooseFromZoneChoice {
            player: chooser,
            source_id,
            cards,
            ..
        } => {
            let next = state.active_ability_continuation()?;
            let brings_them = next.chain.source_id == *source_id
                && matches!(
                    next.chain.effect,
                    Effect::ChangeZone {
                        destination: Zone::Hand | Zone::Battlefield,
                        target: TargetFilter::ParentTarget,
                        ..
                    }
                );
            (is_own(chooser) && brings_them).then_some(cards)
        }
        _ => None,
    }
    .map(Vec::as_slice)
}

/// Puts the cards that the plan wants before the others, in its order. For the choices that
/// order cards instead of taking them.
pub(crate) fn put_wanted_first<T>(
    context: Option<&AiContext>,
    state: &GameState,
    player: PlayerId,
    ranked: &mut [T],
    card: impl Fn(&T) -> ObjectId,
) {
    let Some(plan) = context.and_then(|context| context.session.game_plan(player)) else {
        return;
    };
    let position = Position {
        state,
        player,
        plan,
    };
    let ids: Vec<ObjectId> = ranked.iter().map(&card).collect();
    let places: HashMap<ObjectId, usize> = ids
        .iter()
        .copied()
        .zip(position.wanted_places(&ids))
        .filter_map(|(id, place)| Some((id, place?)))
        .collect();
    ranked.sort_by_key(|entry| places.get(&card(entry)).copied().unwrap_or(usize::MAX));
}

/// Whether the plan saves this card, so that it is the last to be thrown away.
pub(crate) fn is_saved_by_the_plan(
    context: Option<&AiContext>,
    state: &GameState,
    player: PlayerId,
    card: ObjectId,
) -> bool {
    context
        .and_then(|context| context.session.game_plan(player))
        .is_some_and(|plan| {
            Position {
                state,
                player,
                plan,
            }
            .stays_in_hand(card)
        })
}

/// Whether the plan may have something to do before the land of the turn, or keeps that land
/// or the spell on its front: then the land isn't played without looking at the rest.
pub(crate) fn has_a_word_before_the_land(
    context: Option<&AiContext>,
    state: &GameState,
    player: PlayerId,
    actions: &[GameAction],
) -> bool {
    let Some(plan) = context.and_then(|context| context.session.game_plan(player)) else {
        return false;
    };
    actions.iter().filter_map(Move::of).any(|mv| {
        let Some(name) = state.objects.get(&mv.object()).map(goes_by) else {
            return false;
        };
        plan.rules
            .iter()
            .filter(|rule| names_the_card(rule, name))
            .any(|rule| {
                matches!(
                    (rule, mv),
                    (PlanRule::UseEveryTurn { .. }, Move::Use { .. })
                        | (PlanRule::PlayEarly { .. }, Move::Play(_))
                        | (PlanRule::SaveUntil { .. }, Move::Play(_) | Move::Cast(_))
                )
            })
    })
}
