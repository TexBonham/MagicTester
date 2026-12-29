//! What the plan says about one decision at priority, and what becomes of the bot's moves.

use engine::types::actions::GameAction;
use engine::types::game_state::GameState;
use engine::types::identifiers::ObjectId;
use engine::types::player::PlayerId;

use crate::cast_facts::is_cast_family_action;
use crate::game_plan::GamePlan;
use crate::search::land_to_play_at_once;
use crate::session::AiSession;

use super::super::context::PolicyContext;
use super::super::fetch_land_patience::finds_an_untapped_land;
use super::super::registry::{PolicyReason, PolicyVerdict, CRITICAL_MAX, STRONG_MAX};
use super::notes::with_notes;
use super::position::Position;

/// What a step is worth to a bot that searches, where the plan is one opinion among others:
/// the first one the most that a policy can give, each later one less.
const FIRST_STEP: f64 = CRITICAL_MAX;
const STEP_DOWN: f64 = 3.0;
const LAST_STEP: f64 = STRONG_MAX + 0.5;

/// In so many own turns a saved card could be paid and the bot had nothing else to cast: then
/// it is cast although its moment hasn't come.
const TURNS_OF_WAITING: usize = 3;

pub(super) fn step_score(place: usize) -> f64 {
    (FIRST_STEP - STEP_DOWN * place as f64).max(LAST_STEP)
}

/// What a candidate at priority does with one object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Move {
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
    pub(super) fn of(action: &GameAction) -> Option<Self> {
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

    pub(super) fn object(self) -> ObjectId {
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
pub(super) enum Word {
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
pub(super) enum Moment {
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
    pub(super) fn of(ctx: &PolicyContext<'_>, plan: &GamePlan) -> Self {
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
    pub(super) fn verdict(&self, ctx: &PolicyContext<'_>) -> Option<PolicyVerdict> {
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
