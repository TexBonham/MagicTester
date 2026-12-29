//! The order of an own main phase: which of the moves that the bot wants comes first.

use engine::game::casting::effective_spell_cost;
use engine::game::game_object::GameObject;
use engine::game::mana_sources::unused_mana;
use engine::types::ability::{AbilityKind, CostCategory};
use engine::types::actions::GameAction;
use engine::types::game_state::{GameState, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

use super::attack::hits_harder;
use super::library::spare_the_library;
use crate::cast_facts::{effective_activated_ability, is_cast_family_action};
use crate::features::landfall::ability_searches_library_for_land;
use crate::features::mana_ramp::{chain_has_mana_effect, is_ramp_piece_parts};
use crate::features::DeckFeatures;
use crate::policies::fetch_land_patience::fetches_an_untapped_land;
use crate::policies::x_cast_gate::activated_x_manacost;

/// For each mana that would be left over although another choice of spells uses it. More than
/// what the other policies' opinions about two spells usually differ by.
const WASTED_MANA: f64 = 1.0;
/// An X spell takes what the others leave: it grows with the mana of later turns.
const X_COMES_LAST: f64 = 1.0;
/// For a mana maker in the first turns: more than what a creature brings by the other
/// policies, and three mana that are left over this turn.
const MANA_MAKER_FIRST: f64 = 4.0;
/// So many own turns a mana maker comes before everything else. It pays for itself in the
/// turns after it, and there must be some.
const MANA_MAKER_TURNS: u32 = 4;
/// How far above passing a spell stays at least, whatever its place among the others is.
const STILL_WANTED: f64 = 0.5;
/// How far below passing a move goes that has to wait for another.
const WAITS_ITS_TURN: f64 = 5.0;

/// The spells that the bot wants to cast now, and the mana for them.
struct WantedSpells {
    mana: u32,
    /// With what each of them costs, an X spell all that there is.
    spells: Vec<(ObjectId, u32)>,
    /// Those with an X.
    for_x: Vec<ObjectId>,
}

impl WantedSpells {
    fn of(state: &GameState, player: PlayerId, wanted: impl Iterator<Item = ObjectId>) -> Self {
        let mana = mana_to_spend(state, player);
        let mut spells: Vec<(ObjectId, u32)> = Vec::new();
        let mut for_x = Vec::new();
        for spell in wanted {
            if spells.iter().any(|(known, _)| *known == spell) {
                continue;
            }
            let cost = match effective_spell_cost(state, player, spell) {
                Some(cost) if cost.has_x() => {
                    for_x.push(spell);
                    mana
                }
                Some(cost) => cost.mana_value().min(mana),
                None => continue,
            };
            spells.push((spell, cost));
        }
        Self {
            mana,
            spells,
            for_x,
        }
    }

    /// What a spell's place among them is worth: the ones that use the turn's mana best come
    /// first, X takes the rest, and in the first turns the mana makers come before all.
    fn place_of(&self, state: &GameState, player: PlayerId, spell: ObjectId) -> f64 {
        let wasted = self.most_mana_used(None) - self.most_mana_used(Some(spell));
        let is_early = state.players[usize::from(player.0)].turns_taken <= MANA_MAKER_TURNS;
        let first = if is_early && state.objects.get(&spell).is_some_and(makes_mana) {
            MANA_MAKER_FIRST
        } else {
            0.0
        };
        let last = if self.for_x.contains(&spell) && self.has_another(spell) {
            X_COMES_LAST
        } else {
            0.0
        };
        first - last - WASTED_MANA * f64::from(wasted)
    }

    /// Whether there is a spell besides this one that isn't cast for X.
    fn has_another(&self, spell: ObjectId) -> bool {
        self.spells
            .iter()
            .any(|(other, _)| *other != spell && !self.for_x.contains(other))
    }

    /// The most mana that the spells can use together, `first` being one of them.
    fn most_mana_used(&self, first: Option<ObjectId>) -> u32 {
        const HIGHEST: u32 = u128::BITS - 1;
        let cost_of_first = first
            .and_then(|first| self.spells.iter().find(|(spell, _)| *spell == first))
            .map_or(0, |(_, cost)| *cost);
        // Bit n is set if some of them cost n mana together.
        let sums = self
            .spells
            .iter()
            .filter(|(spell, _)| Some(*spell) != first)
            .fold(1_u128 << cost_of_first.min(HIGHEST), |sums, (_, cost)| {
                sums | sums.checked_shl(*cost).unwrap_or(0)
            });
        let too_much = HIGHEST.saturating_sub(self.mana);
        (sums << too_much)
            .checked_ilog2()
            .map_or(0, |highest| highest - too_much)
    }
}

/// What the bot can still spend this turn.
fn mana_to_spend(state: &GameState, player: PlayerId) -> u32 {
    let floating = state.players[usize::from(player.0)].mana_pool.total() as u32;
    unused_mana(state, player).saturating_add(floating)
}

/// A permanent or spell that leaves its player with more mana in the turns after it.
fn makes_mana(object: &GameObject) -> bool {
    is_ramp_piece_parts(
        &object.card_types.core_types,
        &object.abilities,
        object.static_definitions.as_slice(),
    ) || object.abilities.iter().any(|ability| {
        ability.kind == AbilityKind::Activated && ability_searches_library_for_land(ability)
    }) || object
        .trigger_definitions
        .iter_unchecked()
        .filter_map(|entry| entry.definition.execute.as_deref())
        .any(|execute| chain_has_mana_effect(execute) || ability_searches_library_for_land(execute))
}

/// Puts the moves of an own main phase in order. First comes what costs no mana and changes
/// what the mana can do: the land of the turn, a fetch land, an ability for the tap alone.
/// Then come the spells that the bot wants, and what else costs mana only gets what they
/// leave. `scored` are all moves that the bot allows itself, so one that something forbids
/// holds up nothing.
pub(crate) fn put_in_order(
    state: &GameState,
    player: PlayerId,
    features: &DeckFeatures,
    scored: &mut [(GameAction, f64)],
) {
    order_the_main_phase(state, player, features, scored);
    spare_the_library(state, player, scored);
}

fn order_the_main_phase(
    state: &GameState,
    player: PlayerId,
    features: &DeckFeatures,
    scored: &mut [(GameAction, f64)],
) {
    let is_own_main_phase = matches!(state.waiting_for, WaitingFor::Priority { .. })
        && state.active_player == player
        && matches!(state.phase, Phase::PreCombatMain | Phase::PostCombatMain)
        && state.stack.is_empty();
    let pass = scored
        .iter()
        .find(|(action, _)| *action == GameAction::PassPriority)
        .map(|(_, score)| *score);
    let Some(pass) = pass.filter(|_| is_own_main_phase) else {
        return;
    };
    order_the_spells(state, player, pass, scored);
    let wants = |scored: &[(GameAction, f64)], is_it: &dyn Fn(&GameAction) -> bool| {
        scored
            .iter()
            .any(|(action, score)| *score > pass && is_it(action))
    };
    let costs = |action: &GameAction| {
        effective_activated_ability(state, action)
            .map(|ability| ability.cost_categories())
            .unwrap_or_default()
    };
    let costs_mana = |action: &GameAction| costs(action).contains(&CostCategory::ManaOnly);
    let is_free = |action: &GameAction| {
        matches!(action, GameAction::PlayLand { .. })
            || fetches_an_untapped_land(state, action)
            || costs(action) == [CostCategory::TapsSelf]
    };
    // What a land triggers is better cast before it.
    let is_a_payoff = |action: &GameAction| {
        matches!(action, GameAction::CastSpell { object_id, .. }
        if state.objects.get(object_id).is_some_and(|spell| {
            features.landfall.payoff_names.contains(&spell.name)
        }))
    };
    let arms_an_attacker = |action: &GameAction| {
        let GameAction::ActivateAbility { source_id, .. } = action else {
            return false;
        };
        state.objects.get(source_id).is_some_and(|source| {
            effective_activated_ability(state, action)
                .is_some_and(|ability| hits_harder(state, player, source, &ability))
        })
    };
    if wants(scored, &is_free) {
        hold_back(scored, pass, |action| {
            costs_mana(action) || (is_cast_family_action(action) && !is_a_payoff(action))
        });
    }
    if wants(scored, &is_cast_family_action) {
        hold_back(scored, pass, |action| {
            costs_mana(action) && !arms_an_attacker(action)
        });
    }
    // What costs X takes all the mana there is.
    let costs_x = |action: &GameAction| {
        effective_activated_ability(state, action)
            .and_then(|ability| {
                ability
                    .cost
                    .as_ref()
                    .map(|cost| activated_x_manacost(cost).is_some())
            })
            .unwrap_or(false)
    };
    if wants(scored, &|action| costs_mana(action) && !costs_x(action)) {
        hold_back(scored, pass, costs_x);
    }
}

/// Puts the spells in order that the bot wants anyway, so that none falls below passing.
fn order_the_spells(
    state: &GameState,
    player: PlayerId,
    pass: f64,
    scored: &mut [(GameAction, f64)],
) {
    let wanted = |(action, score): &(GameAction, f64)| match action {
        GameAction::CastSpell { object_id, .. } if *score > pass => Some(*object_id),
        _ => None,
    };
    let spells = WantedSpells::of(state, player, scored.iter().filter_map(wanted));
    for entry in scored {
        if let Some(spell) = wanted(entry) {
            entry.1 = (entry.1 + spells.place_of(state, player, spell)).max(pass + STILL_WANTED);
        }
    }
}

/// Makes the bot rather pass than take one of these moves.
fn hold_back(scored: &mut [(GameAction, f64)], pass: f64, is_held: impl Fn(&GameAction) -> bool) {
    for (action, score) in scored {
        if is_held(action) {
            *score = score.min(pass - WAITS_ITS_TURN);
        }
    }
}
