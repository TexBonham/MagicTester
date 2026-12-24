//! Scheduled events: after a turn the player picked, an opponent casts a chosen card.
//!
//! A practice tool for solo games, not a rule of Magic, so nothing in this
//! module carries a rule number. When an event is due, the next opponent finds
//! the real card in its hand and exactly the card's cost in its mana pool as it
//! gets to act in its first main phase. Everything after that is an ordinary
//! cast: the opponent's seat casts the card, the player can respond, and the
//! spell resolves or is countered. This module deals the card, takes back one
//! that was not cast, and records how far each event has come.

use std::borrow::Cow;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::analysis::deck_signals::ability_chain::collect_chain_effects;
use crate::database::CardDatabase;
use crate::types::ability::{AbilityKind, Effect, TargetFilter, TargetRef};
use crate::types::actions::{AlternativeCastDecision, DebugCardCreationKind};
use crate::types::card::CardFace;
use crate::types::game_state::{
    CastingVariant, GameState, SettleWitness, TargetSelectionSlot, WaitingFor,
};
use crate::types::identifiers::ObjectId;
use crate::types::keywords::Keyword;
use crate::types::mana::{ManaColor, ManaCost, ManaCostShard, ManaPipId, ManaType, ManaUnit};
use crate::types::phase::Phase;
use crate::types::player::PlayerId;
use crate::types::resolved_commands::{PoolUnitEdit, ResolvedPoolUnitEdit};
use crate::types::scheduled_event::{
    EventAim, EventFace, EventStage, ScheduledEvent, ScheduledEventRequest,
};
use crate::types::zones::Zone;

use super::ability_utils::{
    ability_target_legality_needs_chosen_x, build_resolved_from_def, build_target_slots,
    chain_has_potential_target_sink, modal_spell_mode_abilities,
};
use super::engine_debug::{debug_card_entry_source, materialize_debug_card};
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
    /// Its target is a spell or ability on the stack, and an event is cast
    /// while the stack is empty.
    OnlyAnswersSpells,
}

pub fn check_event_card(db: &CardDatabase, name: &str) -> EventCardCheck {
    let Some(face) = db.get_face_by_name(name) else {
        return EventCardCheck::Unknown;
    };
    if face.mana_cost == ManaCost::NoCost {
        EventCardCheck::CannotBeCast
    } else if only_answers_spells(face) {
        EventCardCheck::OnlyAnswersSpells
    } else if !coverage::card_face_gaps(face).is_empty() {
        EventCardCheck::MayPlayWrongly
    } else {
        EventCardCheck::Ready
    }
}

/// The requested cards that can never be cast as events. Whoever starts a game
/// refuses the list and names these.
pub fn unplayable_event_cards(
    db: &CardDatabase,
    requests: &[ScheduledEventRequest],
) -> Vec<String> {
    requests
        .iter()
        .filter(|request| match check_event_card(db, &request.card) {
            EventCardCheck::Ready | EventCardCheck::MayPlayWrongly => false,
            EventCardCheck::Unknown
            | EventCardCheck::CannotBeCast
            | EventCardCheck::OnlyAnswersSpells => true,
        })
        .map(|request| request.card.clone())
        .collect()
}

/// Whether casting `face` needs something on the stack to target. A modal card
/// needs it only if every mode does; any other card has to follow each of its
/// instructions.
fn only_answers_spells(face: &CardFace) -> bool {
    let mut spell_targets = face
        .abilities
        .iter()
        .filter(|ability| ability.kind == AbilityKind::Spell)
        .map(|ability| {
            collect_chain_effects(ability)
                .into_iter()
                .filter_map(Effect::target_filter)
                .any(is_on_the_stack)
        })
        .peekable();
    if face.modal.is_some() {
        spell_targets.peek().is_some() && spell_targets.all(|on_the_stack| on_the_stack)
    } else {
        spell_targets.any(|on_the_stack| on_the_stack)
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
            caster, face, x, ..
        }
        | EventStage::Played {
            caster, face, x, ..
        },
    )) = event_of(state, card).map(|event| (event.aim, &event.stage))
    else {
        return Vec::new();
    };
    let state = &*with_face(state, *caster, card, *face);
    let is_modal = state
        .objects
        .get(&card)
        .is_some_and(|object| object.modal.is_some());
    if is_modal {
        reach_of(state, *caster, card, aim, *x)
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
    let Some(caster) = open_caster(state) else {
        return;
    };
    let this_turn = state.turn_number;
    while let Some(index) = next_due_event(state) {
        if let Some(dealt) = deal(state, index, caster) {
            *state = dealt;
            return;
        }
        state.scheduled_events[index].stage = EventStage::Waiting {
            last_tried_turn: Some(this_turn),
        };
    }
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
            turn: own_turn(state),
        }
    } else if state.active_player == caster && state.phase == Phase::PreCombatMain {
        return;
    } else {
        zones::cease_object(state, card, Zone::Hand, caster);
        uncast
    };
    take_back_mana(state, caster, &mana);
    state.scheduled_events[index].stage = stage;
    mark_changed(state);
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

/// The opponent an event can be dealt to now: it can act in its own first main
/// phase, with an empty stack and no earlier event in progress.
fn open_caster(state: &GameState) -> Option<PlayerId> {
    let WaitingFor::Priority { player } = state.waiting_for else {
        return None;
    };
    (player == state.active_player
        && state.phase == Phase::PreCombatMain
        && state.stack.is_empty()
        && !state.scheduled_events.iter().any(is_dealt)
        && players::is_opponent(state, PLAYER, player))
    .then_some(player)
}

fn is_dealt(event: &ScheduledEvent) -> bool {
    matches!(event.stage, EventStage::Dealt { .. })
}

/// The first event in the list that is due and was not tried this turn.
fn next_due_event(state: &GameState) -> Option<usize> {
    state
        .scheduled_events
        .iter()
        .position(|event| match event.stage {
            EventStage::Waiting { last_tried_turn } => {
                last_tried_turn != Some(state.turn_number) && is_due(state, event)
            }
            EventStage::Dealt { .. } | EventStage::Played { .. } => false,
        })
}

/// Whether the player's turn the event waits for is over.
fn is_due(state: &GameState, event: &ScheduledEvent) -> bool {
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

/// The state with the event's card in `caster`'s hand and its cost in their
/// pool, or `None` if the card can't be cast now or has nothing to hit. Works
/// on a copy, so a failed try leaves no trace.
fn deal(state: &GameState, index: usize, caster: PlayerId) -> Option<GameState> {
    let event = &state.scheduled_events[index];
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

    let face = face_to_cast(&trial, caster, card, event);
    let (cast, payment) = {
        let view = with_face(&trial, caster, card, face);
        let cast = cast_decision(&view, card, event.aim);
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
            AlternativeCastDecision::Normal => can_hit(&view, caster, card, event.aim, payment.x),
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
        mana,
        last_tried_turn: state.turn_number,
    };
    mark_changed(&mut trial);
    Some(trial)
}

/// The front face, unless the event is for the commander, that face can't target
/// it, and the card has another castable face that does ask for a target. Then
/// only that face will do: whether it can hit the commander decides if the event
/// waits.
fn face_to_cast(
    state: &GameState,
    caster: PlayerId,
    card: ObjectId,
    event: &ScheduledEvent,
) -> EventFace {
    match event.aim {
        EventAim::BestTarget => EventFace::Front,
        EventAim::Commander => {
            let reach =
                |state: &GameState| reach_of(state, caster, card, event.aim, event.after_turn);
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
/// the event is about the commander alone.
fn cast_decision(state: &GameState, card: ObjectId, aim: EventAim) -> AlternativeCastDecision {
    let has_overload = state.objects[&card]
        .keywords
        .iter()
        .any(|keyword| matches!(keyword, Keyword::Overload(_)));
    match aim {
        EventAim::BestTarget if has_overload => AlternativeCastDecision::Alternative,
        EventAim::BestTarget | EventAim::Commander => AlternativeCastDecision::Normal,
    }
}

/// Whether the castable `card` can hit what the event is aimed at.
fn can_hit(state: &GameState, caster: PlayerId, card: ObjectId, aim: EventAim, x: u32) -> bool {
    let slots = casting::legal_target_slots_for_castable_spell(state, card);
    if !slots.is_empty() {
        return any_slot_fits(state, &slots, aim);
    }
    // Either the spell has no targets, or another choice comes before them: a
    // mode, X, an extra cost or another way to cast it.
    let reach = reach_of(state, caster, card, aim, x);
    if reach.iter().any(|reach| *reach != Reach::Untargeted) {
        return reach.contains(&Reach::Hits);
    }
    match aim {
        EventAim::Commander => state
            .battlefield
            .iter()
            .any(|id| is_players_commander(state, id)),
        EventAim::BestTarget => true,
    }
}

/// The reach of each mode of the face of `card` that is up, or of its whole text
/// if it has no modes, cast by `caster` for its normal cost with this `x`.
fn reach_of(
    state: &GameState,
    caster: PlayerId,
    card: ObjectId,
    aim: EventAim,
    x: u32,
) -> Vec<Reach> {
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
                Ok(slots) if any_slot_fits(state, &slots, aim) => Reach::Hits,
                // "Up to two targets" has no slots either while there is nothing to target.
                Ok(slots) if slots.is_empty() && !chain_has_potential_target_sink(&ability) => {
                    Reach::Untargeted
                }
                // An error means that a target it needs doesn't exist.
                Ok(_) | Err(_) => Reach::Misses,
            }
        })
        .collect()
}

fn any_slot_fits(state: &GameState, slots: &[TargetSelectionSlot], aim: EventAim) -> bool {
    slots
        .iter()
        .flat_map(|slot| &slot.legal_targets)
        .any(|target| match (aim, target) {
            (EventAim::Commander, TargetRef::Object(id)) => is_players_commander(state, id),
            (EventAim::Commander, TargetRef::Player(_)) => false,
            (EventAim::BestTarget, TargetRef::Object(id)) => state
                .objects
                .get(id)
                .is_some_and(|object| object.controller == PLAYER),
            (EventAim::BestTarget, TargetRef::Player(player)) => *player == PLAYER,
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
