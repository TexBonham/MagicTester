//! Whether a spell that acts against an opponent finds anything of theirs to act on.
//!
//! For whoever watches the bot play, not for the bot: a counterspell that nobody gave
//! a reason to cast wasn't kept by mistake. It reads what a spell does the way the
//! bot's policies read it.

use engine::game::ability_utils::modal_spell_mode_ability_refs;
use engine::game::game_object::GameObject;
use engine::game::players::is_opponent;
use engine::game::targeting::find_legal_targets;
use engine::types::ability::{Effect, TargetFilter, TargetRef};
use engine::types::game_state::GameState;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::player::PlayerId;

use crate::cast_facts::{cast_facts_for_object, collect_definition_effects};
use crate::policies::anti_self_harm::{
    filter_can_reach_an_opponent, filter_is_object_population, is_return_of_the_target,
};
use crate::policies::effect_classify::{
    aura_polarity, effect_polarity, extract_target_filter, spell_resolution_effects, EffectPolarity,
};
use crate::policies::removal_lethality::has_opposing_population;

/// What a spell that acts against an opponent finds of theirs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerTargets {
    /// The spell doesn't act against an opponent, or one of its modes doesn't.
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
    if let Some(enchant) = enchant_filter(object) {
        return match aura_polarity(object) {
            EffectPolarity::Harmful => caster
                .targets(enchant)
                .unwrap_or(AnswerTargets::NotAnAnswer),
            EffectPolarity::Beneficial | EffectPolarity::Contextual => AnswerTargets::NotAnAnswer,
        };
    }
    if object.modal.is_none() {
        return caster.instructions(&spell_resolution_effects(&cast_facts_for_object(object)));
    }
    // A modal spell can be cast for any of its modes.
    modal_spell_mode_ability_refs(object)
        .map(|mode| caster.instructions(&collect_definition_effects(mode)))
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
    fn instructions(&self, effects: &[&Effect]) -> AnswerTargets {
        // Exiled to come back at once: that is for the caster's own creature.
        if effects.iter().any(|effect| is_return_of_the_target(effect)) {
            return AnswerTargets::NotAnAnswer;
        }
        let mut answer = AnswerTargets::NotAnAnswer;
        for effect in effects {
            if !matches!(effect_polarity(effect), EffectPolarity::Harmful) {
                continue;
            }
            match self.harm(effect) {
                Some(AnswerTargets::Present) => return AnswerTargets::Present,
                Some(found) => answer = found,
                None => {}
            }
        }
        answer
    }

    /// What a harmful effect finds; `None` if it isn't one against opponents.
    fn harm(&self, effect: &Effect) -> Option<AnswerTargets> {
        match effect {
            Effect::DamageAll {
                player_filter: Some(_),
                ..
            } => Some(AnswerTargets::Present),
            Effect::DestroyAll { target, .. }
            | Effect::DamageAll { target, .. }
            | Effect::BounceAll { target, .. } => Some(found(
                has_opposing_population(self.state, self.player, self.object, target)
                    != Some(false),
            )),
            effect => self.targets(extract_target_filter(effect)?),
        }
    }

    /// What `filter` can target; `None` if it only means the caster or what they have.
    fn targets(&self, filter: &TargetFilter) -> Option<AnswerTargets> {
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
                TargetRef::Object(id) => self
                    .state
                    .objects
                    .get(&id)
                    .is_some_and(|object| opponents(object.controller)),
            });
        Some(found(any))
    }
}

fn found(any: bool) -> AnswerTargets {
    if any {
        AnswerTargets::Present
    } else {
        AnswerTargets::Missing
    }
}

/// What an Aura spell can enchant.
fn enchant_filter(object: &GameObject) -> Option<&TargetFilter> {
    object
        .card_types
        .subtypes
        .iter()
        .any(|subtype| subtype == "Aura")
        .then(|| {
            object.keywords.iter().find_map(|keyword| match keyword {
                Keyword::Enchant(filter) => Some(filter),
                _ => None,
            })
        })
        .flatten()
}
