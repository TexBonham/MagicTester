//! CR 700.3 + CR 608: Pile-separation primitive — partition objects into two
//! piles, another player chooses one, sub-effect applies.
//!
//! Per CR 700.3b, a pile is not a `GameObject`; it is a transient
//! `im::Vector<ObjectId>` ledger that lives on the [`WaitingFor`] until the
//! chooser picks a side. Per CR 700.3c, partitioned objects do not leave
//! their zone during the partition/choice steps — only the final sub-effect
//! acts on them. Per CR 700.3a the partition is exhaustive and disjoint
//! (pile B is derived as `eligible \ pile_a`) and per CR 700.3d either pile
//! may be empty.
//!
//! This module follows the Vote interactive-queue pattern: build an
//! APNAP-ordered subject queue, park on a dedicated `WaitingFor` for the
//! first subject, and process advance/transition in
//! `engine_resolution_choices.rs`. The chosen-pile sub-effect is fanned out
//! from the choice handler.

pub(crate) mod private_library;

use crate::game::players::apnap_order_from;
use crate::types::ability::{
    AbilityDefinition, Effect, EffectError, EffectKind, LibraryTopDisclosure, PileChooser,
    PileSeparator, PileSource, PlayerScope, ResolvedAbility, SubAbilityLink, TargetFilter,
    TargetRef, VoterScope,
};
use crate::types::events::GameEvent;
use crate::types::game_state::{
    DecidedPile, GameState, PileElectionPurpose, PileResult, PileSide, WaitingFor,
};
use crate::types::identifiers::ObjectId;
use crate::types::player::PlayerId;

/// CR 700.3 + CR 101.4: Initiate a pile-separation effect. Dispatches on
/// `pile_source` to either the battlefield path (Make an Example) or the
/// revealed-from-library-top path (Fact or Fiction).
pub fn resolve(
    state: &mut GameState,
    ability: &ResolvedAbility,
    events: &mut Vec<GameEvent>,
) -> Result<(), EffectError> {
    let Effect::SeparateIntoPiles {
        partition_subject,
        separator,
        pile_chooser,
        pile_faces,
        object_filter,
        chooser,
        chosen_pile_effect,
        pile_source,
        unchosen_pile_effect,
    } = &ability.effect
    else {
        return Err(EffectError::InvalidParam(
            "separate_piles::resolve called with non-SeparateIntoPiles effect".into(),
        ));
    };

    if let (
        PileSource::RevealedFromLibraryTop {
            count,
            disclosure: LibraryTopDisclosure::LookedAtBySeparator,
        },
        Some(crate::types::ability::PileFaceAssignment::FaceDownFirst),
        Some(separator),
        Some(chooser),
        Some(other),
    ) = (
        pile_source,
        pile_faces,
        separator,
        pile_chooser,
        unchosen_pile_effect,
    ) {
        return private_library::begin(
            state,
            ability,
            *count,
            separator,
            *chooser,
            chosen_pile_effect,
            other,
        );
    }

    if pile_faces.is_some() {
        return Err(EffectError::InvalidParam(
            "private library pile resolution is unavailable".into(),
        ));
    }

    let controller = ability.controller;
    let chooser_id = resolve_chooser(state, ability, chooser.clone()).unwrap_or(controller);
    if separator.is_some() || pile_chooser.is_some() {
        return match (separator, pile_chooser, pile_source) {
            // "Separate all permanents target player controls into two piles. That player
            // sacrifices all permanents in the pile of their choice."
            (
                Some(PileSeparator::Controller),
                Some(PileChooser::SeparatedPlayer),
                PileSource::Battlefield,
            ) => {
                separate_a_players_objects(state, ability, events, object_filter);
                Ok(())
            }
            // "... and separate them into two piles. An opponent chooses one of those piles."
            (Some(PileSeparator::Controller), Some(PileChooser::ElectedOpponent), source) => {
                let cards = match source {
                    PileSource::RevealedFromLibraryTop { count, .. } => {
                        reveal_library_top(state, controller, *count, events)
                    }
                    PileSource::ExiledThisWay => exiled_this_way(state, ability.source_id),
                    PileSource::Battlefield => {
                        return Err(EffectError::InvalidParam(
                            "no pile of permanents is chosen by an elected opponent".into(),
                        ));
                    }
                };
                separate_for_an_opponent(state, ability, events, cards);
                Ok(())
            }
            _ => Err(EffectError::InvalidParam(
                "unsupported combination of pile roles".into(),
            )),
        };
    }

    match pile_source {
        PileSource::Battlefield => resolve_battlefield(
            state,
            ability,
            events,
            partition_subject,
            object_filter,
            chooser_id,
            chosen_pile_effect,
            unchosen_pile_effect,
        ),
        PileSource::RevealedFromLibraryTop {
            count,
            disclosure: LibraryTopDisclosure::Revealed,
        } => resolve_revealed_from_library_top(
            state,
            ability,
            events,
            *count,
            chooser_id,
            chosen_pile_effect,
            unchosen_pile_effect,
        ),
        PileSource::RevealedFromLibraryTop {
            disclosure: LibraryTopDisclosure::LookedAtBySeparator,
            ..
        } => Err(EffectError::InvalidParam(
            "private library pile resolution is unavailable".into(),
        )),
        PileSource::ExiledThisWay => resolve_exiled_this_way(
            state,
            ability,
            events,
            chooser_id,
            chosen_pile_effect,
            unchosen_pile_effect,
        ),
    }
}

/// CR 700.3 + CR 700.3c: Battlefield pile source — the Make an Example path.
#[allow(clippy::too_many_arguments)]
fn resolve_battlefield(
    state: &mut GameState,
    ability: &ResolvedAbility,
    events: &mut Vec<GameEvent>,
    partition_subject: &VoterScope,
    object_filter: &crate::types::ability::TargetFilter,
    chooser_id: PlayerId,
    chosen_pile_effect: &crate::types::ability::AbilityDefinition,
    unchosen_pile_effect: &Option<Box<crate::types::ability::AbilityDefinition>>,
) -> Result<(), EffectError> {
    let controller = ability.controller;

    // CR 101.4: APNAP order starting at the active player; CR 800.4f drops
    // eliminated players.
    let subjects: Vec<PlayerId> = apnap_order_from(state, None, controller)
        .into_iter()
        .filter(|pid| match partition_subject {
            // CR 800.4g: `EachOpponent` excludes the controller.
            VoterScope::EachOpponent | VoterScope::AnOpponent => *pid != controller,
            VoterScope::AllPlayers => true,
            VoterScope::ControllerLabels => false,
        })
        .collect();

    // CR 700.3 + CR 700.3c: Compute each subject's eligible objects.
    let ctx = crate::game::filter::FilterContext::from_ability(ability);
    let mut subject_pools: Vec<(PlayerId, crate::im::Vector<ObjectId>)> = subjects
        .into_iter()
        .map(|pid| {
            let pool: crate::im::Vector<ObjectId> = state
                .battlefield
                .iter()
                .copied()
                .filter(|id| {
                    state.objects.get(id).is_some_and(|obj| {
                        obj.controller == pid
                            && !obj.is_emblem
                            && crate::game::filter::matches_target_filter(
                                state,
                                *id,
                                object_filter,
                                &ctx,
                            )
                    })
                })
                .collect();
            (pid, pool)
        })
        .collect();

    // CR 700.3d: Subjects with zero eligible objects are recorded as empty
    // partitions and skipped.
    let mut completed: crate::im::Vector<PileResult> = crate::im::Vector::new();
    while let Some((pid, pool)) = subject_pools.first() {
        if pool.is_empty() {
            completed.push_back(PileResult {
                subject: *pid,
                pile_a: crate::im::Vector::new(),
                pile_b: crate::im::Vector::new(),
            });
            subject_pools.remove(0);
        } else {
            break;
        }
    }

    if subject_pools.is_empty() {
        events.push(GameEvent::EffectResolved {
            kind: EffectKind::SeparateIntoPiles,
            source_id: ability.source_id,
            subject: None,
        });
        return Ok(());
    }

    let (first_subject, first_pool) = subject_pools.remove(0);
    let remaining_subjects: crate::im::Vector<(PlayerId, crate::im::Vector<ObjectId>)> =
        subject_pools.into_iter().collect();

    state.set_waiting_for(WaitingFor::SeparatePilesPartition {
        player: first_subject,
        eligible: first_pool,
        remaining_subjects,
        completed,
        chooser: crate::types::game_state::PileChooserRole::Seat(chooser_id),
        chosen_pile_effect: Box::new(chosen_pile_effect.clone()),
        unchosen_pile_effect: unchosen_pile_effect.clone(),
        source_id: ability.source_id,
        pile_source: PileSource::Battlefield,
    });

    Ok(())
}

/// CR 700.3 + CR 608.2d: RevealedFromLibraryTop pile source — the Fact or Fiction
/// path. Reveal top N cards, an opponent separates them into two piles, controller
/// chooses one pile.
#[allow(clippy::too_many_arguments)]
fn resolve_revealed_from_library_top(
    state: &mut GameState,
    ability: &ResolvedAbility,
    events: &mut Vec<GameEvent>,
    count: u32,
    chooser_id: PlayerId,
    chosen_pile_effect: &crate::types::ability::AbilityDefinition,
    unchosen_pile_effect: &Option<Box<crate::types::ability::AbilityDefinition>>,
) -> Result<(), EffectError> {
    let controller = ability.controller;
    let revealed_ids = reveal_library_top(state, controller, count, events);
    if revealed_ids.is_empty() {
        events.push(nothing_to_separate(ability));
        return Ok(());
    }

    // CR 608.2d + CR 700.3: "An opponent" — the controller chooses which opponent
    // performs the partition. With a single opponent the choice is trivial. A CHOICE,
    // not a target (CR 115.10a): existence authority only, no targeting exclusions.
    // `p.id != controller` stays — opponent SCOPE, not legality.
    let candidates: Vec<PlayerId> = state
        .players
        .iter()
        .filter(|p| {
            p.id != controller && crate::game::players::player_exists_for_choice(state, p.id)
        })
        .map(|p| p.id)
        .collect();

    let eligible: crate::im::Vector<ObjectId> = revealed_ids.into_iter().collect();

    let ps = PileSource::RevealedFromLibraryTop {
        count,
        disclosure: Default::default(),
    };
    if candidates.len() >= 2 {
        // Multiplayer: surface a choice prompt for the controller.
        state.set_waiting_for(WaitingFor::SeparatePilesChooseOpponent {
            purpose: None,
            player: controller,
            candidates,
            eligible,
            chooser: chooser_id,
            chosen_pile_effect: Box::new(chosen_pile_effect.clone()),
            unchosen_pile_effect: unchosen_pile_effect.clone(),
            source_id: ability.source_id,
            pile_source: ps,
        });
    } else {
        // Two-player game: single opponent, no decision needed.
        let partitioner = candidates.into_iter().next().unwrap_or(controller);
        state.set_waiting_for(WaitingFor::SeparatePilesPartition {
            player: partitioner,
            eligible,
            remaining_subjects: crate::im::Vector::new(),
            completed: crate::im::Vector::new(),
            chooser: crate::types::game_state::PileChooserRole::Seat(chooser_id),
            chosen_pile_effect: Box::new(chosen_pile_effect.clone()),
            unchosen_pile_effect: unchosen_pile_effect.clone(),
            source_id: ability.source_id,
            pile_source: ps,
        });
    }

    Ok(())
}

fn nothing_to_separate(ability: &ResolvedAbility) -> GameEvent {
    GameEvent::EffectResolved {
        kind: EffectKind::SeparateIntoPiles,
        source_id: ability.source_id,
        subject: None,
    }
}

/// CR 701.20a + CR 609.3: reveal the top `count` cards of `player`'s library, or as many as
/// there are.
fn reveal_library_top(
    state: &mut GameState,
    player: PlayerId,
    count: u32,
    events: &mut Vec<GameEvent>,
) -> Vec<ObjectId> {
    let revealed_ids: Vec<ObjectId> = state
        .library_of(player)
        .iter()
        .take(count as usize)
        .copied()
        .collect();
    if revealed_ids.is_empty() {
        return revealed_ids;
    }
    for &card_id in &revealed_ids {
        state.revealed_cards.insert(card_id);
    }
    state.last_revealed_ids = revealed_ids.clone();
    let card_names: Vec<String> = revealed_ids
        .iter()
        .filter_map(|id| state.objects.get(id).map(|o| o.name.clone()))
        .collect();
    events.push(GameEvent::CardsRevealed {
        player,
        occurrences: state.disclosed_occurrences(&revealed_ids),
        card_ids: revealed_ids.clone(),
        card_names,
    });
    revealed_ids
}

/// CR 607.2a: the cards that the preceding exile instruction of `source_id` exiled.
fn exiled_this_way(state: &GameState, source_id: ObjectId) -> Vec<ObjectId> {
    crate::game::players::linked_exile_cards_for_source(state, source_id)
        .iter()
        .map(|entry| entry.exiled_id)
        .collect()
}

/// CR 700.3 + CR 608.2d: the controller separates the permanents of the player the
/// instruction targets, and that player chooses the pile.
fn separate_a_players_objects(
    state: &mut GameState,
    ability: &ResolvedAbility,
    events: &mut Vec<GameEvent>,
    object_filter: &TargetFilter,
) {
    let ctx = crate::game::filter::FilterContext::from_ability(ability);
    let eligible: crate::im::Vector<ObjectId> = state
        .battlefield
        .iter()
        .copied()
        .filter(|id| crate::game::filter::matches_target_filter(state, *id, object_filter, &ctx))
        .collect();
    let subject = eligible
        .front()
        .and_then(|id| state.objects.get(id))
        .map(|object| object.controller);
    match subject {
        Some(subject) => ask_controller_to_separate(state, ability, eligible, subject),
        None => events.push(nothing_to_separate(ability)),
    }
}

/// CR 700.3 + CR 608.2d: the controller separates `cards`, and an opponent of their choice
/// chooses a pile. Nothing happens between the two decisions of the controller, so the opponent
/// is named first and the separation can say who will choose.
fn separate_for_an_opponent(
    state: &mut GameState,
    ability: &ResolvedAbility,
    events: &mut Vec<GameEvent>,
    cards: Vec<ObjectId>,
) {
    let candidates = crate::game::players::choosable_opponents(state, ability.controller);
    let eligible: crate::im::Vector<ObjectId> = cards.into_iter().collect();
    if eligible.is_empty() {
        events.push(nothing_to_separate(ability));
        return;
    }
    match candidates.as_slice() {
        [] => events.push(nothing_to_separate(ability)),
        [opponent] => ask_controller_to_separate(state, ability, eligible, *opponent),
        _ => {
            let Some((chosen_pile_effect, unchosen_pile_effect, pile_source)) =
                pile_effects(ability)
            else {
                return;
            };
            state.set_waiting_for(WaitingFor::SeparatePilesChooseOpponent {
                purpose: Some(PileElectionPurpose::Chooser),
                player: ability.controller,
                candidates,
                eligible,
                chooser: ability.controller,
                chosen_pile_effect,
                unchosen_pile_effect,
                source_id: ability.source_id,
                pile_source,
            });
        }
    }
}

type PileEffects = (
    Box<AbilityDefinition>,
    Option<Box<AbilityDefinition>>,
    PileSource,
);

fn pile_effects(ability: &ResolvedAbility) -> Option<PileEffects> {
    let Effect::SeparateIntoPiles {
        chosen_pile_effect,
        unchosen_pile_effect,
        pile_source,
        ..
    } = &ability.effect
    else {
        return None;
    };
    Some((
        chosen_pile_effect.clone(),
        unchosen_pile_effect.clone(),
        *pile_source,
    ))
}

fn ask_controller_to_separate(
    state: &mut GameState,
    ability: &ResolvedAbility,
    eligible: crate::im::Vector<ObjectId>,
    chooser: PlayerId,
) {
    let Some((chosen_pile_effect, unchosen_pile_effect, pile_source)) = pile_effects(ability)
    else {
        return;
    };
    state.set_waiting_for(WaitingFor::SeparatePilesPartition {
        player: ability.controller,
        eligible,
        remaining_subjects: crate::im::Vector::new(),
        completed: crate::im::Vector::new(),
        chooser: crate::types::game_state::PileChooserRole::Seat(chooser),
        chosen_pile_effect,
        unchosen_pile_effect,
        source_id: ability.source_id,
        pile_source,
    });
}

/// CR 700.3 + CR 607.2a: ExiledThisWay pile source — the Boneyard Parley
/// path. The eligible set is derived from `exile_links` keyed on the
/// ability's source, which were populated by the preceding exile instruction
/// in the same resolution chain.
fn resolve_exiled_this_way(
    state: &mut GameState,
    ability: &ResolvedAbility,
    events: &mut Vec<GameEvent>,
    chooser_id: PlayerId,
    chosen_pile_effect: &crate::types::ability::AbilityDefinition,
    unchosen_pile_effect: &Option<Box<crate::types::ability::AbilityDefinition>>,
) -> Result<(), EffectError> {
    let controller = ability.controller;

    let eligible: crate::im::Vector<ObjectId> = exiled_this_way(state, ability.source_id)
        .into_iter()
        .collect();

    if eligible.is_empty() {
        events.push(GameEvent::EffectResolved {
            kind: EffectKind::SeparateIntoPiles,
            source_id: ability.source_id,
            subject: None,
        });
        return Ok(());
    }

    // CR 608.2d + CR 700.3: "An opponent" — the controller chooses which
    // opponent performs the partition (trivial in two-player). A CHOICE, not a target
    // (CR 115.10a): existence authority only. The SECOND pile-source mint of this
    // variant; it must narrow identically to the `RevealedFromLibraryTop` mint above.
    let candidates: Vec<PlayerId> = state
        .players
        .iter()
        .filter(|p| {
            p.id != controller && crate::game::players::player_exists_for_choice(state, p.id)
        })
        .map(|p| p.id)
        .collect();

    if candidates.len() >= 2 {
        state.set_waiting_for(WaitingFor::SeparatePilesChooseOpponent {
            purpose: None,
            player: controller,
            candidates,
            eligible,
            chooser: chooser_id,
            chosen_pile_effect: Box::new(chosen_pile_effect.clone()),
            unchosen_pile_effect: unchosen_pile_effect.clone(),
            source_id: ability.source_id,
            pile_source: PileSource::ExiledThisWay,
        });
    } else {
        let partitioner = candidates.into_iter().next().unwrap_or(controller);
        state.set_waiting_for(WaitingFor::SeparatePilesPartition {
            player: partitioner,
            eligible,
            remaining_subjects: crate::im::Vector::new(),
            completed: crate::im::Vector::new(),
            chooser: crate::types::game_state::PileChooserRole::Seat(chooser_id),
            chosen_pile_effect: Box::new(chosen_pile_effect.clone()),
            unchosen_pile_effect: unchosen_pile_effect.clone(),
            source_id: ability.source_id,
            pile_source: PileSource::ExiledThisWay,
        });
    }

    Ok(())
}

/// CR 700.3 + CR 101.4 + CR 608.2c: every pile is chosen. The chosen-pile effect happens to
/// the objects of all chosen piles together, then the unchosen-pile effect to the others.
/// May leave a prompt of its own in `state.waiting_for`; what is still owed is parked then.
pub fn apply_decided_piles(
    state: &mut GameState,
    source_id: ObjectId,
    chosen_pile_effect: &AbilityDefinition,
    unchosen_pile_effect: Option<&AbilityDefinition>,
    decided: &crate::im::Vector<DecidedPile>,
    events: &mut Vec<GameEvent>,
) -> Result<(), EffectError> {
    // CR 608.2c + CR 110.2a: the controller of the spell or ability carries the piles'
    // effects out, not a player who separated or chose. `ControllerRef::You` on an
    // `enters_under` field resolves against it.
    let controller = state
        .resolving_stack_entry
        .as_ref()
        .filter(|entry| entry.source_id == source_id)
        .map(|entry| entry.controller)
        .or_else(|| {
            state
                .objects
                .get(&source_id)
                .map(|object| object.controller)
        })
        .or_else(|| decided.front().map(|pile| pile.result.subject))
        .ok_or(EffectError::PlayerNotFound)?;
    let side_of = |chosen: bool| -> Vec<ObjectId> {
        decided
            .iter()
            .flat_map(|DecidedPile { result, side }| match (side, chosen) {
                (PileSide::A, true) | (PileSide::B, false) => &result.pile_a,
                (PileSide::B, true) | (PileSide::A, false) => &result.pile_b,
            })
            .copied()
            .collect()
    };
    let steps = [
        Some((chosen_pile_effect, side_of(true))),
        unchosen_pile_effect.map(|effect| (effect, side_of(false))),
    ];
    let before = events.len();
    let mut chain: Option<ResolvedAbility> = None;
    for (definition, objects) in steps.into_iter().flatten() {
        if objects.is_empty() {
            continue;
        }
        if matches!(&*definition.effect, Effect::Sacrifice { .. }) {
            sacrifice_piles(state, source_id, controller, objects, events)?;
            continue;
        }
        let mut step = sub_effect_as_resolved(definition, source_id, controller);
        step.set_unpinned_targets(objects.into_iter().map(TargetRef::Object).collect());
        step.sub_link = SubAbilityLink::SequentialSibling;
        match chain.as_mut() {
            Some(first) => crate::game::ability_utils::append_to_sub_chain(first, step),
            None => chain = Some(step),
        }
    }
    if let Some(chain) = chain {
        super::resolve_ability_chain(state, &chain, events, 1)?;
    }
    // CR 608.2c: "for each card put into your graveyard this way" (Intrude on the Mind) counts what
    // the piles' effects moved.
    let moved = events[before..]
        .iter()
        .filter_map(|event| match event {
            GameEvent::ZoneChanged { object_id, .. } => Some(*object_id),
            _ => None,
        })
        .collect();
    super::publish_fresh_tracked_set(state, moved);
    events.push(GameEvent::EffectResolved {
        kind: EffectKind::SeparateIntoPiles,
        source_id,
        subject: None,
    });
    Ok(())
}

/// CR 701.21a + CR 101.4: every player sacrifices their permanents of the chosen piles, all of
/// them at the same time.
fn sacrifice_piles(
    state: &mut GameState,
    source_id: ObjectId,
    controller: PlayerId,
    objects: Vec<ObjectId>,
    events: &mut Vec<GameEvent>,
) -> Result<(), EffectError> {
    let mut selections: Vec<(PlayerId, Vec<ObjectId>)> = Vec::new();
    for id in objects {
        let Some(player) = state.objects.get(&id).map(|object| object.controller) else {
            continue;
        };
        match selections.iter_mut().find(|(seat, _)| *seat == player) {
            Some((_, permanents)) => permanents.push(id),
            None => selections.push((player, vec![id])),
        }
    }
    super::perform_collected_player_scope_sacrifices_with_completion(
        state,
        source_id,
        controller,
        selections,
        Default::default(),
        events,
    )
    .map(|_| ())
}

/// Convert a parsed `AbilityDefinition` into a `ResolvedAbility`.
fn sub_effect_as_resolved(
    def: &crate::types::ability::AbilityDefinition,
    source_id: ObjectId,
    controller: PlayerId,
) -> ResolvedAbility {
    let mut resolved =
        ResolvedAbility::new((*def.effect).clone(), Vec::new(), source_id, controller);
    crate::game::ability_utils::materialize_coin_branches(&mut resolved);
    resolved.kind = def.kind;
    resolved.sub_ability = def
        .sub_ability
        .as_ref()
        .map(|sub| Box::new(sub_effect_as_resolved(sub, source_id, controller)));
    resolved.duration = def.duration.clone();
    resolved.condition = def.condition.clone();
    resolved.optional_targeting = def.optional_targeting;
    resolved.optional = def.optional;
    resolved.target_choice_timing = def.target_choice_timing;
    resolved.description = def.description.clone();
    resolved.min_x_value = def.min_x_value;
    resolved.cant_be_copied = def.cant_be_copied;
    resolved.illegal_targets_disposition = def.illegal_targets_disposition;
    resolved.forward_result = def.forward_result;
    // CR 700.3: `apply_decided_piles` names every pile member — the parsed `player_scope` (e.g. "Each opponent")
    // is the pile-separation iteration, NOT a per-effect fan-out. Carrying it
    // through would cause `resolve_chain_body` to re-enter the player_scope
    // sacrifice-collection path, ignoring the explicit `TargetRef::Object`s we
    // set. Clear it so the sub-effect resolves as a direct targeted sacrifice.
    resolved.player_scope = None;
    resolved.starting_with = def.starting_with.clone();
    resolved.target_selection_mode = def.target_selection_mode;
    resolved.sub_link = def.sub_link;
    // CR 611.2e: carry the parser-stamped onset like every other def → resolved copy.
    resolved.entry_onset = def.entry_onset;
    // CR 608.2c: carry the parser-stamped list-slot identity like `sub_link`.
    resolved.instruction_join = Some(def.instruction_join);
    resolved
}

/// CR 109.4 + CR 608.2c: Resolve a `PlayerScope` to the concrete chooser.
fn resolve_chooser(
    _state: &GameState,
    ability: &ResolvedAbility,
    chooser: PlayerScope,
) -> Option<PlayerId> {
    match chooser {
        PlayerScope::Controller => Some(ability.controller),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ability::{AbilityDefinition, AbilityKind, QuantityExpr, TargetFilter};
    use crate::types::identifiers::CardId;
    use crate::types::zones::Zone;

    fn sacrifice_sub() -> Box<AbilityDefinition> {
        Box::new(AbilityDefinition::new(
            AbilityKind::Spell,
            Effect::Sacrifice {
                target: TargetFilter::ParentTarget,
                count: QuantityExpr::Fixed { value: 1 }.into(),
                min_count: 0,
            },
        ))
    }

    fn make_an_example_ability(source_id: ObjectId, controller: PlayerId) -> ResolvedAbility {
        ResolvedAbility::new(
            Effect::SeparateIntoPiles {
                partition_subject: VoterScope::EachOpponent,
                separator: None,
                pile_chooser: None,
                pile_faces: None,
                object_filter: TargetFilter::Typed(crate::types::ability::TypedFilter::creature()),
                chooser: PlayerScope::Controller,
                chosen_pile_effect: sacrifice_sub(),
                pile_source: PileSource::Battlefield,
                unchosen_pile_effect: None,
            },
            Vec::new(),
            source_id,
            controller,
        )
    }

    fn place_creature(state: &mut GameState, owner: PlayerId, card_id: u64) -> ObjectId {
        let id = crate::game::zones::create_object(
            state,
            CardId(card_id),
            owner,
            format!("C{card_id}"),
            Zone::Battlefield,
        );
        state
            .objects
            .get_mut(&id)
            .unwrap()
            .card_types
            .core_types
            .push(crate::types::card_type::CoreType::Creature);
        id
    }

    /// CR 700.3 + CR 800.4g: Initiating Make an Example with an opponent who
    /// controls creatures parks on `SeparatePilesPartition` for that opponent.
    #[test]
    fn make_an_example_parks_on_opponent_partition() {
        let mut state = GameState::new_two_player(42);
        let caster = state.players[0].id;
        let opp = state.players[1].id;
        let c1 = place_creature(&mut state, opp, 1);
        let c2 = place_creature(&mut state, opp, 2);
        let c3 = place_creature(&mut state, opp, 3);

        let ability = make_an_example_ability(ObjectId(100), caster);
        let mut events = Vec::new();
        resolve(&mut state, &ability, &mut events).expect("resolves");
        match &state.waiting_for {
            WaitingFor::SeparatePilesPartition {
                player,
                eligible,
                chooser,
                ..
            } => {
                assert_eq!(*player, opp);
                assert_eq!(
                    *chooser,
                    crate::types::game_state::PileChooserRole::Seat(caster)
                );
                assert!(eligible.contains(&c1));
                assert!(eligible.contains(&c2));
                assert!(eligible.contains(&c3));
                assert_eq!(eligible.len(), 3);
            }
            other => panic!("expected SeparatePilesPartition, got {other:?}"),
        }
    }

    /// R4k — CR 608.2d + CR 700.3: *"an opponent"* separates the piles, and WHICH opponent
    /// is the controller's CHOICE (CR 115.10a), not a target. Both pile-source mints of
    /// `SeparatePilesChooseOpponent` must narrow identically: a phased-out seat (the
    /// CR 702.26b MIRROR) and a departed seat (CR 800.4 + CR 102.1) are not choosable.
    ///
    /// TWO ARMS, ONE PER MINT, because the two are separate code paths that were changed
    /// separately — restoring either inline filter alone must flip its own arm. Neither is
    /// reachable from the file's existing row: `make_an_example_ability` uses
    /// `PileSource::Battlefield`, which dispatches to `resolve_battlefield` and reaches
    /// neither site.
    ///
    /// FIVE SEATS: both mints publish only when `candidates.len() >= 2`, so with fewer
    /// surviving opponents the resolver takes the single-opponent auto-partition branch and
    /// publishes `SeparatePilesPartition` instead — an exclusion-only assertion would then
    /// pass without the routed code ever running. Asserting the published variant IS the
    /// reach-guard. Pre-fix value measured, not assumed: `[P1, P3, P4]`.
    ///
    /// REVERT-PROBE: restore either `.filter(|p| p.id != controller && !p.is_eliminated)`
    /// ⇒ P1 reappears in that arm ⇒ that arm's total equality FAILS.
    #[test]
    fn separate_piles_offer_excludes_a_phased_out_opponent_at_both_pile_sources() {
        use crate::types::format::FormatConfig;

        fn board() -> GameState {
            let mut state = GameState::new(FormatConfig::standard(), 5, 42);
            let mut setup_events = Vec::new();
            // Setup anti-vacuity, asserted before anything is measured.
            let transitioned =
                crate::game::phasing::phase_out_player(&mut state, PlayerId(1), &mut setup_events);
            assert_eq!(
                transitioned,
                vec![PlayerId(1)],
                "phase_out_player must actually transition P1"
            );
            assert!(
                state.players[1].is_phased_out(),
                "P1 must read as phased out"
            );
            crate::game::elimination::eliminate_player(
                &mut state,
                PlayerId(2),
                crate::types::events::LossReason::Conceded,
                &mut setup_events,
            );
            assert!(state.players[2].is_eliminated, "P2 must read as eliminated");
            state
        }

        fn pile_ability(
            source_id: ObjectId,
            controller: PlayerId,
            ps: PileSource,
        ) -> ResolvedAbility {
            ResolvedAbility::new(
                Effect::SeparateIntoPiles {
                    partition_subject: VoterScope::EachOpponent,
                    separator: None,
                    pile_chooser: None,
                    pile_faces: None,
                    object_filter: TargetFilter::Typed(
                        crate::types::ability::TypedFilter::creature(),
                    ),
                    chooser: PlayerScope::Controller,
                    chosen_pile_effect: sacrifice_sub(),
                    pile_source: ps,
                    unchosen_pile_effect: None,
                },
                Vec::new(),
                source_id,
                controller,
            )
        }

        // ARM 1 — site 12, `RevealedFromLibraryTop`. At least one library card is staged, or
        // `reveal_count == 0` short-circuits before the candidate derivation runs.
        {
            let mut state = board();
            let caster = state.players[0].id;
            let card = crate::game::zones::create_object(
                &mut state,
                CardId(11),
                caster,
                "Top Card".to_string(),
                Zone::Library,
            );
            assert!(
                state.players[0].library.contains(&card),
                "reach-guard: the reveal needs a library card, or the resolver returns \
                 before it ever derives candidates"
            );

            let ability = pile_ability(
                ObjectId(100),
                caster,
                PileSource::RevealedFromLibraryTop {
                    count: 1,
                    disclosure: Default::default(),
                },
            );
            let mut events = Vec::new();
            resolve(&mut state, &ability, &mut events).expect("resolves");
            match &state.waiting_for {
                WaitingFor::SeparatePilesChooseOpponent {
                    player, candidates, ..
                } => {
                    assert_eq!(*player, caster);
                    assert_eq!(
                        *candidates,
                        vec![PlayerId(3), PlayerId(4)],
                        "RevealedFromLibraryTop mint: phased-out P1 and eliminated P2 out, \
                         both valid opponents in"
                    );
                }
                other => panic!("expected SeparatePilesChooseOpponent, got {other:?}"),
            }
        }

        // ARM 2 — site 13, `ExiledThisWay`. The eligible set comes from the source's exile
        // links, so one linked exiled card is staged or the resolver returns early.
        {
            let mut state = board();
            let caster = state.players[0].id;
            let source_id = ObjectId(101);
            let exiled = crate::game::zones::create_object(
                &mut state,
                CardId(12),
                caster,
                "Exiled Card".to_string(),
                Zone::Exile,
            );
            state.exile_links.push(crate::types::game_state::ExileLink {
                exiled_id: exiled,
                source_id,
                kind: crate::types::game_state::ExileLinkKind::TrackedBySource,
                supplier: None,
            });
            assert!(
                !crate::game::players::linked_exile_cards_for_source(&state, source_id).is_empty(),
                "reach-guard: the ExiledThisWay eligible set must be non-empty, or the \
                 resolver returns before it ever derives candidates"
            );

            let ability = pile_ability(source_id, caster, PileSource::ExiledThisWay);
            let mut events = Vec::new();
            resolve(&mut state, &ability, &mut events).expect("resolves");
            match &state.waiting_for {
                WaitingFor::SeparatePilesChooseOpponent {
                    player, candidates, ..
                } => {
                    assert_eq!(*player, caster);
                    assert_eq!(
                        *candidates,
                        vec![PlayerId(3), PlayerId(4)],
                        "ExiledThisWay mint: phased-out P1 and eliminated P2 out, both \
                         valid opponents in"
                    );
                }
                other => panic!("expected SeparatePilesChooseOpponent, got {other:?}"),
            }
        }
    }

    /// CR 700.3d: An opponent with no creatures is recorded as an empty
    /// `PileResult` and skipped.
    #[test]
    fn empty_opponent_pools_skip_to_completion() {
        let mut state = GameState::new_two_player(42);
        let caster = state.players[0].id;
        let ability = make_an_example_ability(ObjectId(100), caster);
        let mut events = Vec::new();
        let initial = state.waiting_for.clone();
        resolve(&mut state, &ability, &mut events).expect("resolves");
        assert!(matches!(state.waiting_for, ref w if *w == initial));
        assert!(events.iter().any(|e| matches!(
            e,
            GameEvent::EffectResolved {
                kind: EffectKind::SeparateIntoPiles,
                ..
            }
        )));
    }

    /// CR 700.3 / CR 701.21: End-to-end runtime test driving Make an Example.
    #[test]
    fn discriminator_make_an_example_sacrifices_chosen_pile() {
        use crate::game::engine::apply;
        use crate::types::actions::GameAction;
        use crate::types::game_state::PileSide;

        let mut state = GameState::new_two_player(42);
        state.turn_number = 2;
        state.phase = crate::types::phase::Phase::PreCombatMain;
        state.active_player = state.players[0].id;
        state.priority_player = state.players[0].id;
        state.waiting_for = WaitingFor::Priority {
            player: state.players[0].id,
        };

        let caster = state.players[0].id;
        let opp = state.players[1].id;
        let c1 = place_creature(&mut state, opp, 10);
        let c2 = place_creature(&mut state, opp, 11);
        let c3 = place_creature(&mut state, opp, 12);

        let ability = make_an_example_ability(ObjectId(500), caster);
        let mut events = Vec::new();
        super::super::resolve_ability_chain(&mut state, &ability, &mut events, 0)
            .expect("resolves the chain");
        assert!(matches!(
            state.waiting_for,
            WaitingFor::SeparatePilesPartition { player, .. } if player == opp
        ));

        apply(
            &mut state,
            opp,
            GameAction::SubmitPilePartition {
                pile_a: vec![c1, c2],
            },
        )
        .expect("partition accepted");

        assert!(matches!(
            state.waiting_for,
            WaitingFor::SeparatePilesChoice { player, .. } if player == caster
        ));
        apply(
            &mut state,
            caster,
            GameAction::ChoosePile { pile: PileSide::A },
        )
        .expect("pile choice accepted");

        assert!(!state.battlefield.contains(&c1), "c1 must be sacrificed");
        assert!(!state.battlefield.contains(&c2), "c2 must be sacrificed");
        assert!(
            state.battlefield.contains(&c3),
            "c3 (in unchosen pile) must remain on battlefield"
        );
        assert!(state.players[1].graveyard.contains(&c1));
        assert!(state.players[1].graveyard.contains(&c2));
    }

    /// CR 700.3d: When the chooser picks the empty pile, zero creatures are
    /// sacrificed and no panic occurs.
    #[test]
    fn empty_pile_choice_sacrifices_nothing() {
        use crate::game::engine::apply;
        use crate::types::actions::GameAction;
        use crate::types::game_state::PileSide;

        let mut state = GameState::new_two_player(42);
        state.turn_number = 2;
        state.phase = crate::types::phase::Phase::PreCombatMain;
        state.active_player = state.players[0].id;
        state.priority_player = state.players[0].id;
        state.waiting_for = WaitingFor::Priority {
            player: state.players[0].id,
        };
        let caster = state.players[0].id;
        let opp = state.players[1].id;
        let c1 = place_creature(&mut state, opp, 20);
        let c2 = place_creature(&mut state, opp, 21);

        let ability = make_an_example_ability(ObjectId(600), caster);
        let mut events = Vec::new();
        super::super::resolve_ability_chain(&mut state, &ability, &mut events, 0)
            .expect("resolves the chain");
        apply(
            &mut state,
            opp,
            GameAction::SubmitPilePartition {
                pile_a: vec![c1, c2],
            },
        )
        .expect("partition accepted");
        apply(
            &mut state,
            caster,
            GameAction::ChoosePile { pile: PileSide::B },
        )
        .expect("empty-pile choice accepted");
        assert!(state.battlefield.contains(&c1));
        assert!(state.battlefield.contains(&c2));
        assert!(state.players[1].graveyard.is_empty());
    }
}
