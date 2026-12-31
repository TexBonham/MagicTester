//! CR 101.4: the APNAP poll for an instruction that several players may follow
//! ("each player may discard their hand and draw seven cards", "each opponent may
//! sacrifice a creature").
//!
//! Every such player announces in turn order whether they do it, knowing the answers given
//! before theirs, and only then does anybody act. The poll asks each seat through the seat's
//! own leg of the instruction and the one up-front "may" gate, so the question, a remembered
//! answer and the departure of a player work as they do for a single player. The answers
//! travel in `SpellContext::scoped_may`. Once the last one is in, the `player_scope` driver
//! runs the instruction, and each leg takes its seat's answer instead of asking.
//!
//! Only instructions are polled whose whole decision is that answer, or whose choices behind a yes
//! are collected before anybody acts ([`takers_choose_together`]). Where a player still picks a card
//! after the yes ("each player may put a land card from their hand onto the battlefield"), the
//! next player decides knowing the pick, so those keep asking seat by seat. Payments, searches and
//! casts keep the protocols they have of their own, and so does "each player may discard a card",
//! whose card prompt is the decision (`scoped_discard`).

use crate::types::ability::{
    AbilityCondition, Effect, EffectError, QuantityExpr, QuantityRef, ResolvedAbility, ScopedMay,
    ScopedMayAnswer, ScopedMayPoll, SubAbilityLink,
};
use crate::types::events::{GameEvent, PlayerActionKind};
use crate::types::game_state::{AutoMayChoice, GameState};
use crate::types::player::PlayerId;

use super::ResolutionProgress;

/// Whether every seat can answer before the instruction `template` starts.
fn admits(template: &ResolvedAbility) -> bool {
    template.optional
        && template.optional_for.is_none()
        && template.optional_player.is_none()
        && template.condition.is_none()
        && template.repeat_for.is_none()
        && template.repeat_until.is_none()
        && template.unless_pay.is_none()
        && (answer_is_the_decision(&template.effect) || takers_choose_together(template).is_some())
        && !super::scoped_discard::should_collect_player_scope_choices(template)
}

/// Whether a player who said yes has nothing left to pick among the cards the instruction moves.
fn answer_is_the_decision(effect: &Effect) -> bool {
    match effect {
        Effect::Draw { .. } | Effect::ChangeZoneAll { .. } => true,
        Effect::Discard { count, .. } => matches!(
            count,
            QuantityExpr::Ref {
                qty: QuantityRef::HandSize { .. }
            }
        ),
        _ => false,
    }
}

/// `seat`'s own leg of the instruction, if that seat has something to decide: it is still in
/// the game (CR 800.4a) and could follow the instruction (CR 608.2d).
fn offered_leg(
    state: &GameState,
    template: &ResolvedAbility,
    seat: PlayerId,
) -> Option<ResolvedAbility> {
    if !crate::game::players::is_alive(state, seat) {
        return None;
    }
    let leg = super::bind_scoped_seat(template, template.controller, seat);
    let infeasible = super::optional_effect_infeasibility(state, &leg, None).is_some();
    super::upfront_optional_gate(state, &leg, super::OptionalFeasibility::Known(infeasible))
        .is_some_and(|gate| gate.prompt_player.is_some())
        .then_some(leg)
}

/// CR 101.4: open the poll for `instruction`, whose scoped part is `template` and whose scope
/// covers `seats` in APNAP order. `None` when fewer than two of them have a decision, so that
/// asking and acting can't be told apart.
pub(super) fn open(
    state: &mut GameState,
    instruction: &ResolvedAbility,
    template: &ResolvedAbility,
    seats: &[PlayerId],
    events: &mut Vec<GameEvent>,
    depth: u32,
) -> Result<Option<ResolutionProgress>, EffectError> {
    if seats.len() < 2 || !admits(template) {
        return Ok(None);
    }
    let remaining: Vec<PlayerId> = seats
        .iter()
        .copied()
        .filter(|&seat| offered_leg(state, template, seat).is_some())
        .collect();
    if remaining.len() < 2 {
        return Ok(None);
    }
    let poll = Box::new(ScopedMayPoll {
        instruction: instruction.clone(),
        remaining,
        answers: Vec::new(),
    });
    ask_next(state, poll, events, depth + 1).map(Some)
}

/// CR 101.4: ask the next seat, or carry the instruction out once every seat has answered.
fn ask_next(
    state: &mut GameState,
    mut poll: Box<ScopedMayPoll>,
    events: &mut Vec<GameEvent>,
    depth: u32,
) -> Result<ResolutionProgress, EffectError> {
    let template = poll
        .instruction
        .player_scope
        .as_ref()
        .map(|scope| super::split_player_scope_chain(&poll.instruction, scope).0);
    while let (Some(template), false) = (template.as_ref(), poll.remaining.is_empty()) {
        let seat = poll.remaining.remove(0);
        if let Some(mut leg) = offered_leg(state, template, seat) {
            leg.context.scoped_may = Some(ScopedMay::Asking(poll));
            return super::resolve_ability_chain_step(state, &leg, events, depth);
        }
    }
    let ScopedMayPoll {
        mut instruction,
        answers,
        ..
    } = *poll;
    instruction.context.scoped_may = Some(ScopedMay::Answered(answers));
    super::resolve_ability_chain_step(state, &instruction, events, depth)
}

/// Whether `leg` is a question of the poll, so that its answer is only recorded.
pub(super) fn is_asking(leg: &ResolvedAbility) -> bool {
    matches!(leg.context.scoped_may, Some(ScopedMay::Asking(_)))
}

/// CR 608.2d: `leg`'s seat announced `choice`. Nothing moves until every seat has answered.
pub(super) fn record_answer(
    state: &mut GameState,
    leg: ResolvedAbility,
    choice: AutoMayChoice,
    events: &mut Vec<GameEvent>,
    depth: u32,
) -> Result<ResolutionProgress, EffectError> {
    let (Some(ScopedMay::Asking(mut poll)), Some(player)) =
        (leg.context.scoped_may, leg.scoped_player)
    else {
        return Err(EffectError::InvalidParam(
            "only a seat's leg can answer a poll".to_string(),
        ));
    };
    poll.answers.push(ScopedMayAnswer { player, choice });
    ask_next(state, poll, events, depth)
}

/// The answers a settled poll left on `instruction`, and the instruction without them.
pub(super) fn take_answers(
    instruction: &ResolvedAbility,
) -> Option<(Vec<ScopedMayAnswer>, ResolvedAbility)> {
    let Some(ScopedMay::Answered(answers)) = &instruction.context.scoped_may else {
        return None;
    };
    let mut unpolled = instruction.clone();
    unpolled.context.scoped_may = None;
    Some((answers.clone(), unpolled))
}

/// The answer `leg`'s seat gave in the poll before the instruction started.
pub(super) fn settled_answer(leg: &ResolvedAbility) -> Option<AutoMayChoice> {
    let Some(ScopedMay::Answered(answers)) = &leg.context.scoped_may else {
        return None;
    };
    answers
        .iter()
        .find(|answer| Some(answer.player) == leg.scoped_player)
        .map(|answer| answer.choice)
}

/// An answered instruction whose takers choose and act together.
pub(super) struct TakenTogether {
    pub instruction: ResolvedAbility,
    pub takers: Vec<PlayerId>,
    /// What the other seats do instead, then whatever follows the instruction.
    pub rest: Option<Box<ResolvedAbility>>,
}

/// CR 101.4 + CR 608.2e: "Each opponent may sacrifice a creature. Each opponent who doesn't
/// loses 2 life", as the players who said yes follow it. Only for an instruction whose mandatory
/// form has a collector for the choices; every other one runs seat by seat with the answers.
fn takers_choose_together(template: &ResolvedAbility) -> Option<ResolvedAbility> {
    let decline = template.sub_ability.as_deref()?;
    let only_for_decliners = matches!(
        &decline.condition,
        Some(AbilityCondition::Not { condition }) if condition.is_optional_effect_performed()
    ) && decline.else_ability.is_none()
        && template.else_ability.is_none()
        && std::iter::successors(decline.sub_ability.as_deref(), |node| {
            node.sub_ability.as_deref()
        })
        .all(|node| node.sub_link == SubAbilityLink::ContinuationStep);
    if !only_for_decliners {
        return None;
    }
    let mut instruction = template.clone();
    instruction.sub_ability = None;
    super::lower_accepted_optional_effect(&mut instruction);
    instruction.context.optional_effect_performed = true;
    (super::should_collect_player_scope_sacrifice_choices(&instruction)
        || super::scoped_discard::should_collect_player_scope_choices(&instruction))
    .then_some(instruction)
}

/// CR 101.4 + CR 608.2e: the players who said yes choose their creatures, all of them are
/// sacrificed at the same time, and then the others lose life ([`takers_choose_together`]).
pub(super) fn taken_together(
    state: &GameState,
    template: &ResolvedAbility,
    seats: &[PlayerId],
    answers: &[ScopedMayAnswer],
    rest: Option<&ResolvedAbility>,
) -> Option<TakenTogether> {
    let instruction = takers_choose_together(template)?;
    let takes = |seat: &PlayerId| {
        answers
            .iter()
            .any(|answer| answer.player == *seat && answer.choice == AutoMayChoice::Accept)
    };
    let mut tail = rest.cloned().map(|mut next| {
        next.sub_link = SubAbilityLink::SequentialSibling;
        Box::new(next)
    });
    for &seat in seats.iter().rev().filter(|seat| !takes(seat)) {
        let mut leg = super::bind_scoped_seat(template, template.controller, seat);
        leg.optional = false;
        let Some(mut branch) = super::declined_branch(state, &leg) else {
            continue;
        };
        // The answer already chose this branch.
        branch.condition = None;
        branch.sub_link = SubAbilityLink::SequentialSibling;
        if let Some(next) = tail {
            crate::game::ability_utils::append_to_sub_chain(&mut branch, *next);
        }
        tail = Some(Box::new(branch));
    }
    Some(TakenTogether {
        instruction,
        takers: seats.iter().copied().filter(takes).collect(),
        rest: tail,
    })
}

/// CR 608.2c: the takers did it, as "each opponent who does" and "for each opponent who
/// doesn't" read.
pub(super) fn record_takers(state: &mut GameState, takers: &[PlayerId]) {
    super::edit_player_actions_this_way(state, |actions| {
        actions.extend(
            takers
                .iter()
                .map(|&taker| (taker, PlayerActionKind::AcceptedOptionalEffect)),
        );
    });
}
