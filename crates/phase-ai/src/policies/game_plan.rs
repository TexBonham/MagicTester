//! Follows the plan that the player gave for the deck ([`GamePlan`]).
//!
//! At priority [`Agenda`] reads the whole plan once for the decision: what comes next
//! and in which order, and what has to wait. What comes next outscores whatever the bot
//! would do without a plan; what has to wait is rejected, which always leaves the pass.
//! A rejection by another policy stands, so the plan never makes the bot harm itself.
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
use engine::game::game_object::GameObject;
use engine::game::mana_abilities::is_mana_ability;
use engine::game::players;
use engine::game::restrictions::ability_usage_key;
use engine::game::{extract_x_mana_cost, max_x_value};
use engine::types::ability::{
    AbilityDefinition, AbilityKind, CostCategory, Effect, TargetFilter, TargetRef,
};
use engine::types::actions::GameAction;
use engine::types::card_type::CoreType;
use engine::types::game_state::{GameState, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

use crate::card_hints::should_play_now;
use crate::cast_facts::{
    cast_facts_for_action, effective_activated_ability, is_cast_family_action,
};
use crate::combat_ai::unblocked_attack_beats;
use crate::context::AiContext;
use crate::features::DeckFeatures;
use crate::game_plan::{GamePlan, PlanRule, Until, Wanted};
use crate::projection::settle_after;
use crate::session::{AiSession, PolicyState};

use super::context::{PolicyContext, PolicySweep};
use super::registry::{
    DecisionKind, PolicyId, PolicyReason, PolicyRegistry, PolicyVerdict, TacticalPolicy,
    CRITICAL_MAX, STRONG_MAX,
};
use super::tutor::score_search_choice_selection;

/// What the plan does first gets the most that a policy can give, and each later step
/// so much less that the order holds against anything else the bot sees in them.
const FIRST_STEP: f64 = CRITICAL_MAX;
const STEP_DOWN: f64 = 3.0;
const LAST_STEP: f64 = STRONG_MAX + 0.5;
/// What the plan is against where rejecting it could leave no answer at all.
const ONLY_IF_THERE_IS_NOTHING_ELSE: f64 = -CRITICAL_MAX;

/// In so many own turns a saved card was all that was left to do with the mana: then it
/// is cast although its moment hasn't come.
const TURNS_OF_WAITING: usize = 3;

fn step_score(place: usize) -> f64 {
    (FIRST_STEP - STEP_DOWN * place as f64).max(LAST_STEP)
}

/// What a candidate at priority does with one object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Move {
    Play(ObjectId),
    Cast(ObjectId),
    Use { source: ObjectId, ability: usize },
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
            action if is_cast_family_action(action) => action.source_object().map(Self::Cast),
            _ => None,
        }
    }

    fn object(self) -> ObjectId {
        match self {
            Self::Play(object) | Self::Cast(object) | Self::Use { source: object, .. } => object,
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
    /// Its moment hasn't come. The rule's place says when it is its turn if nothing else
    /// is left to do.
    Saved(usize),
    /// Never now, for this reason.
    No(&'static str),
    /// With the mana that is left at the end.
    Spare(usize),
}

/// What the plan says about one decision at priority.
#[derive(Debug, Default)]
pub(crate) struct Agenda {
    steps: Vec<(Move, f64)>,
    held_back: Vec<(Move, &'static str)>,
}

impl Agenda {
    fn of(ctx: &PolicyContext<'_>, plan: &GamePlan) -> Self {
        let position = Position::of(ctx, plan);
        let mut moves: Vec<(Move, &CandidateAction)> = Vec::new();
        for candidate in &ctx.decision.candidates {
            if let Some(mv) = Move::of(&candidate.action) {
                if !moves.iter().any(|(known, _)| *known == mv) {
                    moves.push((mv, candidate));
                }
            }
        }

        let mut agenda = Self::default();
        let (mut wins, mut now, mut saved, mut spare, mut lands) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for &(mv, candidate) in &moves {
            let word = position.word_on(ctx, mv, candidate);
            if matches!(mv, Move::Play(_)) && !matches!(word, Some(Word::Saved(_) | Word::No(_))) {
                lands.push(mv);
            }
            match word {
                Some(Word::Wins) => wins.push(mv),
                Some(Word::Now(rule)) => now.push((rule, mv)),
                Some(Word::Saved(rule)) => saved.push((rule, mv)),
                Some(Word::Spare(rule)) => spare.push((rule, mv)),
                Some(Word::No(reason)) => agenda.held_back.push((mv, reason)),
                None => {}
            }
        }
        for rules in [&mut now, &mut saved, &mut spare] {
            rules.sort_by_key(|(rule, mv)| (*rule, mv.object()));
        }

        // Whether anything is left to do with the mana besides the saved cards and the spare
        // mana. Only asked for these, because it weighs the spells in hand once more.
        let has_time = position.is_own_main_phase();
        let is_busy = has_time
            && !(saved.is_empty() && spare.is_empty())
            && (!wins.is_empty()
                || !lands.is_empty()
                || now.iter().any(|(_, mv)| matches!(mv, Move::Use { .. }))
                || moves.iter().any(|&(mv, candidate)| {
                    matches!(mv, Move::Cast(_))
                        && !saved.iter().any(|(_, kept)| *kept == mv)
                        && the_bot_would_cast(ctx, candidate)
                }));

        let is_given_up = has_time && !is_busy && spare.is_empty();
        let mut released = Vec::new();
        for (rule, mv) in saved {
            if is_given_up && position.has_waited_in_vain(ctx, rule, mv) {
                released.push((rule, mv));
            } else {
                agenda.held_back.push((mv, "game_plan_saved_for_later"));
            }
        }
        if !has_time || is_busy {
            for (_, mv) in spare.drain(..) {
                agenda
                    .held_back
                    .push((mv, "game_plan_mana_for_the_hand_first"));
            }
        }

        // The abilities that head the list come before the land: a land that returns to
        // the hand for its ability can then be the land of the turn.
        let (early_lands, mut now): (Vec<_>, Vec<_>) = now
            .into_iter()
            .partition(|(_, mv)| matches!(mv, Move::Play(_)));
        let first_cast = now
            .iter()
            .position(|(_, mv)| matches!(mv, Move::Cast(_)))
            .unwrap_or(now.len());
        let after_the_land = now.split_off(first_cast);
        let mut order: Vec<Vec<Move>> = vec![wins];
        order.extend(card_by_card(now));
        order.extend(card_by_card(early_lands));
        order.extend(position.lands_in_order(lands, !after_the_land.is_empty()));
        order.extend(card_by_card(
            after_the_land.into_iter().chain(released).chain(spare),
        ));
        for (place, step) in order.iter().filter(|step| !step.is_empty()).enumerate() {
            for mv in step {
                if !agenda.steps.iter().any(|(known, _)| known == mv) {
                    agenda.steps.push((*mv, step_score(place)));
                }
            }
        }
        agenda
    }

    /// The score of what comes next, for a caller that ranks candidates by itself.
    pub(crate) fn step(&self, action: &GameAction) -> Option<f64> {
        let mv = Move::of(action)?;
        self.steps
            .iter()
            .find_map(|(step, score)| (*step == mv).then_some(*score))
    }

    fn verdict(&self, action: &GameAction) -> Option<PolicyVerdict> {
        if let Some(score) = self.step(action) {
            return Some(PolicyVerdict::critical(
                score,
                PolicyReason::new("game_plan_next_step"),
            ));
        }
        let mv = Move::of(action)?;
        self.held_back
            .iter()
            .find_map(|(held, reason)| (*held == mv).then_some(*reason))
            .map(|reason| PolicyVerdict::reject(PolicyReason::new(reason)))
    }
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

    fn is_own_main_phase(&self) -> bool {
        self.is_own_turn()
            && self.state.stack.is_empty()
            && matches!(
                self.state.phase,
                Phase::PreCombatMain | Phase::PostCombatMain
            )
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
                (PlanRule::PlayEarly { .. }, Move::Play(_) | Move::Cast(_)) => {
                    self.is_own_main_phase().then_some(Word::Now(place))
                }
                (PlanRule::SaveUntil { until, .. }, Move::Play(_) | Move::Cast(_)) => {
                    match (until, self.has_come(ctx, until, object, candidate)) {
                        (Until::ItWins, true) => Some(Word::Wins),
                        (_, true) => self.is_own_main_phase().then_some(Word::Now(place)),
                        (_, false) => Some(Word::Saved(place)),
                    }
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
                    let gets_the_mana = self.is_own_turn()
                        && object.zone != Zone::Hand
                        && costs_mana(&definition)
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
        candidate: &CandidateAction,
    ) -> bool {
        match until {
            // Only the decision that is really taken is worth playing the card out.
            Until::ItWins => ctx.at_root() && self.wins_with(ctx, card.id, &candidate.action),
            Until::XIsAtLeast { x } => self.greatest_x(card) >= *x,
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
            Until::Turn { turn } => {
                self.state.players[usize::from(self.player.0)].turns_taken >= *turn
            }
        }
    }

    fn greatest_x(&self, card: &GameObject) -> u32 {
        let cost = effective_spell_cost(self.state, self.player, card.id)
            .unwrap_or_else(|| card.mana_cost.clone());
        max_x_value(self.state, self.player, &cost, Some(card.id))
    }

    /// Whether an opponent loses this turn if the card is played now. Asked once in a
    /// position, because it plays the card out on a copy of the game.
    fn wins_with(&self, ctx: &PolicyContext<'_>, card: ObjectId, action: &GameAction) -> bool {
        let asked_at = crate::planner::cached_position_hash(self.state);
        let session = &ctx.context.session;
        if let Some(answer) = with_notes(session, |notes| notes.answer(asked_at, card)).flatten() {
            return answer;
        }
        let answer = players::opponents(self.state, self.player)
            .into_iter()
            .any(|opponent| {
                settle_after(self.state, self.player, opponent, action)
                    .is_some_and(|after| self.has_beaten(opponent, &after))
            });
        with_notes(session, |notes| notes.keep(asked_at, card, answer));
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

    /// Notes that a saved card was all that was left to do in this turn, and says whether
    /// that has been so often enough. A turn that is still to come isn't waited for in vain.
    fn has_waited_in_vain(&self, ctx: &PolicyContext<'_>, rule: usize, mv: Move) -> bool {
        let is_hopeful = matches!(
            self.plan.rules.get(rule),
            Some(PlanRule::SaveUntil {
                until: Until::Turn { .. },
                ..
            })
        );
        if is_hopeful || !ctx.at_root() {
            return false;
        }
        let turn = self.state.players[usize::from(self.player.0)].turns_taken;
        with_notes(&ctx.context.session, |notes| {
            notes.waited(self.player, mv.object(), turn)
        })
        .is_some_and(|turns| turns >= TURNS_OF_WAITING)
    }

    /// The lands that can be played, the wanted ones first. The others only count when a
    /// card waits to be cast after the land, or when there is but one: without a plan the
    /// bot would play that one before it looks at anything else. A spell with a land on its
    /// back is wanted for the spell.
    fn lands_in_order(&self, lands: Vec<Move>, a_card_waits: bool) -> Vec<Vec<Move>> {
        let ids: Vec<ObjectId> = lands
            .iter()
            .map(|mv| mv.object())
            .filter(|id| {
                self.state
                    .objects
                    .get(id)
                    .is_some_and(|card| card.card_types.core_types.contains(&CoreType::Land))
            })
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
        if a_card_waits || lands.len() == 1 {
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

/// Whether the bot, by all it knows but the plan, would rather cast this than pass. A
/// counterspell without a spell to counter doesn't keep the mana from anything else.
fn the_bot_would_cast(ctx: &PolicyContext<'_>, candidate: &CandidateAction) -> bool {
    let score = PolicyRegistry::shared().score_without(
        PolicyId::GamePlan,
        &PolicyContext {
            state: ctx.state,
            decision: ctx.decision,
            candidate,
            ai_player: ctx.ai_player,
            config: ctx.config,
            context: ctx.context,
            cast_facts: cast_facts_for_action(ctx.state, &candidate.action, ctx.ai_player),
            search_depth: ctx.search_depth,
        },
    );
    score + should_play_now(ctx.state, &candidate.action, ctx.ai_player) > 0.0
}

/// What the bot remembers from one decision to the next while it follows a plan.
#[derive(Debug, Clone, Default)]
pub struct PlanNotes {
    /// The own turns in which a saved card was all that was left to do with the mana.
    waiting: HashMap<(PlayerId, ObjectId), Vec<u32>>,
    /// The position in which it was last asked what wins, and the answers there.
    asked_at: Option<u64>,
    answers: HashMap<ObjectId, bool>,
}

impl PlanNotes {
    fn answer(&self, position: u64, card: ObjectId) -> Option<bool> {
        (self.asked_at == Some(position))
            .then(|| self.answers.get(&card).copied())
            .flatten()
    }

    fn keep(&mut self, position: u64, card: ObjectId, answer: bool) {
        if self.asked_at != Some(position) {
            self.asked_at = Some(position);
            self.answers.clear();
        }
        self.answers.insert(card, answer);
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
            .verdict(&ctx.candidate.action),
        WaitingFor::ChooseXValue {
            max, pending_cast, ..
        } => {
            let GameAction::ChooseX { value } = &ctx.candidate.action else {
                return None;
            };
            let name = goes_by(ctx.state.objects.get(&pending_cast.object_id)?);
            let is_cast = pending_cast.activation_ability_index.is_none();
            let least = position
                .rules()
                .filter(|(_, rule)| names_the_card(rule, name))
                .find_map(|(_, rule)| match rule {
                    PlanRule::SaveUntil { until, .. } if is_cast => Some(match until {
                        Until::XIsAtLeast { x } => *x,
                        Until::ItWins | Until::Creatures { .. } | Until::Turn { .. } => 0,
                    }),
                    PlanRule::SpareMana { .. } if !is_cast => Some(0),
                    _ => None,
                })?;
            if *value == *max {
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
        WaitingFor::DiscardChoice { player, .. } if *player == ctx.ai_player => {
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
            cards,
            ..
        } => (is_own(chooser) && library_owner.as_ref().is_none_or(is_own)).then_some(cards),
        WaitingFor::DigChoice {
            player: chooser,
            library_owner,
            kept_destination,
            selectable_cards,
            ..
        } => {
            (is_own(chooser) && is_own(library_owner) && *kept_destination != Some(Zone::Graveyard))
                .then_some(selectable_cards)
        }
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

/// Whether the plan may have something to do before the land of the turn, or keeps that land:
/// then the land isn't played without looking at the rest.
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
                        | (PlanRule::SaveUntil { .. }, Move::Play(_) | Move::Cast(_))
                )
            })
    })
}
