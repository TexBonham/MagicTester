//! Whether a spell that acts against an opponent finds anything of theirs to act on.
//!
//! For whoever watches the bot play, not for the bot: a counterspell that nobody gave
//! a reason to cast wasn't kept by mistake. It reads what a spell does the way the
//! bot's policies read it, and further where they leave open whom an effect harms.

use engine::game::ability_utils::modal_spell_mode_ability_refs;
use engine::game::effects::matches_player_scope;
use engine::game::filter::{is_land_type, matches_target_filter, FilterContext};
use engine::game::game_object::GameObject;
use engine::game::players::is_opponent;
use engine::game::targeting::find_legal_targets;
use engine::types::ability::{
    AbilityDefinition, ContinuousModification, ControllerRef, Effect, EffectScope, PtValue,
    ResolvedAbility, TapStateChange, TargetFilter, TargetRef, TriggerDefinition, TypeFilter,
    TypedFilter,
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
use crate::policies::anti_self_harm::{
    filter_can_reach_an_opponent, filter_is_object_population, is_return_of_the_target,
};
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
        for step in steps {
            if answer == AnswerTargets::NotAnAnswer && serves_the_caster(&step.effect) {
                return AnswerTargets::NotAnAnswer;
            }
            match self.harm(step, meant) {
                Some(AnswerTargets::Present) => return AnswerTargets::Present,
                Some(found) => answer = found,
                None => {}
            }
            meant = named_by(&step.effect).or(meant);
        }
        answer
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
            Effect::Sacrifice { target, .. } => (step.player_scope.is_some()
                || belongs_to_someone_else(target))
            .then(|| self.population(step, target))
            .flatten(),
            Effect::GainControl { target, .. } => targets(target),
            Effect::PutAtLibraryPosition { target, .. }
            | Effect::ChangeZone {
                target,
                destination: Zone::Library,
                ..
            } => is_in_play(target).then(|| targets(target)).flatten(),
            effect if effect_polarity(effect) == EffectPolarity::Harmful => {
                targets(extract_target_filter(effect)?)
            }
            _ => None,
        }
    }

    /// What `filter` can target; `None` if it only means the caster or what they have.
    fn targets(&self, step: &AbilityDefinition, filter: &TargetFilter) -> Option<AnswerTargets> {
        if belongs_to_a_target_player(filter) {
            return self.population(step, filter);
        }
        self.legal_targets(filter)
    }

    fn legal_targets(&self, filter: &TargetFilter) -> Option<AnswerTargets> {
        if filter.is_context_ref()
            || (filter_is_object_population(filter) && !filter_can_reach_an_opponent(filter))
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
        if filter.is_context_ref() || (scope.is_none() && !filter_can_reach_an_opponent(filter)) {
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

/// Whether a player named by the filter has to do it, and not the caster.
fn belongs_to_someone_else(filter: &TargetFilter) -> bool {
    match filter {
        TargetFilter::Typed(typed) => typed
            .controller
            .as_ref()
            .is_some_and(|controller| *controller != ControllerRef::You),
        TargetFilter::And { filters } | TargetFilter::Or { filters } => {
            filters.iter().any(belongs_to_someone_else)
        }
        _ => false,
    }
}

/// Whether the players are targets, and what they have is only chosen with them.
fn belongs_to_a_target_player(filter: &TargetFilter) -> bool {
    match filter {
        TargetFilter::Typed(typed) => matches!(
            typed.controller,
            Some(ControllerRef::TargetPlayer | ControllerRef::TargetOpponent)
        ),
        TargetFilter::And { filters } | TargetFilter::Or { filters } => {
            filters.iter().any(belongs_to_a_target_player)
        }
        _ => false,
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
fn serves_the_caster(effect: &Effect) -> bool {
    matches!(
        effect,
        Effect::Token { .. }
            | Effect::Draw {
                target: TargetFilter::Controller,
                ..
            }
            | Effect::SearchLibrary { .. }
            | Effect::Dig { .. }
            | Effect::Mana { .. }
    )
}

/// The filter that a later "it" or "them" refers to.
fn named_by(effect: &Effect) -> Option<&TargetFilter> {
    let filter = match effect {
        Effect::TargetOnly { target }
        | Effect::SetTapState { target, .. }
        | Effect::DestroyAll { target, .. }
        | Effect::ChangeZoneAll { target, .. } => target,
        effect => extract_target_filter(effect)?,
    };
    (!filter.is_context_ref()).then_some(filter)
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
        // What an Aura does for its creature is worth less than what it answers.
        || !is_aura
            && object.static_definitions.iter_unchecked().any(|definition| {
                !matches!(
                    definition.mode,
                    StaticMode::CantBeCast { .. } | StaticMode::ModifyCost { .. }
                )
            });
    if has_another_use || facts.immediate_etb_triggers.is_empty() {
        return None;
    }
    Some(
        facts
            .immediate_etb_triggers
            .iter()
            .filter_map(|trigger| trigger.execute.as_deref())
            .flat_map(collect_definitions)
            .collect(),
    )
}

fn is_for_entering_or_leaving(trigger: &TriggerDefinition) -> bool {
    trigger.valid_card == Some(TargetFilter::SelfRef)
        && (trigger.mode == TriggerMode::LeavesBattlefield
            || (trigger.mode == TriggerMode::ChangesZone
                && (trigger.destination == Some(Zone::Battlefield)
                    || trigger.origin == Some(Zone::Battlefield))))
}
