//! Whether a spell that acts against an opponent finds anything of theirs to act on.
//!
//! For whoever watches the bot play, and for a bot that plays to win fast: a counterspell
//! that nobody gave a reason to cast isn't kept by mistake. The ordinary bots don't ask. It
//! reads what a spell does the way the bot's policies read it, and further where they leave
//! open whom an effect harms.

use engine::game::ability_utils::modal_spell_mode_ability_refs;
use engine::game::effects::matches_player_scope;
use engine::game::filter::{is_land_type, matches_target_filter, FilterContext};
use engine::game::game_object::GameObject;
use engine::game::players::is_opponent;
use engine::game::quantity::resolve_quantity;
use engine::game::targeting::find_legal_targets;
use engine::types::ability::{
    AbilityDefinition, ContinuousModification, ControllerRef, Effect, EffectScope, FilterProp,
    PtValue, QuantityExpr, ResolvedAbility, TapStateChange, TargetFilter, TargetRef,
    TriggerDefinition, TypeFilter, TypedFilter,
};
use engine::types::card_type::CoreType;
use engine::types::game_state::GameState;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::player::PlayerId;
use engine::types::statics::StaticMode;
use engine::types::triggers::TriggerMode;
use engine::types::zones::Zone;

use crate::cast_facts::{cast_facts_for_object, collect_definitions, CastFacts};
use crate::policies::anti_self_harm::is_return_of_the_target;
use crate::policies::effect_classify::{
    aura_polarity, effect_polarity, extract_target_filter, pt_value_is_non_negative, EffectPolarity,
};

/// What a spell that acts against an opponent finds of theirs. Their lands alone are
/// nothing to act on, unless the spell can only hit lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerTargets {
    /// The spell doesn't act against an opponent, or it has another use as well.
    NotAnAnswer,
    Missing,
    Present,
}

/// What `spell`, cast by `player` now, would find of an opponent's to act on. Whether
/// it can be paid for doesn't matter.
pub fn answer_targets(state: &GameState, player: PlayerId, spell: ObjectId) -> AnswerTargets {
    let Some(object) = state.objects.get(&spell) else {
        return AnswerTargets::NotAnAnswer;
    };
    let caster = Caster {
        state,
        player,
        object,
    };
    if let Some(enchant) = burdened_by(object) {
        return caster
            .legal_targets(enchant)
            .unwrap_or(AnswerTargets::NotAnAnswer);
    }
    let facts = cast_facts_for_object(object);
    if let Some(entering) = only_acts_on_entering(&facts) {
        return caster.instructions(&entering);
    }
    if object.modal.is_none() {
        let spell_does: Vec<_> = facts
            .primary_effects
            .iter()
            .copied()
            .flat_map(collect_definitions)
            .collect();
        return caster.instructions(&spell_does);
    }
    // A modal spell can be cast for any of its modes.
    modal_spell_mode_ability_refs(object)
        .map(|mode| caster.instructions(&collect_definitions(mode)))
        .reduce(|one, other| match (one, other) {
            (AnswerTargets::NotAnAnswer, _) | (_, AnswerTargets::NotAnAnswer) => {
                AnswerTargets::NotAnAnswer
            }
            (AnswerTargets::Present, _) | (_, AnswerTargets::Present) => AnswerTargets::Present,
            (AnswerTargets::Missing, AnswerTargets::Missing) => AnswerTargets::Missing,
        })
        .unwrap_or(AnswerTargets::NotAnAnswer)
}

/// The same for an ability of `source` that `player` could activate now.
pub(crate) fn answer_targets_of_ability(
    state: &GameState,
    player: PlayerId,
    source: ObjectId,
    ability: &AbilityDefinition,
) -> AnswerTargets {
    let Some(object) = state.objects.get(&source) else {
        return AnswerTargets::NotAnAnswer;
    };
    let caster = Caster {
        state,
        player,
        object,
    };
    caster.instructions(&collect_definitions(ability))
}

struct Caster<'a> {
    state: &'a GameState,
    player: PlayerId,
    object: &'a GameObject,
}

impl Caster<'_> {
    /// All that one spell or one mode does.
    fn instructions(&self, steps: &[&AbilityDefinition]) -> AnswerTargets {
        // Exiled to come back: that is for the caster's own creature.
        if steps.iter().any(|step| brings_back(&step.effect))
            && steps.iter().any(|step| exiles(&step.effect))
        {
            return AnswerTargets::NotAnAnswer;
        }
        let mut answer = AnswerTargets::NotAnAnswer;
        // What "it" and "them" stand for.
        let mut meant = None;
        // Whether the spell can be cast without the harm that finds nothing.
        let mut spares_the_harm = true;
        let mut helps_an_own_thing = false;
        for step in steps {
            let is_use_enough = match answer {
                AnswerTargets::NotAnAnswer => serves_the_caster(step),
                AnswerTargets::Missing | AnswerTargets::Present => {
                    spares_the_harm && self.brings_the_caster_something(step)
                }
            };
            if is_use_enough {
                return AnswerTargets::NotAnAnswer;
            }
            match self.harm(step, meant) {
                Some(AnswerTargets::Present) => return AnswerTargets::Present,
                Some(found) => {
                    answer = found;
                    spares_the_harm &= self.can_be_left_out(step);
                }
                None => helps_an_own_thing |= helps_the_casters_target(step),
            }
            meant = named_by(&step.effect, meant);
        }
        if spares_the_harm && helps_an_own_thing {
            return AnswerTargets::NotAnAnswer;
        }
        answer
    }

    /// Whether a harmful instruction that finds nothing of an opponent's does no harm either:
    /// "up to one target", or all of a kind of which the caster has none.
    fn can_be_left_out(&self, step: &AbilityDefinition) -> bool {
        let Some(filter) = means_all(&step.effect) else {
            return takes_no_target(step);
        };
        let hits_the_caster = step.player_scope.as_ref().is_none_or(|scope| {
            matches_player_scope(self.state, self.player, scope, self.player, self.object.id)
        });
        let creatures = TargetFilter::Typed(TypedFilter::creature());
        let filter = match filter {
            TargetFilter::None => &creatures,
            filter => filter,
        };
        let context = FilterContext::from_source_with_controller(self.object.id, self.player);
        !hits_the_caster
            || whose(filter) == Whose::Opponents
            || !self.state.battlefield.iter().any(|&id| {
                self.state
                    .objects
                    .get(&id)
                    .is_some_and(|object| object.controller == self.player)
                    && matches_target_filter(self.state, id, filter, &context)
            })
    }

    /// Like [`serves_the_caster`], for an instruction after the harm: it may count what was
    /// harmed, or be for whoever had it.
    fn brings_the_caster_something(&self, step: &AbilityDefinition) -> bool {
        let is_some = |count: &QuantityExpr| {
            count.contains_x()
                || resolve_quantity(self.state, count, self.player, self.object.id) > 0
        };
        serves_the_caster(step)
            && match &*step.effect {
                Effect::Token { owner, count, .. } => {
                    *owner == TargetFilter::Controller && is_some(count)
                }
                Effect::Draw { count, .. } => is_some(count),
                _ => true,
            }
    }

    /// What a harmful instruction finds; `None` if it isn't one against opponents.
    fn harm(
        &self,
        step: &AbilityDefinition,
        meant: Option<&TargetFilter>,
    ) -> Option<AnswerTargets> {
        let effect = &*step.effect;
        let targets = |filter: &TargetFilter| match filter {
            TargetFilter::ParentTarget => self.targets(step, meant?),
            filter => self.targets(step, filter),
        };
        let all = |filter: &TargetFilter| match filter {
            TargetFilter::ParentTarget => self.targets(step, meant?),
            // "All creatures", as the engine reads it.
            TargetFilter::None => {
                self.population(step, &TargetFilter::Typed(TypedFilter::creature()))
            }
            filter => self.population(step, filter),
        };
        match effect {
            Effect::DamageAll {
                player_filter: Some(_),
                ..
            } => Some(AnswerTargets::Present),
            Effect::DestroyAll { target, .. }
            | Effect::DamageAll { target, .. }
            | Effect::BounceAll { target, .. }
            | Effect::GainControlAll { target, .. }
            | Effect::SetTapState {
                target,
                scope: EffectScope::All,
                state: TapStateChange::Tap,
            }
            | Effect::ChangeZoneAll {
                target,
                origin: None | Some(Zone::Battlefield | Zone::Graveyard),
                destination: Zone::Exile | Zone::Library | Zone::Graveyard,
                ..
            } => all(target),
            Effect::PumpAll {
                power,
                toughness,
                target,
            } if shrinks(power, toughness) => all(target),
            Effect::ChooseAndSacrificeRest {
                sacrifice_filter, ..
            } => all(sacrifice_filter),
            Effect::Sacrifice { target, .. } => {
                let by_others = step.player_scope.is_some()
                    || matches!(whose(target), Whose::Opponents | Whose::OfAChosenPlayer);
                by_others.then(|| self.population(step, target)).flatten()
            }
            Effect::GainControl { target, .. } => targets(target),
            Effect::PutAtLibraryPosition { target, .. }
            | Effect::ChangeZone {
                target,
                destination: Zone::Library,
                ..
            } => is_in_play(target).then(|| targets(target)).flatten(),
            // "Permanents your opponents control lose hexproof": no use without any.
            Effect::GenericEffect {
                static_abilities,
                target: None,
                ..
            } => static_abilities
                .iter()
                .map(|gets| {
                    gets.affected
                        .as_ref()
                        .filter(|affected| whose(affected) == Whose::Opponents)
                        .and_then(all)
                })
                .collect::<Option<Vec<_>>>()?
                .into_iter()
                .reduce(|one, other| match one {
                    AnswerTargets::Present => one,
                    AnswerTargets::Missing | AnswerTargets::NotAnAnswer => other,
                }),
            // What "it" gets until the end of the turn can be a trick for an own creature.
            Effect::GenericEffect {
                target: Some(TargetFilter::ParentTarget),
                ..
            } => None,
            effect if effect_polarity(effect) == EffectPolarity::Harmful => {
                targets(extract_target_filter(effect)?)
            }
            _ => None,
        }
    }

    /// What `filter` can target; `None` if it only means the caster or what they have.
    fn targets(&self, step: &AbilityDefinition, filter: &TargetFilter) -> Option<AnswerTargets> {
        match whose(filter) {
            Whose::OfAChosenPlayer => self.population(step, filter),
            Whose::Anyones | Whose::Opponents | Whose::TheCasters | Whose::OfTheTargetsPlayer => {
                self.legal_targets(filter)
            }
        }
    }

    fn legal_targets(&self, filter: &TargetFilter) -> Option<AnswerTargets> {
        if filter.is_context_ref()
            || matches!(whose(filter), Whose::TheCasters | Whose::OfTheTargetsPlayer)
        {
            return None;
        }
        let opponents = |player: PlayerId| is_opponent(self.state, self.player, player);
        let any = find_legal_targets(self.state, filter, self.player, self.object.id)
            .into_iter()
            .any(|target| match target {
                TargetRef::Player(player) => opponents(player),
                TargetRef::Object(id) => self.state.objects.get(&id).is_some_and(|object| {
                    opponents(object.controller) && worth_an_answer(object, filter)
                }),
            });
        Some(found(any))
    }

    /// What an instruction for all of a kind finds, or one that lets the players
    /// choose; `None` if it leaves opponents alone.
    fn population(&self, step: &AbilityDefinition, filter: &TargetFilter) -> Option<AnswerTargets> {
        let scope = step.player_scope.as_ref();
        let left_alone = match whose(filter) {
            // Each player named by the scope is "you".
            Whose::TheCasters => scope.is_none(),
            Whose::OfTheTargetsPlayer => true,
            Whose::Anyones | Whose::Opponents | Whose::OfAChosenPlayer => false,
        };
        if filter.is_context_ref() || left_alone {
            return None;
        }
        let opponents: Vec<PlayerId> = self
            .state
            .players
            .iter()
            .filter(|seat| !seat.is_eliminated && is_opponent(self.state, self.player, seat.id))
            .map(|seat| seat.id)
            .filter(|&seat| {
                scope.is_none_or(|scope| {
                    matches_player_scope(self.state, seat, scope, self.player, self.object.id)
                })
            })
            .collect();
        if opponents.is_empty() {
            return None;
        }
        Some(found(opponents.into_iter().any(|opponent| {
            // As if they were the target player, or the one whose turn it is to do it.
            let mut ability = ResolvedAbility::new(
                (*step.effect).clone(),
                vec![TargetRef::Player(opponent)],
                self.object.id,
                if scope.is_some() {
                    opponent
                } else {
                    self.player
                },
            );
            ability.scoped_player = Some(opponent);
            let context = FilterContext::from_ability(&ability);
            let zone = match filter.extract_in_zone() {
                Some(Zone::Graveyard) => self.state.graveyard_of(opponent),
                _ => &self.state.battlefield,
            };
            zone.iter().any(|&id| {
                self.state.objects.get(&id).is_some_and(|object| {
                    object.controller == opponent
                        && worth_an_answer(object, filter)
                        && !(spares_the_indestructible(&step.effect)
                            && object.has_keyword(&Keyword::Indestructible))
                        && matches_target_filter(self.state, id, filter, &context)
                })
            })
        })))
    }
}

fn found(any: bool) -> AnswerTargets {
    if any {
        AnswerTargets::Present
    } else {
        AnswerTargets::Missing
    }
}

/// Everyone has lands, so a land is only worth an answer that can't hit anything else.
fn worth_an_answer(object: &GameObject, filter: &TargetFilter) -> bool {
    let types = &object.card_types.core_types;
    types.iter().any(|kind| *kind != CoreType::Land) || only_hits_lands(filter)
}

fn only_hits_lands(filter: &TargetFilter) -> bool {
    match filter {
        TargetFilter::Typed(typed) => typed.type_filters.iter().any(is_a_land),
        TargetFilter::And { filters } => filters.iter().any(only_hits_lands),
        TargetFilter::Or { filters } => filters.iter().all(only_hits_lands),
        _ => false,
    }
}

fn is_a_land(filter: &TypeFilter) -> bool {
    match filter {
        TypeFilter::Land => true,
        TypeFilter::Subtype(subtype) => is_land_type(subtype),
        TypeFilter::AnyOf(filters) => filters.iter().all(is_a_land),
        _ => false,
    }
}

/// Whose things a filter means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Whose {
    Anyones,
    Opponents,
    TheCasters,
    /// Of a player who is a target, or who has to do it. What they have is only chosen
    /// with them.
    OfAChosenPlayer,
    /// Of whoever has the target: something that only comes with the target.
    OfTheTargetsPlayer,
}

fn whose(filter: &TargetFilter) -> Whose {
    match filter {
        TargetFilter::Typed(typed) => {
            let owner = typed.properties.iter().find_map(|property| match property {
                FilterProp::Owned { controller } => Some(controller),
                _ => None,
            });
            match typed.controller.as_ref().or(owner) {
                Some(ControllerRef::You) => Whose::TheCasters,
                Some(ControllerRef::Opponent | ControllerRef::DefendingPlayer { .. }) => {
                    Whose::Opponents
                }
                Some(
                    ControllerRef::TargetPlayer
                    | ControllerRef::TargetOpponent
                    | ControllerRef::ScopedPlayer,
                ) => Whose::OfAChosenPlayer,
                Some(ControllerRef::ParentTargetController | ControllerRef::ParentTargetOwner) => {
                    Whose::OfTheTargetsPlayer
                }
                _ => Whose::Anyones,
            }
        }
        TargetFilter::And { filters } => filters
            .iter()
            .map(whose)
            .find(|whose| *whose != Whose::Anyones)
            .unwrap_or(Whose::Anyones),
        TargetFilter::Or { filters } => {
            let mut all = filters.iter().map(whose);
            let first = all.next().unwrap_or(Whose::Anyones);
            if all.all(|other| other == first) {
                first
            } else {
                Whose::Anyones
            }
        }
        _ => Whose::Anyones,
    }
}

/// On the battlefield, or a spell on its way there.
fn is_in_play(filter: &TargetFilter) -> bool {
    match filter.extract_in_zone() {
        None | Some(Zone::Battlefield | Zone::Stack) => true,
        Some(Zone::Library | Zone::Hand | Zone::Graveyard | Zone::Exile | Zone::Command) => false,
    }
}

/// Reason enough to cast a spell that begins with it, whatever else it does.
fn serves_the_caster(step: &AbilityDefinition) -> bool {
    step.condition.is_none()
        && step.player_scope.is_none()
        && matches!(
            &*step.effect,
            Effect::Token { .. }
                | Effect::Draw {
                    target: TargetFilter::Controller,
                    ..
                }
                | Effect::Investigate
                | Effect::SearchLibrary { .. }
                | Effect::Dig { .. }
                | Effect::Mana { .. }
        )
}

/// A bonus, a counter or the like for a target of the caster's own.
fn helps_the_casters_target(step: &AbilityDefinition) -> bool {
    step.condition.is_none()
        && effect_polarity(&step.effect) == EffectPolarity::Beneficial
        && extract_target_filter(&step.effect)
            .is_some_and(|filter| whose(filter) == Whose::TheCasters)
}

/// "Up to one target creature".
pub(crate) fn takes_no_target(step: &AbilityDefinition) -> bool {
    step.multi_target
        .as_ref()
        .is_some_and(|targets| targets.min == QuantityExpr::Fixed { value: 0 })
}

/// The filter of a harmful instruction that hits all of a kind.
fn means_all(effect: &Effect) -> Option<&TargetFilter> {
    match effect {
        Effect::DestroyAll { target, .. }
        | Effect::DamageAll { target, .. }
        | Effect::BounceAll { target, .. }
        | Effect::GainControlAll { target, .. }
        | Effect::ChangeZoneAll { target, .. }
        | Effect::PumpAll { target, .. }
        | Effect::Sacrifice { target, .. }
        | Effect::ChooseAndSacrificeRest {
            sacrifice_filter: target,
            ..
        }
        | Effect::SetTapState {
            target,
            scope: EffectScope::All,
            ..
        } => Some(target),
        _ => None,
    }
}

/// What "it" or "them" stands for after `effect`, if it stood for `meant` before.
fn named_by<'a>(effect: &'a Effect, meant: Option<&'a TargetFilter>) -> Option<&'a TargetFilter> {
    let named = match effect {
        Effect::TargetOnly { target }
        // Also what is untapped first, to be taken over then.
        | Effect::SetTapState { target, .. }
        | Effect::DestroyAll { target, .. }
        | Effect::ChangeZoneAll { target, .. } => Some(target),
        effect => extract_target_filter(effect),
    };
    match (named, effect) {
        (Some(filter), Effect::SetTapState { .. }) if !filter.is_context_ref() => Some(filter),
        // Something good for a creature: what follows is for that one as well.
        (Some(_), effect) if effect_polarity(effect) == EffectPolarity::Beneficial => None,
        (Some(filter), _) if !filter.is_context_ref() => Some(filter),
        _ => meant,
    }
}

fn shrinks(power: &PtValue, toughness: &PtValue) -> bool {
    !(pt_value_is_non_negative(power) && pt_value_is_non_negative(toughness))
}

fn spares_the_indestructible(effect: &Effect) -> bool {
    matches!(effect, Effect::DestroyAll { .. } | Effect::DamageAll { .. })
}

fn exiles(effect: &Effect) -> bool {
    matches!(
        effect,
        Effect::ChangeZone {
            destination: Zone::Exile,
            ..
        } | Effect::ChangeZoneAll {
            destination: Zone::Exile,
            ..
        }
    )
}

/// Puts what was exiled back onto the battlefield, at once or later.
fn brings_back(effect: &Effect) -> bool {
    match effect {
        Effect::ChangeZoneAll {
            destination: Zone::Battlefield,
            ..
        } => true,
        Effect::CreateDelayedTrigger { effect, .. } => collect_definitions(effect)
            .iter()
            .any(|step| brings_back(&step.effect)),
        effect => is_return_of_the_target(effect),
    }
}

/// What an Aura enchants to the harm of whoever controls it.
fn burdened_by(object: &GameObject) -> Option<&TargetFilter> {
    let enchant = object
        .keywords
        .iter()
        .find_map(|keyword| match keyword {
            Keyword::Enchant(filter) => Some(filter),
            _ => None,
        })
        .filter(|_| {
            object
                .card_types
                .subtypes
                .iter()
                .any(|subtype| subtype == "Aura")
        })
        // An Aura on a card in a graveyard brings it back.
        .filter(|enchant| is_in_play(enchant))?;
    let takes_it_away = object
        .static_definitions
        .iter_unchecked()
        .flat_map(|definition| &definition.modifications)
        .any(|modification| match modification {
            ContinuousModification::ChangeController
            | ContinuousModification::ChangeControllerToDesignation { .. } => true,
            ContinuousModification::SetCardTypes { core_types } => {
                !core_types.contains(&CoreType::Creature)
            }
            _ => false,
        });
    (takes_it_away || aura_polarity(object) == EffectPolarity::Harmful).then_some(enchant)
}

/// What a permanent does when it enters, if it is of no use afterwards, as an enchantment
/// that exiles something for as long as it stays. A creature stays to fight.
fn only_acts_on_entering<'a>(facts: &CastFacts<'a>) -> Option<Vec<&'a AbilityDefinition>> {
    let object = facts.object;
    let types = &object.card_types;
    let is_aura = types.subtypes.iter().any(|subtype| subtype == "Aura");
    let has_another_use = !types
        .core_types
        .iter()
        .all(|kind| matches!(kind, CoreType::Artifact | CoreType::Enchantment))
        || object
            .abilities
            .iter()
            .any(|ability| ability.activation_zone != Some(Zone::Hand))
        || object
            .keywords
            .iter()
            .any(|keyword| matches!(keyword, Keyword::Crew { .. }))
        || object
            .trigger_definitions
            .iter_unchecked()
            .any(|entry| !is_for_entering_or_leaving(&entry.definition))
        || object.replacement_definitions.iter_unchecked().next().is_some()
        // What an Aura does for its creature is worth less than what it exiles.
        || !is_aura
            && object.static_definitions.iter_unchecked().any(|definition| {
                !matches!(
                    definition.mode,
                    StaticMode::CantBeCast { .. } | StaticMode::ModifyCost { .. }
                )
            });
    if has_another_use {
        return None;
    }
    let entering: Vec<_> = facts
        .immediate_etb_triggers
        .iter()
        .filter_map(|trigger| trigger.execute.as_deref())
        .flat_map(collect_definitions)
        .collect();
    let is_there_for_that = if is_aura {
        entering.iter().any(|step| exiles(&step.effect))
    } else {
        !entering.is_empty()
    };
    is_there_for_that.then_some(entering)
}

fn is_for_entering_or_leaving(trigger: &TriggerDefinition) -> bool {
    trigger.valid_card == Some(TargetFilter::SelfRef)
        && (trigger.mode == TriggerMode::LeavesBattlefield
            || (trigger.mode == TriggerMode::ChangesZone
                && (trigger.destination == Some(Zone::Battlefield)
                    || trigger.origin == Some(Zone::Battlefield))))
}
