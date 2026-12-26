//! Harm that reaches only the AI's own things, weighed in cards.
//!
//! A removal spell whose every legal target is the AI's own is legal to cast, and nothing
//! about its text says that it shouldn't be: "Counter target spell. Draw a card" draws the
//! card whoever cast the spell. So [`anti_self_harm`](super::anti_self_harm) asks here
//! what such a line costs and what it brings, wherever the AI can still decline: committing
//! to a spell or an activation (CR 601.2c + CR 602.2b), choosing a mode (CR 700.2a) or a
//! face, and accepting "you may" (CR 608.2d) or a spell for nothing. The target step uses
//! the same prices, so that a line which was allowed for the sake of one own thing is aimed
//! at that one.
//!
//! The scale is a card, in halves:
//! * lost: the spell itself, or the source an activation spends; the thing that is
//!   destroyed, exiled or countered; half a card for the mana of a spell that is countered
//!   or of a permanent that has to be cast again;
//! * gained: a card for each effect that brings the AI one, half a card for a token, a
//!   basic land, life or a better creature, and the thing that is saved.
//!
//! What counts as a reason to harm an own thing follows from that count:
//! * the card says so ("target creature you control"), or returns what it exiles. For an
//!   activated ability that does nothing else the words alone don't count
//!   ([`only_harms_what_it_names`]): it can wait until there is one of the next reasons;
//! * only cards of the own graveyard are exiled, and the line does anything else;
//! * the thing would be lost anyway to an opponent's spell, or an own ability on the stack
//!   would harm the AI;
//! * the rest of the effect brings at least as much as is lost ("tap target creature. Draw
//!   a card", Polymorph on a token), counting that a thing which comes back triggers again
//!   when it enters. A bare return isn't enough: Remand on an own spell costs two cards'
//!   worth and more for the one it draws;
//! * nobody forces it: "up to one target" and "you may" can still be declined later.

use engine::game::ability_utils::{
    ability_target_legality_needs_chosen_x, build_resolved_from_def, modal_spell_mode_ability_refs,
};
use engine::game::casting::{
    can_cast_adventure_face_now, can_cast_modal_face_now, cast_spell_face_choice_available,
};
use engine::game::effects::is_selected_object_library_move;
use engine::game::filter::{matches_target_filter, FilterContext};
use engine::game::game_object::GameObject;
use engine::game::object_reads::Reader;
use engine::game::players::is_opponent;
use engine::game::stack::stack_object_controller;
use engine::game::targeting::find_legal_targets;
use engine::types::ability::{
    extract_target_filter_from_effect, AbilityCost, AbilityDefinition, AbilityKind, Effect,
    ModalChoice, MultiTargetSpec, PlayerFilter, PtValue, QuantityExpr, ResolvedAbility,
    SpellStackToGraveyardReplacement, TargetFilter, TargetRef,
};
use engine::types::actions::{CastChoice, GameAction};
use engine::types::card::LayoutKind;
use engine::types::card_type::CoreType;
use engine::types::game_state::{CastOfferKind, GameState, StackEntryKind, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

use crate::cast_facts::{
    cast_object_for_action, collect_definition_effects, has_immediate_etb_trigger,
};

use super::anti_self_harm::{
    cost_includes_sacrifice_self, filter_can_reach_an_opponent, is_return_of_the_target,
    untargeted_effect_confirms_ai_payoff,
};
use super::context::{collect_resolved_abilities, PolicyContext};
use super::effect_classify::{
    aura_polarity, effect_polarity, extract_target_filter, lethal_to_creature,
    pt_value_is_non_negative, resolved_ability_value_for_controller, EffectPolarity,
};
use super::removal_lethality::mass_effect_has_opposing_population;
use super::stack_awareness::{is_harmful, judged_reaches, removal_step, RemovalStep};

/// Half a card is the unit, so that a token or a land can be worth less than a card.
const HALF_A_CARD: i32 = 1;
const A_CARD: i32 = 2;

/// Whether committing to the candidate (a cast or an activation) can only harm the AI's own
/// permanents, spells or abilities, and brings less than it costs.
pub(super) fn commitment_only_harms_own_things(ctx: &PolicyContext<'_>) -> bool {
    let GameAction::ActivateAbility {
        source_id,
        ability_index,
        ..
    } = &ctx.candidate.action
    else {
        return cast_object_for_action(ctx.state, &ctx.candidate.action, ctx.ai_player)
            .is_some_and(|spell| cast_only_harms_own_things(ctx, spell));
    };
    let Some(source) = ctx.state.objects.get(source_id) else {
        return false;
    };
    let Some(ability) = source.abilities.get(*ability_index) else {
        return false;
    };
    // CR 602.2b: the cost can spend the source itself, on the battlefield or from the
    // hand (channel).
    let spends_the_source = source.zone == Zone::Hand
        || ability
            .cost
            .as_ref()
            .is_some_and(cost_includes_sacrifice_self);
    let spent = if spends_the_source { A_CARD } else { 0 };
    match &ability.modal {
        Some(modal) => {
            let modes: Vec<_> = ability.mode_abilities.iter().collect();
            only_harms_own_things(ctx, source, &modes, Some(modal), spent)
        }
        None => {
            only_harms_what_it_names(ctx, source, ability)
                || only_harms_own_things(ctx, source, &[ability], None, spent)
        }
    }
}

/// An activated ability that does nothing but harm the own things that its text names:
/// "destroy target permanent you own" (Despotic Scepter), "exile target creature you
/// control" (Safe Haven), "exile this creature, return it at the beginning of the next end
/// step" (Aetherling, Nezahal), "this creature gets +1/-1" (Flowstone Wall). The wording is
/// no reason here, because the ability can be activated whenever nothing calls for it. A
/// reason is what [`price`] finds, and what an exile brings: the thing steps aside for an
/// opponent's spell, or triggers when it enters again. "Destroy up to two target artifacts"
/// with only own ones there does nothing at all, which is fine for more loyalty only. Any
/// instruction that isn't of this kind leaves the line to [`judge`].
fn only_harms_what_it_names(
    ctx: &PolicyContext<'_>,
    source: &GameObject,
    ability: &AbilityDefinition,
) -> bool {
    let (state, ai) = (ctx.state, ctx.ai_player);
    let line = nodes(ability);
    let effects: Vec<&Effect> = line.iter().map(|node| node.effect).collect();
    if source.zone != Zone::Battlefield || returns_what_it_takes(&effects) {
        return false;
    }
    let comes_back = effects.iter().any(|effect| puts_the_source_back(effect));
    // "Tap this creature. It gains indestructible until end of turn."
    let names_itself = matches!(
        extract_target_filter(&ability.effect),
        Some(TargetFilter::SelfRef)
    );
    let is_shielded = names_itself
        && effects
            .iter()
            .any(|effect| matches!(effect, Effect::GenericEffect { .. }));
    let adds_loyalty =
        matches!(&ability.cost, Some(AbilityCost::Loyalty { amount }) if *amount >= 0);
    let threats = Threats::to(state, ai);
    let has_a_reason = |id: ObjectId, harm: Harm, effect: &Effect| {
        let (cost, benefit) = price(state, &threats, id, harm, &effects);
        let steps_aside = matches!(effect, Effect::ChangeZone { .. }) || is_shielded;
        benefit > cost
            || steps_aside && threats.0.contains(&TargetRef::Object(id))
            || comes_back
                && state
                    .objects
                    .get(&id)
                    .is_some_and(|object| !object.is_token && enters_with_a_trigger(object))
    };
    let mut harmed = false;
    for node in &line {
        match node.effect {
            Effect::Shuffle { .. } | Effect::SkipNextTurn { .. } => continue,
            // "Those creatures can't block this turn."
            Effect::GenericEffect { .. }
                if names_itself || effect_polarity(node.effect) == EffectPolarity::Harmful =>
            {
                continue
            }
            effect if puts_the_source_back(effect) => continue,
            _ => {}
        }
        if node.by_opponents || node.conditional || node.declinable && adds_loyalty {
            return false;
        }
        let (Some(harm), Some(filter)) = (harm(node.effect), extract_target_filter(node.effect))
        else {
            return false;
        };
        let targets = match filter {
            TargetFilter::SelfRef => vec![TargetRef::Object(source.id)],
            // What an own thing is hit by for want of another is judged there.
            filter if !node.declinable && filter_can_reach_an_opponent(filter) => return false,
            filter => find_legal_targets(state, filter, ai, source.id),
        };
        for target in &targets {
            let own = match target {
                TargetRef::Object(id) => controller_of(state, *id)
                    .is_some_and(|by| !is_opponent(state, ai, by))
                    .then_some(*id),
                TargetRef::Player(_) => None,
            };
            match own {
                Some(id) if is_in_play(state, id) && !has_a_reason(id, harm, node.effect) => {
                    harmed = true;
                }
                _ => return false,
            }
        }
    }
    harmed
}

/// "Return it to the battlefield at the beginning of the next end step", without an
/// advantage such as "tapped and attacking" (Noctis), "transformed" or a counter.
fn puts_the_source_back(effect: &Effect) -> bool {
    let Effect::CreateDelayedTrigger { effect: later, .. } = effect else {
        return false;
    };
    later.sub_ability.is_none()
        && later.else_ability.is_none()
        && matches!(
            &*later.effect,
            Effect::ChangeZone {
                destination: Zone::Battlefield,
                target: TargetFilter::SelfRef,
                enter_transformed: false,
                enters_attacking: false,
                enter_with_counters,
                ..
            } if enter_with_counters.is_empty()
        )
}

/// A cast that leaves the choice of a face to a later prompt (an Adventure, a split card, a
/// card with two spell faces) is refused only when no face that can be cast has another
/// point: after it there is no way back.
fn cast_only_harms_own_things(ctx: &PolicyContext<'_>, spell: &GameObject) -> bool {
    let (state, ai) = (ctx.state, ctx.ai_player);
    let front = spell_only_harms_own_things(ctx, spell, A_CARD);
    let is_adventure =
        has_adventure_half(spell) && matches!(spell.zone, Zone::Hand | Zone::Command);
    if !is_adventure && !cast_spell_face_choice_available(spell) {
        return front;
    }
    let can_cast = |back: bool| {
        if is_adventure {
            can_cast_adventure_face_now(state, ai, spell.id, !back)
        } else {
            can_cast_modal_face_now(state, ai, spell.id, back)
        }
    };
    // Whether a face can be cast is asked only when the answer decides: it isn't cheap.
    match (front, back_face_only_harms_own_things(ctx, spell)) {
        (false, false) => false,
        (true, true) => true,
        (true, false) => !can_cast(true),
        (false, true) => ctx.at_root() && !can_cast(false),
    }
}

/// CR 715.2: the instant or sorcery inset in a permanent card.
fn has_adventure_half(spell: &GameObject) -> bool {
    spell.back_face.as_ref().is_some_and(|back| {
        matches!(
            back.layout_kind,
            Some(LayoutKind::Adventure | LayoutKind::Omen)
        )
    })
}

fn back_face_only_harms_own_things(ctx: &PolicyContext<'_>, spell: &GameObject) -> bool {
    let Some(back) = &spell.back_face else {
        return false;
    };
    let abilities: Vec<_> = back
        .abilities
        .iter()
        .filter(|ability| ability.kind == AbilityKind::Spell)
        .collect();
    // CR 715.3d: after an Adventure the card is exiled and can still be cast.
    let spent = if back.layout_kind == Some(LayoutKind::Adventure) {
        0
    } else {
        A_CARD
    };
    only_harms_own_things(ctx, spell, &abilities, back.modal.as_ref(), spent)
}

/// Whether the AI is offered a face of a card, or a spell for nothing (cascade, discover),
/// that would only harm its own things. The free card is gone either way, except that a
/// discovered one comes to the hand instead.
pub(super) fn free_spell_or_face_only_harms_own_things(ctx: &PolicyContext<'_>) -> bool {
    let object = |id: &ObjectId| ctx.state.objects.get(id);
    let (spell, spent) = match (&ctx.state.waiting_for, &ctx.candidate.action) {
        (
            WaitingFor::CastOffer {
                kind: CastOfferKind::Adventure { object_id, .. },
                ..
            },
            GameAction::ChooseAdventureFace { creature: false },
        )
        | (
            WaitingFor::ModalFaceChoice { object_id, .. },
            GameAction::ChooseModalFace { back_face: true },
        ) => {
            return object(object_id)
                .is_some_and(|spell| back_face_only_harms_own_things(ctx, spell));
        }
        (
            WaitingFor::ModalFaceChoice { object_id, .. },
            GameAction::ChooseModalFace { back_face: false },
        ) => (object_id, A_CARD),
        (
            WaitingFor::CastOffer {
                kind: CastOfferKind::Cascade { hit_card, .. },
                ..
            },
            GameAction::CascadeChoice {
                choice: CastChoice::Cast,
            },
        )
        | (
            WaitingFor::CastOffer {
                kind: CastOfferKind::Ripple { hit_card, .. },
                ..
            },
            GameAction::RippleChoice {
                choice: CastChoice::Cast,
            },
        ) => (hit_card, 0),
        (
            WaitingFor::CastOffer {
                kind: CastOfferKind::Discover { hit_card, .. },
                ..
            },
            GameAction::DiscoverChoice {
                choice: CastChoice::Cast,
            },
        ) => (hit_card, A_CARD),
        (
            WaitingFor::CastOffer {
                kind: CastOfferKind::FreeCastWindow { .. },
                ..
            },
            GameAction::FreeCastWindowChoice {
                selection: Some(selected),
            },
        ) => (selected, 0),
        _ => return false,
    };
    object(spell).is_some_and(|spell| spell_only_harms_own_things(ctx, spell, spent))
}

fn spell_only_harms_own_things(ctx: &PolicyContext<'_>, spell: &GameObject, spent: i32) -> bool {
    let abilities: Vec<_> = modal_spell_mode_ability_refs(spell).collect();
    if abilities.is_empty() {
        return harmful_aura_reaches_only_own_things(ctx, spell);
    }
    only_harms_own_things(ctx, spell, &abilities, spell.modal.as_ref(), spent)
}

/// A modal spell or ability is judged mode by mode: it is refused only when it has fewer
/// other playable modes than have to be chosen.
fn only_harms_own_things(
    ctx: &PolicyContext<'_>,
    source: &GameObject,
    abilities: &[&AbilityDefinition],
    modal: Option<&ModalChoice>,
    spent: i32,
) -> bool {
    // Almost every candidate ends here: it harms nothing at all.
    if !abilities
        .iter()
        .any(|ability| nodes(ability).iter().any(|node| node.harms()))
    {
        return false;
    }
    let only_harms = match modal {
        Some(modal) => {
            let others = abilities
                .iter()
                .filter(|mode| {
                    matches!(
                        judge(ctx, source, &nodes(mode), spent),
                        Line::HasAnotherPoint
                    )
                })
                .count();
            // CR 700.2d: one useful mode is enough if it can be chosen again.
            let needed = if modal.allow_repeat_modes {
                1
            } else {
                modal.min_choices.max(1)
            };
            others < needed
        }
        None => {
            let line: Vec<_> = abilities
                .iter()
                .flat_map(|ability| nodes(ability))
                .collect();
            matches!(judge(ctx, source, &line, spent), Line::OnlyHarmsOwn)
        }
    };
    // CR 107.3a + CR 601.2b: before X is chosen, "mana value X" shows only what X = 0
    // reaches, so another target may still turn up.
    only_harms
        && !abilities.iter().any(|ability| {
            let mut ability = build_resolved_from_def(ability, source.id, ctx.ai_player);
            forget_the_number_of_targets(&mut ability);
            ability_target_legality_needs_chosen_x(&ability, None)
        })
}

/// "Destroy X target artifacts" leaves open how many are destroyed, but not whose.
fn forget_the_number_of_targets(ability: &mut ResolvedAbility) {
    ability.multi_target = None;
    for next in [&mut ability.sub_ability, &mut ability.else_ability]
        .into_iter()
        .flatten()
    {
        forget_the_number_of_targets(next);
    }
}

/// CR 303.4a: an Aura spell's target is what it will enchant. Its harm is written in what
/// it does there ("enchanted creature can't attack or block"), not in an effect.
fn harmful_aura_reaches_only_own_things(ctx: &PolicyContext<'_>, source: &GameObject) -> bool {
    if !source.card_types.subtypes.iter().any(|s| s == "Aura")
        || aura_polarity(source) != EffectPolarity::Harmful
    {
        return false;
    }
    let (state, ai) = (ctx.state, ctx.ai_player);
    let targets: Vec<TargetRef> = source
        .keywords
        .iter()
        .filter_map(|keyword| match keyword {
            Keyword::Enchant(filter) if filter_can_reach_an_opponent(filter) => Some(filter),
            _ => None,
        })
        .flat_map(|filter| find_legal_targets(state, filter, ai, source.id))
        .collect();
    !targets.is_empty()
        && targets.iter().all(|target| match target {
            TargetRef::Object(id) => {
                is_in_play(state, *id)
                    && controller_of(state, *id).is_some_and(|by| !is_opponent(state, ai, by))
            }
            TargetRef::Player(player) => !is_opponent(state, ai, *player),
        })
}

/// [`commitment_only_harms_own_things`] for one mode at its own decision, where the spell
/// is spent whatever is chosen.
pub(super) fn mode_only_harms_own_things(
    ctx: &PolicyContext<'_>,
    source: &GameObject,
    mode: &AbilityDefinition,
) -> bool {
    let line = nodes(mode);
    line.iter().any(|node| node.harms())
        && matches!(judge(ctx, source, &line, 0), Line::OnlyHarmsOwn)
}

/// CR 608.2d: whether saying yes to the "you may" that is being asked only harms own
/// things. Its targets are already bound.
pub(super) fn accepting_only_harms_own_things(ctx: &PolicyContext<'_>) -> bool {
    let Some(ability) = ctx
        .state
        .active_optional_effect_frame()
        .map(|frame| &*frame.ability)
        .filter(|ability| ability.controller == ctx.ai_player)
    else {
        return false;
    };
    let Some(source) = ctx.state.objects.get(&ability.source_id) else {
        return false;
    };
    // "You may cast target instant card from your graveyard without paying its mana cost."
    if let (Effect::CastFromZone { .. }, [TargetRef::Object(spell)]) =
        (&ability.effect, ability.targets.as_slice())
    {
        return ctx
            .state
            .objects
            .get(spell)
            .is_some_and(|spell| spell_only_harms_own_things(ctx, spell, 0));
    }
    let line = bound_nodes(ability);
    line.iter().any(|node| node.harms())
        && matches!(judge(ctx, source, &line, 0), Line::OnlyHarmsOwn)
}

/// Whether one of the pending `effects` takes away the very thing it is aimed at, whatever
/// else the chain gives to "its controller": a Path to Exile stays a removal spell although
/// a land comes with it.
pub(super) fn takes_its_target(effects: &[&Effect], aimed_here: impl Fn(&Effect) -> bool) -> bool {
    if returns_what_it_takes(effects) {
        return false;
    }
    effects
        .iter()
        .enumerate()
        .any(|(index, effect)| aimed_here(effect) && harm_done(effects, index) == Some(Harm::Taken))
}

/// What speaks for or against an own thing as the target, by [`price`].
pub(super) enum OwnTarget {
    /// All `legal` targets are the AI's own, and one of them costs less: the creature that is
    /// threatened, the one that triggers when it enters, the token. The line was allowed for
    /// that one.
    AnotherIsBetter,
    /// It is saved, or enters again with a trigger.
    Gains,
    NothingToSay,
}

pub(super) fn worth_as_own_target(
    ctx: &PolicyContext<'_>,
    effects: &[&Effect],
    aimed_here: impl Fn(&Effect) -> bool,
    id: ObjectId,
    legal: &[TargetRef],
) -> OwnTarget {
    let (state, ai) = (ctx.state, ctx.ai_player);
    let Some(harm) = effects
        .iter()
        .enumerate()
        .filter(|(_, effect)| aimed_here(effect))
        .find_map(|(index, _)| harm_done(effects, index))
        .filter(|_| is_in_play(state, id))
    else {
        return OwnTarget::NothingToSay;
    };
    // What comes back costs nothing, so no price speaks for the token.
    if returns_what_it_takes(effects) {
        return OwnTarget::NothingToSay;
    }
    let threats = Threats::to(state, ai);
    let worth = |id: ObjectId| {
        let (cost, benefit) = price(state, &threats, id, harm, effects);
        benefit - cost
    };
    let this = worth(id);
    let own: Option<Vec<ObjectId>> = legal
        .iter()
        .map(|target| match target {
            TargetRef::Object(id) if is_in_play(state, *id) => controller_of(state, *id)
                .and_then(|by| (!is_opponent(state, ai, by)).then_some(*id)),
            TargetRef::Object(_) | TargetRef::Player(_) => None,
        })
        .collect();
    if own.is_some_and(|own| own.into_iter().any(|other| worth(other) > this)) {
        OwnTarget::AnotherIsBetter
    } else if this > 0 {
        OwnTarget::Gains
    } else {
        OwnTarget::NothingToSay
    }
}

/// Whether the chain exiles something and then puts that same thing back onto the
/// battlefield (a flicker), at once or by a delayed trigger. Aiming that at an own permanent
/// is the point of the card, and nothing is lost by it. Other cards that come onto the
/// battlefield make none: Finale of Eternity returns the own graveyard, Indomitable
/// Creativity and Chaos Warp put there what they reveal.
pub(super) fn returns_what_it_takes(effects: &[&Effect]) -> bool {
    let exiled = effects.iter().position(|effect| {
        matches!(
            effect,
            Effect::ChangeZone {
                destination: Zone::Exile,
                ..
            }
        )
    });
    exiled.is_some_and(|exiled| {
        effects[exiled + 1..]
            .iter()
            .any(|effect| puts_it_back(effect))
    })
}

fn puts_it_back(effect: &Effect) -> bool {
    match effect {
        // "Return each of them" (Semester's End).
        Effect::ChangeZoneAll {
            destination: Zone::Battlefield,
            target: TargetFilter::TrackedSet { .. },
            ..
        } => true,
        Effect::CreateDelayedTrigger { effect, .. } => collect_definition_effects(effect)
            .into_iter()
            .any(puts_it_back),
        effect => is_return_of_the_target(effect),
    }
}

/// Who controls a possible target. The stack is asked first: `state.objects` has no entry
/// for an ability, and a spell can have changed its controller (CR 112.2).
pub(super) fn controller_of(state: &GameState, id: ObjectId) -> Option<PlayerId> {
    state
        .stack
        .iter()
        .find(|entry| entry.id == id)
        .map(|entry| stack_object_controller(state, entry))
        .or_else(|| state.objects.get(&id).map(|object| object.controller))
}

/// Whether `id` is an ability on the stack that harms the player who controls it, so that
/// countering it helps ("at the beginning of your upkeep, you lose the game unless ...").
pub(super) fn is_own_harmful_ability(state: &GameState, id: ObjectId) -> bool {
    state
        .stack
        .iter()
        .find(|entry| entry.id == id && !matches!(entry.kind, StackEntryKind::Spell { .. }))
        .and_then(|entry| entry.ability())
        .is_some_and(|ability| resolved_ability_value_for_controller(state, ability) < 0.0)
}

/// What an effect does to the thing it is aimed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Harm {
    /// Destroyed, countered, exiled or put into the library.
    Taken,
    /// Back in its owner's hand.
    Returned,
    /// Damaged or shrunk: gone if that kills it.
    Weakened,
    /// Tapped, goaded and the like: still there.
    Hampered,
}

fn harm(effect: &Effect) -> Option<Harm> {
    match effect {
        Effect::Counter {
            countered_spell_zone: Some(SpellStackToGraveyardReplacement::Hand),
            ..
        } => return Some(Harm::Returned),
        // The polarity of this effect is open, because it also puts a card from the
        // graveyard back. At a thing in play it is removal.
        Effect::PutAtLibraryPosition { .. } => return Some(Harm::Taken),
        // A card that a search or a flicker brings out of another zone.
        Effect::ChangeZone {
            origin: Some(Zone::Library | Zone::Hand | Zone::Graveyard | Zone::Exile),
            destination,
            ..
        } if *destination != Zone::Exile => return None,
        _ => {}
    }
    match removal_step(effect) {
        Some(RemovalStep::Destroy | RemovalStep::Counter) => Some(Harm::Taken),
        Some(RemovalStep::Bounce) => match effect {
            Effect::Bounce {
                destination: Some(Zone::Library | Zone::Exile | Zone::Graveyard),
                ..
            } => Some(Harm::Taken),
            _ => Some(Harm::Returned),
        },
        Some(RemovalStep::Damage) => Some(Harm::Weakened),
        Some(RemovalStep::ChangeZone { destination }) => match destination {
            Zone::Exile | Zone::Graveyard | Zone::Library | Zone::Command => Some(Harm::Taken),
            Zone::Hand => Some(Harm::Returned),
            Zone::Battlefield | Zone::Stack => None,
        },
        None => {
            let shrinks = matches!(effect, Effect::Pump { .. } | Effect::PutCounter { .. });
            matches!(effect_polarity(effect), EffectPolarity::Harmful).then_some(if shrinks {
                Harm::Weakened
            } else {
                Harm::Hampered
            })
        }
    }
}

/// The harm that the declaration at `index` leads to. CR 608.2c: "choose target permanent"
/// (`TargetOnly`) is harmful by the instruction that acts on that choice after it.
fn harm_done(effects: &[&Effect], index: usize) -> Option<Harm> {
    if !matches!(effects[index], Effect::TargetOnly { .. }) {
        return harm(effects[index]);
    }
    effects[index + 1..]
        .iter()
        .filter(|effect| {
            is_selected_object_library_move(effect)
                || matches!(
                    effect.target_filter(),
                    Some(TargetFilter::ParentTarget | TargetFilter::ParentTargetSlot { .. })
                )
        })
        .find_map(|effect| harm(effect))
}

/// One instruction of a line.
struct Node<'a> {
    effect: &'a Effect,
    /// "Each opponent loses 2 life".
    by_opponents: bool,
    /// It happens only under a condition ("if X is 5 or more, destroy all creatures").
    conditional: bool,
    /// The AI can still leave its target out, or say no to it.
    declinable: bool,
    /// Its targets, once they have been chosen.
    bound: Option<&'a [TargetRef]>,
}

impl Node<'_> {
    fn harms(&self) -> bool {
        harm(self.effect).is_some() || mass_harm_population(self.effect).is_some()
    }
}

fn nodes(ability: &AbilityDefinition) -> Vec<Node<'_>> {
    fn push<'a>(line: &mut Vec<Node<'a>>, ability: &'a AbilityDefinition) {
        line.push(Node {
            effect: &ability.effect,
            by_opponents: ability.player_scope == Some(PlayerFilter::Opponent),
            conditional: ability.condition.is_some(),
            declinable: ability.optional_targeting
                || (ability.optional && ability.optional_player.is_none())
                || ability.multi_target.as_ref().is_some_and(starts_at_none),
            bound: None,
        });
        for next in [&ability.sub_ability, &ability.else_ability]
            .into_iter()
            .flatten()
        {
            push(line, next);
        }
    }
    let mut line = Vec::new();
    push(&mut line, ability);
    line
}

fn starts_at_none(targets: &MultiTargetSpec) -> bool {
    matches!(targets.min, QuantityExpr::Fixed { value: 0 })
}

/// The line of an ability whose "you may" is being asked: its first instruction is the one
/// that would be accepted.
fn bound_nodes(ability: &ResolvedAbility) -> Vec<Node<'_>> {
    collect_resolved_abilities(ability)
        .into_iter()
        .enumerate()
        .map(|(index, node)| Node {
            effect: &node.effect,
            by_opponents: node.player_scope == Some(PlayerFilter::Opponent),
            conditional: node.condition.is_some(),
            declinable: index > 0 && node.optional && node.optional_player.is_none(),
            bound: Some(&node.targets),
        })
        .collect()
}

enum Line {
    /// All of its harm falls on own things, and it brings less than it costs.
    OnlyHarmsOwn,
    /// A target that it needs is missing.
    Unplayable,
    HasAnotherPoint,
}

fn judge(ctx: &PolicyContext<'_>, source: &GameObject, line: &[Node<'_>], spent: i32) -> Line {
    let (state, ai) = (ctx.state, ctx.ai_player);
    let effects: Vec<&Effect> = line.iter().map(|node| node.effect).collect();
    if returns_what_it_takes(&effects) {
        return Line::HasAnotherPoint;
    }
    let mut lost = spent;
    let mut gained = 0;
    let mut harmed = false;
    let mut exiled_from_own_graveyard = false;
    let mut playable = true;
    let threats = Threats::to(state, ai);
    for (index, node) in line.iter().enumerate() {
        // CR 120.3: damage to each opponent as well is a point of its own.
        if matches!(
            node.effect,
            Effect::DamageAll {
                player_filter: Some(_),
                ..
            } | Effect::DamageEachPlayer { .. }
        ) {
            return Line::HasAnotherPoint;
        }
        if let Some(population) = mass_harm_population(node.effect) {
            if node.conditional || !filter_can_reach_an_opponent(population) {
                return Line::HasAnotherPoint;
            }
            match own_only_population(ctx, source, node.effect, population) {
                Some(cards) => {
                    harmed = true;
                    if !matches!(node.effect, Effect::BounceAll { .. }) {
                        lost += cards * A_CARD;
                    }
                }
                None => return Line::HasAnotherPoint,
            }
            continue;
        }
        let Some(filter) = extract_target_filter_from_effect(node.effect) else {
            gained += gain(ctx, node);
            continue;
        };
        if !filter_can_reach_an_opponent(filter) {
            return Line::HasAnotherPoint;
        }
        let found;
        let targets = match node.bound {
            Some(bound) => bound,
            None => {
                found = find_legal_targets(state, filter, ai, source.id);
                &found
            }
        };
        if targets.is_empty() {
            // Without a target for its first instruction a spell can still be kicked and
            // have another one (Tear Asunder).
            playable &= index > 0 || node.declinable;
            continue;
        }
        let own: Vec<ObjectId> = targets
            .iter()
            .filter_map(|target| match target {
                TargetRef::Object(id) => controller_of(state, *id)
                    .and_then(|by| (!is_opponent(state, ai, by)).then_some(*id)),
                TargetRef::Player(_) => None,
            })
            .collect();
        let foreign = targets.iter().any(|target| match target {
            // What nobody can name isn't proven to be the AI's own.
            TargetRef::Object(id) => !own.contains(id),
            TargetRef::Player(player) => is_opponent(state, ai, *player),
        });
        let harm = harm_done(&effects, index);
        if foreign {
            // A card for an opponent is no point of its own, and neither is a bare choice:
            // what happens to it is judged where it happens.
            let is_gift = effect_polarity(node.effect) == EffectPolarity::Beneficial
                && own.is_empty()
                && !targets.contains(&TargetRef::Player(ai));
            if harm.is_none() && (is_gift || matches!(node.effect, Effect::TargetOnly { .. })) {
                continue;
            }
            return Line::HasAnotherPoint;
        }
        if node.declinable {
            continue;
        }
        match harm {
            Some(harm) if own.iter().any(|id| is_in_play(state, *id)) => {
                harmed = true;
                let (cost, benefit) = own
                    .iter()
                    .map(|id| price(state, &threats, *id, harm, &effects))
                    .max_by_key(|(cost, benefit)| benefit - cost)
                    .unwrap_or_default();
                lost += cost;
                gained += benefit;
            }
            Some(_) if effect_polarity(node.effect) == EffectPolarity::Harmful => {
                exiled_from_own_graveyard = true;
            }
            // It helps an own thing in play ...
            None if effect_polarity(node.effect) == EffectPolarity::Beneficial => {
                gained += HALF_A_CARD;
            }
            // ... brings a card back from the graveyard, or does what this can't judge.
            Some(_) | None => gained += A_CARD,
        }
    }
    // Cards in the own graveyard cost nothing in play, so anything else that the line does
    // is reason enough (The Scarab God, Lion Sash). Without it they are exiled for nothing.
    let exiled_for_nothing = exiled_from_own_graveyard
        && !line.iter().any(|node| {
            let does_nothing = matches!(
                node.effect,
                Effect::TargetOnly { .. } | Effect::Shuffle { .. }
            );
            node.by_opponents || !node.harms() && !does_nothing
        });
    if (harmed && (gained == 0 || gained < lost)) || (!harmed && exiled_for_nothing) {
        Line::OnlyHarmsOwn
    } else if playable || harmed {
        Line::HasAnotherPoint
    } else {
        Line::Unplayable
    }
}

/// What the opponents' spells and abilities on the stack are about to harm.
struct Threats(Vec<TargetRef>);

impl Threats {
    fn to(state: &GameState, ai: PlayerId) -> Self {
        Self(
            state
                .stack
                .iter()
                .filter(|entry| is_opponent(state, ai, stack_object_controller(state, entry)))
                .flat_map(|entry| judged_reaches(state, entry, is_harmful))
                .flat_map(|reach| reach.acted_on)
                .collect(),
        )
    }
}

/// What is lost and what is gained by `harm` at the own thing `id`.
fn price(
    state: &GameState,
    threats: &Threats,
    id: ObjectId,
    harm: Harm,
    effects: &[&Effect],
) -> (i32, i32) {
    let threatened = threats.0.contains(&TargetRef::Object(id));
    if let Some(entry) = state.stack.iter().find(|entry| entry.id == id) {
        if !matches!(entry.kind, StackEntryKind::Spell { .. }) {
            return if is_own_harmful_ability(state, id) {
                (0, A_CARD)
            } else {
                (A_CARD, 0)
            };
        }
        // CR 601.2h: the mana for a spell on the stack has been paid.
        return match (harm, threatened) {
            (Harm::Returned, true) => (HALF_A_CARD, A_CARD),
            (Harm::Returned, false) => (HALF_A_CARD, 0),
            (Harm::Taken | Harm::Weakened | Harm::Hampered, true) => (0, 0),
            (Harm::Taken | Harm::Weakened | Harm::Hampered, false) => (A_CARD + HALF_A_CARD, 0),
        };
    }
    let Some(object) = state.objects.get(&id) else {
        return (0, 0);
    };
    // A commander is what the deck is built on: any other own card goes first.
    let is_the_commander = object.is_commander && !object.is_token;
    let worth = match (threatened, object.is_token, is_the_commander) {
        (true, _, _) | (false, true, _) => 0,
        (false, false, false) => A_CARD,
        (false, false, true) => 2 * A_CARD,
    };
    match harm {
        Harm::Taken => (worth, 0),
        // A token is gone, which is no better than a card that has to be paid for again.
        Harm::Returned if object.is_token => (HALF_A_CARD, 0),
        // Its mana has to be paid again, and would be lost with it if it weren't saved.
        Harm::Returned if threatened => (HALF_A_CARD, A_CARD + HALF_A_CARD),
        Harm::Returned if is_the_commander => (A_CARD, 0),
        Harm::Returned if enters_with_a_trigger(object) => (HALF_A_CARD, A_CARD),
        Harm::Returned => (HALF_A_CARD, 0),
        // CR 702.26b: a phased-out permanent is out of reach as well.
        Harm::Hampered
            if threatened && effects.iter().any(|e| matches!(e, Effect::PhaseOut { .. })) =>
        {
            (0, A_CARD)
        }
        Harm::Weakened if lethal_to_creature(state, id, effects) != Some(false) => (worth, 0),
        Harm::Weakened | Harm::Hampered => (0, 0),
    }
}

/// On the battlefield, or on the stack.
pub(super) fn is_in_play(state: &GameState, id: ObjectId) -> bool {
    state.stack.iter().any(|entry| entry.id == id)
        || state
            .objects
            .get(&id)
            .is_some_and(|object| object.zone == Zone::Battlefield)
}

fn enters_with_a_trigger(object: &GameObject) -> bool {
    !object.card_types.core_types.contains(&CoreType::Land) && has_immediate_etb_trigger(object)
}

/// What an instruction without a target of its own brings the AI.
fn gain(ctx: &PolicyContext<'_>, node: &Node<'_>) -> i32 {
    let effect = node.effect;
    if untargeted_effect_confirms_ai_payoff(ctx, effect) {
        return match effect {
            Effect::Draw { .. } | Effect::SearchLibrary { .. } => A_CARD,
            _ => HALF_A_CARD,
        };
    }
    // "Its controller", who is the AI when every target is its own.
    let gift = |to: &TargetFilter| {
        matches!(
            to,
            TargetFilter::ParentTargetController
                | TargetFilter::ParentTargetOwner
                | TargetFilter::ScopedPlayer
        )
    };
    match effect {
        Effect::Draw { target, .. } if gift(target) => A_CARD,
        Effect::RevealUntil { player, .. } | Effect::ExileFromTopUntil { player, .. }
            if gift(player) =>
        {
            A_CARD
        }
        Effect::CopyTokenOf { owner, .. }
            if gift(owner) || matches!(owner, TargetFilter::Controller) =>
        {
            A_CARD
        }
        Effect::Token { owner, .. } if gift(owner) => HALF_A_CARD,
        Effect::GainLife { player, .. } if gift(player) => HALF_A_CARD,
        Effect::SearchLibrary {
            target_player: Some(player),
            ..
        } if gift(player) => HALF_A_CARD,
        // "Each opponent loses 2 life."
        Effect::LoseLife { .. } if node.by_opponents => HALF_A_CARD,
        // A counter on the source itself.
        Effect::PutCounter {
            target: TargetFilter::SelfRef,
            ..
        } if effect_polarity(effect) == EffectPolarity::Beneficial => HALF_A_CARD,
        _ => 0,
    }
}

/// The permanents that a "destroy all", "damage to each", "all get -X/-X" or "return all"
/// falls on. One that also hits players has another point.
fn mass_harm_population(effect: &Effect) -> Option<&TargetFilter> {
    match effect {
        Effect::DestroyAll { target, .. }
        | Effect::BounceAll { target, .. }
        | Effect::DamageAll {
            target,
            player_filter: None,
            ..
        } => Some(target),
        Effect::PumpAll {
            power,
            toughness,
            target,
        } if !pt_value_is_non_negative(power) || !pt_value_is_non_negative(toughness) => {
            Some(target)
        }
        _ => None,
    }
}

/// How many own nontoken permanents a mass effect takes away, `None` if it hits, or may
/// hit, an opponent's, or if nothing of the AI's is lost by it.
fn own_only_population(
    ctx: &PolicyContext<'_>,
    source: &GameObject,
    effect: &Effect,
    population: &TargetFilter,
) -> Option<i32> {
    let (state, ai) = (ctx.state, ctx.ai_player);
    if mass_effect_has_opposing_population(ctx, source, population) != Some(false) {
        return None;
    }
    let context = FilterContext::from_source_with_controller(source.id, ai);
    let hit: Vec<&GameObject> = state
        .battlefield
        .iter()
        .filter_map(|id| state.objects.get(id))
        .filter(|object| match population {
            TargetFilter::None => object.card_types.core_types.contains(&CoreType::Creature),
            _ => matches_target_filter(state, object.id, population, &context),
        })
        .collect();
    if hit
        .iter()
        .any(|object| is_opponent(state, ai, object.controller))
    {
        return None;
    }
    let lost: Vec<_> = hit
        .into_iter()
        .filter(|object| !survives(object, effect))
        .collect();
    (!lost.is_empty()).then(|| lost.iter().filter(|object| !object.is_token).count() as i32)
}

/// CR 702.12b + CR 704.5f + CR 704.5g: whether a mass effect of a known size leaves this
/// permanent on the battlefield. An unknown size (X) counts as deadly.
fn survives(object: &GameObject, effect: &Effect) -> bool {
    let is_left_after = |loss: i32| {
        object.toughness(Reader::Outside).is_some_and(|toughness| {
            toughness - object.damage_marked(Reader::Outside) as i32 - loss > 0
        })
    };
    match effect {
        Effect::DestroyAll { .. } => object.has_keyword(&Keyword::Indestructible),
        Effect::DamageAll { amount, .. } => {
            object.has_keyword(&Keyword::Indestructible)
                || matches!(amount, QuantityExpr::Fixed { value } if is_left_after(*value))
        }
        Effect::PumpAll {
            toughness: PtValue::Fixed(change),
            ..
        } => is_left_after(-change),
        _ => false,
    }
}
