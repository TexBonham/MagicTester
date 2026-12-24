//! Scheduled events: after a turn the player picked, an opponent casts a chosen card.
//!
//! A practice tool for solo games, not a rule of Magic, so nothing in this
//! module carries a rule number. When an event is due, the next opponent finds
//! the real card in its hand and exactly the card's cost in its mana pool as it
//! gets to act in its first main phase. An event can also answer a spell: then
//! the next opponent finds card and mana as it gets to act on the player's spell.
//! Everything after that is an ordinary cast: the opponent's seat casts the card,
//! the player can respond, and the spell resolves or is countered. This module
//! deals the card, takes back one that was not cast, and records how far each
//! event has come.

use std::borrow::Cow;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::analysis::deck_signals::ability_chain::collect_chain_effects;
use crate::database::CardDatabase;
use crate::types::ability::{AbilityKind, Effect, ResolvedAbility, TargetFilter, TargetRef};
use crate::types::actions::{AlternativeCastDecision, DebugCardCreationKind};
use crate::types::card::CardFace;
use crate::types::game_state::{
    CastingVariant, GameState, SettleWitness, StackEntryKind, TargetSelectionSlot, WaitingFor,
};
use crate::types::identifiers::ObjectId;
use crate::types::keywords::Keyword;
use crate::types::mana::{ManaColor, ManaCost, ManaCostShard, ManaPipId, ManaType, ManaUnit};
use crate::types::phase::Phase;
use crate::types::player::PlayerId;
use crate::types::resolved_commands::{PoolUnitEdit, ResolvedPoolUnitEdit};
use crate::types::scheduled_event::{
    EventAim, EventFace, EventStage, EventTiming, ScheduledEvent, ScheduledEventRequest,
};
use crate::types::zones::Zone;

use super::ability_utils::{
    ability_target_legality_needs_chosen_x, build_resolved_from_def, build_target_slots,
    chain_has_potential_target_sink, modal_spell_mode_abilities,
};
use super::engine_debug::{debug_card_entry_source, materialize_debug_card};
use super::printed_cards::printed_ref_from_face;
use super::{casting, coverage, layers, players, public_state, zones};

/// The seat whose own turns the events count, and whose things they aim at.
pub const PLAYER: PlayerId = PlayerId(0);

/// Whether a card can be an event, judged from its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventCardCheck {
    Ready,
    /// Castable, but the engine doesn't carry out all of its text.
    MayPlayWrongly,
    /// No card has this name.
    Unknown,
    /// A land, or another card without a mana cost.
    CannotBeCast,
    /// Its target is a spell or ability on the stack, and an event on the
    /// opponent's own turn is cast while the stack is empty.
    OnlyAnswersSpells,
    /// The event is to answer a spell, and the card doesn't target one as it is
    /// cast. It may still counter one in another way, such as a creature that
    /// does so as it enters.
    CannotAnswerSpells,
}

pub fn check_event_card(
    db: &CardDatabase,
    name: &str,
    aim: EventAim,
    timing: EventTiming,
) -> EventCardCheck {
    let Some(front) = db.get_face_by_name(name) else {
        return EventCardCheck::Unknown;
    };
    if front.mana_cost == ManaCost::NoCost {
        return EventCardCheck::CannotBeCast;
    }
    match (face_that_fits(db, front, aim, timing), timing) {
        (Some(face), _) if coverage::card_face_gaps(face).is_empty() => EventCardCheck::Ready,
        (Some(_), _) => EventCardCheck::MayPlayWrongly,
        (None, EventTiming::OwnTurn) => EventCardCheck::OnlyAnswersSpells,
        (None, EventTiming::InResponse) => EventCardCheck::CannotAnswerSpells,
    }
}

/// The face an event could be cast with at `timing`: the front one, or else the
/// other one if [`face_to_cast`] would turn to it.
fn face_that_fits<'a>(
    db: &'a CardDatabase,
    front: &'a CardFace,
    aim: EventAim,
    timing: EventTiming,
) -> Option<&'a CardFace> {
    let front_fits = match timing {
        EventTiming::OwnTurn => !only_answers_spells(front),
        EventTiming::InResponse => can_answer_spells(front),
    };
    if front_fits {
        return Some(front);
    }
    other_castable_face(db, front).filter(|other| match (timing, aim) {
        (EventTiming::OwnTurn, EventAim::BestTarget) => false,
        (EventTiming::OwnTurn, EventAim::Commander) => {
            spell_instructions(other).flatten().next().is_some() && !only_answers_spells(other)
        }
        (EventTiming::InResponse, EventAim::BestTarget | EventAim::Commander) => {
            can_answer_spells(other)
        }
    })
}

/// The face that the caster of the card could choose instead of `front`. Asks
/// the rule that offers this choice for a card in hand.
fn other_castable_face<'a>(db: &'a CardDatabase, front: &CardFace) -> Option<&'a CardFace> {
    let mut state = GameState::new_two_player(0);
    let card = materialize_debug_card(
        &mut state,
        &debug_card_entry_source(db, front),
        PLAYER,
        None,
        false,
        DebugCardCreationKind::Card,
        Zone::Hand,
    );
    casting::with_other_spell_face_chosen(&state, PLAYER, card)?;
    db.get_other_face_by_printed_ref(&printed_ref_from_face(front)?)
}

/// The requested cards that can never be cast as events. Whoever starts a game
/// refuses the list and names these.
pub fn unplayable_event_cards(
    db: &CardDatabase,
    requests: &[ScheduledEventRequest],
) -> Vec<String> {
    requests
        .iter()
        .filter(
            |request| match check_event_card(db, &request.card, request.aim, request.timing) {
                EventCardCheck::Ready | EventCardCheck::MayPlayWrongly => false,
                EventCardCheck::Unknown
                | EventCardCheck::CannotBeCast
                | EventCardCheck::OnlyAnswersSpells
                | EventCardCheck::CannotAnswerSpells => true,
            },
        )
        .map(|request| request.card.clone())
        .collect()
}

/// Whether casting `face` needs something on the stack to target. A modal card
/// needs it only if every mode does; any other card has to follow each of its
/// instructions.
fn only_answers_spells(face: &CardFace) -> bool {
    let mut spell_targets = spell_instructions(face)
        .map(|mut instruction| instruction.any(is_on_the_stack))
        .peekable();
    if face.modal.is_some() {
        spell_targets.peek().is_some() && spell_targets.all(|on_the_stack| on_the_stack)
    } else {
        spell_targets.any(|on_the_stack| on_the_stack)
    }
}

/// Whether some instruction or mode of `face` can target a spell.
fn can_answer_spells(face: &CardFace) -> bool {
    spell_instructions(face).any(|mut instruction| instruction.any(admits_spells))
}

/// What the spell can target, by the instructions of its text or its modes.
fn spell_instructions(
    face: &CardFace,
) -> impl Iterator<Item = impl Iterator<Item = &TargetFilter>> {
    face.abilities
        .iter()
        .filter(|ability| ability.kind == AbilityKind::Spell)
        .map(|ability| {
            collect_chain_effects(ability)
                .into_iter()
                .filter_map(Effect::target_filter)
        })
}

/// Whether `filter` admits a spell on the stack, not only an ability.
fn admits_spells(filter: &TargetFilter) -> bool {
    match filter {
        TargetFilter::Or { filters } | TargetFilter::And { filters } => {
            filters.iter().any(admits_spells)
        }
        TargetFilter::StackAbility { .. } | TargetFilter::Not { .. } => false,
        filter => filter.extract_in_zone() == Some(Zone::Stack),
    }
}

/// Whether everything `filter` admits is on the stack.
fn is_on_the_stack(filter: &TargetFilter) -> bool {
    match filter {
        TargetFilter::Or { filters } => filters.iter().all(is_on_the_stack),
        filter => filter.extract_in_zone() == Some(Zone::Stack),
    }
}

/// Look up the requested cards. Skips unknown names, as deck lists do.
pub fn resolve_events(
    db: &CardDatabase,
    requests: &[ScheduledEventRequest],
) -> Vec<ScheduledEvent> {
    requests
        .iter()
        .filter_map(|request| {
            let face = db.get_face_by_name(&request.card)?;
            Some(ScheduledEvent {
                after_turn: request.after_turn,
                aim: request.aim,
                timing: request.timing,
                card: Arc::new(debug_card_entry_source(db, face)),
                stage: EventStage::Waiting {
                    last_tried_turn: None,
                },
            })
        })
        .collect()
}

/// The game's events, all still to come: what the next game of a match starts with.
pub(crate) fn rearmed_events(state: &GameState) -> Vec<ScheduledEvent> {
    state
        .scheduled_events
        .iter()
        .map(|event| ScheduledEvent {
            stage: EventStage::Waiting {
                last_tried_turn: None,
            },
            ..event.clone()
        })
        .collect()
}

/// The event `card` was dealt for, from the deal on.
pub fn event_of(state: &GameState, card: ObjectId) -> Option<&ScheduledEvent> {
    state
        .scheduled_events
        .iter()
        .find(|event| match event.stage {
            EventStage::Waiting { .. } => false,
            EventStage::Dealt { card: dealt, .. } | EventStage::Played { card: dealt, .. } => {
                dealt == card
            }
        })
}

/// Whether an instruction, such as one mode of a spell, can hit what an event is aimed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// It can target it.
    Hits,
    /// It asks for a target, but can't target that.
    Misses,
    /// It asks for no target.
    Untargeted,
}

/// The reach of each mode of a dealt event card, in printed order and for the
/// face the event casts; empty for a face without modes. The seat that casts it
/// must not choose a mode that [`Reach::Misses`].
pub fn mode_reach(state: &GameState, card: ObjectId) -> Vec<Reach> {
    let Some((
        aim,
        EventStage::Dealt {
            caster,
            face,
            x,
            answers,
            ..
        }
        | EventStage::Played {
            caster,
            face,
            x,
            answers,
            ..
        },
    )) = event_of(state, card).map(|event| (event.aim, &event.stage))
    else {
        return Vec::new();
    };
    let mark = Mark::of(aim, *answers);
    let state = &*with_face(state, *caster, card, *face);
    let is_modal = state
        .objects
        .get(&card)
        .is_some_and(|object| object.modal.is_some());
    if is_modal {
        reach_of(state, *caster, card, mark, *x)
    } else {
        Vec::new()
    }
}

/// The state without the events still to come, for a seat that must not plan
/// around them.
pub(crate) fn without_waiting_events(mut state: Cow<'_, GameState>) -> Cow<'_, GameState> {
    let is_waiting = |event: &ScheduledEvent| matches!(event.stage, EventStage::Waiting { .. });
    if state.scheduled_events.iter().any(is_waiting) {
        state
            .to_mut()
            .scheduled_events
            .retain(|event| !is_waiting(event));
    }
    state
}

/// Settle the event in progress, then deal the next one if its moment has come.
/// Runs at the end of every action; a game without events returns at once.
pub(crate) fn advance(state: &mut GameState) {
    if state.scheduled_events.is_empty() {
        return;
    }
    settle_dealt_event(state);
    let Some(opening) = opening(state) else {
        return;
    };
    let this_turn = state.turn_number;
    for index in 0..state.scheduled_events.len() {
        if !is_due(state, &state.scheduled_events[index], opening) {
            continue;
        }
        if let Some(dealt) = deal(state, index, opening) {
            *state = dealt;
            return;
        }
        state.scheduled_events[index].stage = EventStage::Waiting {
            last_tried_turn: Some(this_turn),
        };
    }
}

/// Whether the opponent that holds priority is about to be dealt an answer to
/// the player's spell. It has nothing to do until the action ends and
/// [`advance`] runs, so whoever passes for idle players has to stop here.
pub(crate) fn is_answer_due(state: &GameState) -> bool {
    !state.scheduled_events.is_empty()
        && opening(state).is_some_and(|opening| {
            opening.spell.is_some()
                && state
                    .scheduled_events
                    .iter()
                    .any(|event| is_due(state, event, opening))
        })
}

/// Move a dealt event on once its card was cast or its caster's chance is over.
/// Mana dealt for it and not spent goes with it.
fn settle_dealt_event(state: &mut GameState) {
    let Some((
        index,
        EventStage::Dealt {
            caster,
            card,
            face,
            cast,
            x,
            answers,
            mana,
            last_tried_turn,
        },
    )) = state
        .scheduled_events
        .iter()
        .position(is_dealt)
        .map(|index| (index, state.scheduled_events[index].stage.clone()))
    else {
        return;
    };
    let uncast = EventStage::Waiting {
        last_tried_turn: Some(last_tried_turn),
    };
    let in_hand = state
        .objects
        .get(&card)
        .is_some_and(|object| object.zone == Zone::Hand);
    let being_cast = state
        .active_cast_announcement()
        .is_some_and(|pending| pending.object_id == card);
    let stage = if !players::is_alive(state, caster) {
        uncast
    } else if being_cast {
        return;
    } else if !in_hand {
        EventStage::Played {
            caster,
            card,
            face,
            cast,
            x,
            answers,
            turn: own_turn(state),
        }
    } else if can_still_be_cast(state, caster, answers) {
        return;
    } else {
        zones::cease_object(state, card, Zone::Hand, caster);
        uncast
    };
    take_back_mana(state, caster, &mana);
    state.scheduled_events[index].stage = stage;
    mark_changed(state);
}

/// Whether the moment `caster` was dealt a card for is not over yet.
fn can_still_be_cast(state: &GameState, caster: PlayerId, answers: Option<ObjectId>) -> bool {
    match answers {
        None => state.active_player == caster && state.phase == Phase::PreCombatMain,
        // It has priority over the spell, or a question to answer before the
        // cast begins, such as which face to cast.
        Some(spell) => {
            state.waiting_for.acting_player() == Some(caster)
                && state.stack.iter().any(|entry| entry.id == spell)
        }
    }
}

fn take_back_mana(state: &mut GameState, caster: PlayerId, mana: &[ManaPipId]) {
    let unspent = state
        .players
        .iter()
        .find(|player| player.id == caster)
        .into_iter()
        .flat_map(|player| player.mana_pool.units())
        .filter(|unit| mana.contains(&unit.pip_id))
        .map(|unit| ResolvedPoolUnitEdit {
            old: unit,
            edit: PoolUnitEdit::Lost,
        })
        .collect();
    state
        .resolve_and_apply_mana_pool_edit(caster, unspent)
        .expect("the units were just read from this pool");
}

/// A moment at which an event can be dealt, and the opponent that has it.
#[derive(Clone, Copy)]
struct Opening {
    caster: PlayerId,
    /// The player's spell on top of the stack, which the next opponent in turn
    /// order can answer. `None` in an opponent's own first main phase, with an
    /// empty stack.
    spell: Option<ObjectId>,
}

/// The opening for the opponent that holds priority, if it has one and no
/// earlier event is in progress.
fn opening(state: &GameState) -> Option<Opening> {
    let WaitingFor::Priority { player: caster } = state.waiting_for else {
        return None;
    };
    if !players::is_opponent(state, PLAYER, caster) || state.scheduled_events.iter().any(is_dealt) {
        return None;
    }
    if state.stack.is_empty() {
        return (caster == state.active_player && state.phase == Phase::PreCombatMain).then_some(
            Opening {
                caster,
                spell: None,
            },
        );
    }
    let spell = players_spell_on_top(state)?;
    (caster == players::next_player_in_turn_order(state, PLAYER)).then_some(Opening {
        caster,
        spell: Some(spell),
    })
}

/// The spell on top of the stack, if the player cast it. A copy is not a card
/// the player cast.
fn players_spell_on_top(state: &GameState) -> Option<ObjectId> {
    let top = state.stack.back()?;
    let is_spell = matches!(top.kind, StackEntryKind::Spell { .. });
    let is_a_card = state
        .objects
        .get(&top.id)
        .is_some_and(|object| object.is_represented_by_a_card());
    (is_spell && is_a_card && top.controller == PLAYER).then_some(top.id)
}

fn is_dealt(event: &ScheduledEvent) -> bool {
    matches!(event.stage, EventStage::Dealt { .. })
}

/// Whether `event` is to be tried at `opening`. On an opponent's own turn there
/// is one try a turn; for an answer, each spell that fits its aim is a new one.
fn is_due(state: &GameState, event: &ScheduledEvent, opening: Opening) -> bool {
    let EventStage::Waiting { last_tried_turn } = event.stage else {
        return false;
    };
    is_its_turn_over(state, event)
        && match (event.timing, opening.spell) {
            (EventTiming::OwnTurn, None) => last_tried_turn != Some(state.turn_number),
            (EventTiming::InResponse, Some(spell)) => match event.aim {
                EventAim::BestTarget => true,
                EventAim::Commander => is_players_commander(state, &spell),
            },
            (EventTiming::OwnTurn, Some(_)) | (EventTiming::InResponse, None) => false,
        }
}

/// Whether the player's turn the event waits for is over.
fn is_its_turn_over(state: &GameState, event: &ScheduledEvent) -> bool {
    own_turn(state) > event.after_turn
        || (own_turn(state) == event.after_turn && state.active_player != PLAYER)
}

/// The number of the player's own latest turn.
pub(crate) fn own_turn(state: &GameState) -> u32 {
    state
        .players
        .iter()
        .find(|player| player.id == PLAYER)
        .map_or(0, |player| player.turns_taken)
}

/// The state with the event's card in the caster's hand and its cost in their
/// pool, or `None` if the card can't be cast now or has nothing to hit. Works
/// on a copy, so a failed try leaves no trace.
fn deal(state: &GameState, index: usize, opening: Opening) -> Option<GameState> {
    let event = &state.scheduled_events[index];
    let caster = opening.caster;
    let mark = Mark::of(event.aim, opening.spell);
    let mut trial = state.clone();
    let card = materialize_debug_card(
        &mut trial,
        &event.card,
        caster,
        None,
        false,
        DebugCardCreationKind::Card,
        Zone::Hand,
    );
    layers::flush_layers(&mut trial);

    let face = face_to_cast(&trial, caster, card, mark, event.after_turn);
    let (cast, payment) = {
        let view = with_face(&trial, caster, card, face);
        let cast = cast_decision(&view, card, mark);
        let cost = match cast {
            AlternativeCastDecision::Normal => casting::effective_spell_cost(&view, caster, card),
            AlternativeCastDecision::Alternative => casting::effective_spell_cost_for_variant(
                &view,
                caster,
                card,
                CastingVariant::Overload,
            ),
        }?;
        (cast, Payment::of(&cost, event.after_turn)?)
    };
    let mana = payment
        .units
        .into_iter()
        .filter_map(|unit| trial.add_mana_to_pool(caster, unit))
        .map(|unit| unit.pip_id)
        .collect();

    let is_ready = {
        let view = with_face(&trial, caster, card, face);
        let has_a_mark = match cast {
            AlternativeCastDecision::Normal => can_hit(&view, caster, card, mark, payment.x),
            // An overloaded spell has no targets.
            AlternativeCastDecision::Alternative => true,
        };
        has_a_mark && casting::can_cast_object_now(&view, caster, card)
    };
    if !is_ready {
        return None;
    }
    trial.scheduled_events[index].stage = EventStage::Dealt {
        caster,
        card,
        face,
        cast,
        x: payment.x,
        answers: opening.spell,
        mana,
        last_tried_turn: state.turn_number,
    };
    mark_changed(&mut trial);
    Some(trial)
}

/// What the card of an event has to hit.
#[derive(Clone, Copy)]
enum Mark {
    /// Something of the player's, or the player.
    Anything,
    /// The player's commander on the battlefield.
    Commander,
    /// The spell the event answers.
    Spell(ObjectId),
}

impl Mark {
    fn of(aim: EventAim, answers: Option<ObjectId>) -> Self {
        match (answers, aim) {
            (Some(spell), EventAim::BestTarget | EventAim::Commander) => Self::Spell(spell),
            (None, EventAim::BestTarget) => Self::Anything,
            (None, EventAim::Commander) => Self::Commander,
        }
    }
}

/// The front face, unless the event has one thing to hit, that face can't target
/// it, and the card has another castable face that does ask for a target. Then
/// only that face will do: whether it can hit the mark decides if the event
/// waits.
fn face_to_cast(
    state: &GameState,
    caster: PlayerId,
    card: ObjectId,
    mark: Mark,
    x: u32,
) -> EventFace {
    match mark {
        Mark::Anything => EventFace::Front,
        Mark::Commander | Mark::Spell(_) => {
            let reach = |state: &GameState| reach_of(state, caster, card, mark, x);
            let other_face_targets = || {
                casting::with_other_spell_face_chosen(state, caster, card).is_some_and(|other| {
                    reach(&other)
                        .iter()
                        .any(|reach| *reach != Reach::Untargeted)
                })
            };
            if !reach(state).contains(&Reach::Hits) && other_face_targets() {
                EventFace::Other
            } else {
                EventFace::Front
            }
        }
    }
}

/// The state in which `card` shows the face the event casts, whether or not its
/// caster has been asked for the face yet.
fn with_face(
    state: &GameState,
    caster: PlayerId,
    card: ObjectId,
    face: EventFace,
) -> Cow<'_, GameState> {
    match face {
        EventFace::Front => Cow::Borrowed(state),
        EventFace::Other => casting::with_other_spell_face_chosen(state, caster, card)
            .map_or(Cow::Borrowed(state), Cow::Owned),
    }
}

/// Overload hits everything the player has, so it is the cast to take unless
/// the event has one thing to hit.
fn cast_decision(state: &GameState, card: ObjectId, mark: Mark) -> AlternativeCastDecision {
    let has_overload = state.objects[&card]
        .keywords
        .iter()
        .any(|keyword| matches!(keyword, Keyword::Overload(_)));
    match mark {
        Mark::Anything if has_overload => AlternativeCastDecision::Alternative,
        Mark::Anything | Mark::Commander | Mark::Spell(_) => AlternativeCastDecision::Normal,
    }
}

/// Whether the castable `card` can hit what the event is aimed at.
fn can_hit(state: &GameState, caster: PlayerId, card: ObjectId, mark: Mark, x: u32) -> bool {
    let slots = casting::legal_target_slots_for_castable_spell(state, card);
    if !slots.is_empty() {
        return any_slot_fits(state, &slots, mark);
    }
    // Either the spell has no targets, or another choice comes before them: a
    // mode, X, an extra cost or another way to cast it.
    let reach = reach_of(state, caster, card, mark, x);
    if reach.iter().any(|reach| *reach != Reach::Untargeted) {
        return reach.contains(&Reach::Hits);
    }
    match mark {
        Mark::Anything => true,
        Mark::Commander => state
            .battlefield
            .iter()
            .any(|id| is_players_commander(state, id)),
        Mark::Spell(_) => false,
    }
}

/// The reach of each mode of the face of `card` that is up, or of its whole text
/// if it has no modes, cast by `caster` for its normal cost with this `x`.
fn reach_of(state: &GameState, caster: PlayerId, card: ObjectId, mark: Mark, x: u32) -> Vec<Reach> {
    let object = &state.objects[&card];
    let instructions = if object.modal.is_some() {
        modal_spell_mode_abilities(object)
    } else {
        Vec::from_iter(casting::combined_spell_ability_def(object))
    };
    instructions
        .iter()
        .map(|instruction| {
            let mut ability = build_resolved_from_def(instruction, card, caster);
            if ability_target_legality_needs_chosen_x(&ability, instruction.distribute.as_ref()) {
                ability.set_chosen_x_recursive(x);
            }
            match build_target_slots(state, &ability) {
                Ok(slots) if any_slot_fits(state, &slots, mark) => Reach::Hits,
                Ok(slots) if slots.is_empty() && !lacks_targets(&ability, mark) => {
                    Reach::Untargeted
                }
                // An error means that a target it needs doesn't exist.
                Ok(_) | Err(_) => Reach::Misses,
            }
        })
        .collect()
}

/// Whether an `ability` that asks for no target now does have targets: "up to two
/// targets" while there is nothing to target or, if only one thing will do, a
/// target that is chosen later, by a "when you do".
fn lacks_targets(ability: &ResolvedAbility, mark: Mark) -> bool {
    match mark {
        Mark::Anything => can_do_without_targets(ability),
        Mark::Commander | Mark::Spell(_) => chain_has_potential_target_sink(ability),
    }
}

/// Whether some instruction of `ability` has targets but may be left without.
fn can_do_without_targets(ability: &ResolvedAbility) -> bool {
    (ability.targeting_is_optional() && chain_has_potential_target_sink(ability))
        || ability
            .child_links()
            .any(|(_, child)| can_do_without_targets(child))
}

fn any_slot_fits(state: &GameState, slots: &[TargetSelectionSlot], mark: Mark) -> bool {
    slots
        .iter()
        .flat_map(|slot| &slot.legal_targets)
        .any(|target| match (mark, target) {
            (Mark::Commander, TargetRef::Object(id)) => is_players_commander(state, id),
            (Mark::Spell(spell), TargetRef::Object(id)) => *id == spell,
            (Mark::Commander | Mark::Spell(_), TargetRef::Player(_)) => false,
            (Mark::Anything, TargetRef::Object(id)) => state
                .objects
                .get(id)
                .is_some_and(|object| object.controller == PLAYER),
            (Mark::Anything, TargetRef::Player(player)) => *player == PLAYER,
        })
}

/// Whether `id` is what an event about the commander is aimed at.
pub fn is_players_commander(state: &GameState, id: &ObjectId) -> bool {
    state.objects.get(id).is_some_and(|object| {
        object.is_commander && object.owner == PLAYER && object.is_phased_in()
    })
}

/// The exact mana for a cost, and the X it pays for.
struct Payment {
    units: Vec<ManaUnit>,
    x: u32,
}

impl Payment {
    /// X is as large as it would be with one mana per turn number, and at least
    /// one. A cost without X answers any X elsewhere on the card with the turn
    /// number. `None` for a cost that still stands for another one.
    fn of(cost: &ManaCost, after_turn: u32) -> Option<Self> {
        let (shards, generic) = match cost {
            ManaCost::NoCost => (&[] as &[ManaCostShard], 0),
            ManaCost::Cost { shards, generic } => (shards.as_slice(), *generic),
            ManaCost::SelfManaCost
            | ManaCost::SelfManaValue
            | ManaCost::SelfManaCostReduced { .. } => return None,
        };
        let (x_symbols, fixed): (Vec<ManaCostShard>, Vec<ManaCostShard>) = shards
            .iter()
            .copied()
            .partition(|shard| *shard == ManaCostShard::X);
        let rest = fixed.len() as u32 + generic;
        let x = after_turn
            .saturating_sub(rest)
            .checked_div(x_symbols.len() as u32)
            .map_or(after_turn, |x| x.max(1));

        let mut units: Vec<_> = fixed.into_iter().map(mana_for).collect();
        // Some cards take only their own color for X; none refuse it.
        let x_color = units
            .iter()
            .map(|unit| unit.color)
            .find(|color| *color != ManaType::Colorless)
            .unwrap_or(ManaType::Colorless);
        let for_x = x_symbols.len() * x as usize;
        units.extend(std::iter::repeat_n(plain_mana(x_color), for_x));
        units.extend(std::iter::repeat_n(
            plain_mana(ManaType::Colorless),
            generic as usize,
        ));
        Some(Self { units, x })
    }
}

fn plain_mana(color: ManaType) -> ManaUnit {
    ManaUnit::new(color, ObjectId(0), false, Vec::new())
}

/// One mana that pays for `shard`: its color, or its first color if it has more.
fn mana_for(shard: ManaCostShard) -> ManaUnit {
    let color = ManaColor::ALL
        .into_iter()
        .find(|color| shard.contributes_to(*color))
        .map_or(ManaType::Colorless, ManaType::from);
    let mut unit = ManaUnit::new(color, ObjectId(0), shard == ManaCostShard::Snow, Vec::new());
    unit.source_could_produce_two_or_more_colors = shard == ManaCostShard::TwoOrMoreColorSource;
    unit
}

/// A hand and a pool changed outside of any action's events.
fn mark_changed(state: &mut GameState) {
    state.settle_witness = SettleWitness::default();
    layers::mark_layers_full(state);
    public_state::mark_public_state_all_dirty(state);
}
