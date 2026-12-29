//! What makes the attack of this turn stronger.

use engine::game::combat::get_valid_attacker_ids;
use engine::game::filter::{matches_target_filter, FilterContext};
use engine::game::game_object::GameObject;
use engine::game::object_reads::Reader;
use engine::game::quantity::resolve_quantity;
use engine::game::targeting::find_legal_targets;
use engine::types::ability::{
    quantity_expr_target_slot_filter, AbilityCost, AbilityDefinition, ContinuousModification,
    Duration, Effect, PtValue, QuantityExpr, TargetFilter, TargetRef,
};
use engine::types::card_type::CoreType;
use engine::types::game_state::GameState;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

use crate::answers::takes_no_target;
use crate::policies::effect_classify::{effect_polarity, EffectPolarity};
use crate::policies::self_protection_classify::opponents_threaten;

/// A creature with that much power attacks before it is tapped for an ability.
const POWER_TO_ATTACK_WITH: i32 = 3;

/// Whether the ability puts an Equipment that nobody attacks with yet on a creature that
/// attacks this turn, and adds a point of power for each mana. A creature for that mana
/// doesn't do more, and attacks a turn later.
pub(super) fn hits_harder(
    state: &GameState,
    player: PlayerId,
    source: &GameObject,
    ability: &AbilityDefinition,
) -> bool {
    let Effect::Attach { target, .. } = &*ability.effect else {
        return false;
    };
    let is_equipment = source
        .card_types
        .subtypes
        .iter()
        .any(|kind| kind == "Equipment");
    if !is_equipment || state.active_player != player || state.phase != Phase::PreCombatMain {
        return false;
    }
    let attackers = get_valid_attacker_ids(state);
    let attacks =
        |target: &TargetRef| matches!(target, TargetRef::Object(id) if attackers.contains(id));
    let host = source
        .attached_to
        .as_ref()
        .and_then(|host| host.as_object());
    if host.is_some_and(|host| attackers.contains(&host))
        || !find_legal_targets(state, target, player, source.id)
            .iter()
            .any(attacks)
    {
        return false;
    }
    let mana = ability.cost.as_ref().map_or(0, mana_in);
    let power: i32 = source
        .static_definitions
        .as_slice()
        .iter()
        .flat_map(|gives| &gives.modifications)
        .map(|modification| match modification {
            ContinuousModification::AddPower { value } => *value,
            ContinuousModification::AddDynamicPower { value } => {
                resolve_quantity(state, value, player, source.id)
            }
            _ => 0,
        })
        .sum();
    power > 0 && power >= mana
}

fn mana_in(cost: &AbilityCost) -> i32 {
    match cost {
        AbilityCost::Mana { cost } => cost.mana_value() as i32,
        AbilityCost::Composite { costs } => costs.iter().map(mana_in).sum(),
        _ => 0,
    }
}

/// Whether all that `steps` do is a bonus until the end of the turn that no attacker of this
/// turn gets, or that adds nothing. Against a threat it can be of use, so then it isn't.
pub(super) fn is_a_bonus_for_nobody(
    state: &GameState,
    player: PlayerId,
    source: &GameObject,
    steps: &[&AbilityDefinition],
) -> bool {
    let bonuses: Option<Vec<_>> = steps
        .iter()
        .filter(|step| !is_harm_that_can_be_left_out(step))
        .map(|step| bonuses_of_the_turn(step))
        .collect();
    let Some(bonuses) = bonuses.filter(|bonuses| !bonuses.is_empty()) else {
        return false;
    };
    if opponents_threaten(state, player) {
        return false;
    }
    let attackers = attackers_of_the_turn(state, player);
    let context = FilterContext::from_source_with_controller(source.id, player);
    let has_blockers = state.battlefield.iter().any(|id| {
        state.objects.get(id).is_some_and(|object| {
            object.controller != player
                && object.card_types.core_types.contains(&CoreType::Creature)
        })
    });
    let adds = |amount: &QuantityExpr| {
        amount.contains_x()
            || quantity_expr_target_slot_filter(amount).is_some()
            || resolve_quantity(state, amount, player, source.id) > 0
    };
    !bonuses.into_iter().flatten().any(|(filter, bonus)| {
        let is_one = match bonus {
            Bonus::Power(PtValue::Fixed(power)) => *power > 0,
            Bonus::Power(PtValue::Variable(_)) => true,
            Bonus::Power(PtValue::Quantity(power)) => adds(power),
            Bonus::Modification(ContinuousModification::AddPower { value }) => *value > 0,
            Bonus::Modification(ContinuousModification::AddDynamicPower { value }) => adds(value),
            Bonus::Modification(ContinuousModification::AddKeyword { keyword }) => {
                has_blockers || deals_more_damage(keyword)
            }
            Bonus::Modification(_) => false,
        };
        is_one
            && attackers.iter().any(|&attacker| {
                filter.is_context_ref() || matches_target_filter(state, attacker, filter, &context)
            })
    })
}

/// "Then it fights up to one target creature you don't control."
pub(super) fn is_harm_that_can_be_left_out(step: &AbilityDefinition) -> bool {
    takes_no_target(step) && effect_polarity(&step.effect) == EffectPolarity::Harmful
}

/// One thing that a creature gets until the end of the turn.
enum Bonus<'a> {
    Power(&'a PtValue),
    Modification(&'a ContinuousModification),
}

/// What the instruction gives until the end of the turn, and to which creatures. `None` if it
/// does anything else. Haste is something else: it makes one more attacker.
fn bonuses_of_the_turn(step: &AbilityDefinition) -> Option<Vec<(&TargetFilter, Bonus<'_>)>> {
    let ends = |duration: Option<&Duration>| duration == Some(&Duration::UntilEndOfTurn);
    match &*step.effect {
        Effect::Pump { power, target, .. } | Effect::PumpAll { power, target, .. } => {
            ends(step.duration.as_ref()).then(|| vec![(target, Bonus::Power(power))])
        }
        Effect::GenericEffect {
            static_abilities,
            duration,
            target,
            ..
        } if ends(duration.as_ref().or(step.duration.as_ref())) => static_abilities
            .iter()
            .flat_map(|gives| {
                gives
                    .modifications
                    .iter()
                    .map(|modification| (target.as_ref().or(gives.affected.as_ref()), modification))
            })
            .map(|(filter, modification)| {
                let is_a_bonus = match modification {
                    ContinuousModification::AddKeyword { keyword } => *keyword != Keyword::Haste,
                    ContinuousModification::AddPower { .. }
                    | ContinuousModification::AddToughness { .. }
                    | ContinuousModification::AddDynamicPower { .. }
                    | ContinuousModification::AddDynamicToughness { .. } => true,
                    _ => false,
                };
                filter
                    .filter(|_| is_a_bonus)
                    .map(|filter| (filter, Bonus::Modification(modification)))
            })
            .collect::<Option<Vec<_>>>()
            .filter(|bonuses| !bonuses.is_empty()),
        _ => None,
    }
}

/// The creatures of the bot that attack this turn, or still can.
fn attackers_of_the_turn(state: &GameState, player: PlayerId) -> Vec<ObjectId> {
    let attackers = match state.phase {
        _ if state.active_player != player => Vec::new(),
        Phase::Upkeep | Phase::Draw | Phase::PreCombatMain | Phase::BeginCombat => {
            get_valid_attacker_ids(state)
        }
        Phase::DeclareAttackers | Phase::DeclareBlockers => state
            .combat
            .iter()
            .flat_map(|combat| &combat.attackers)
            .map(|attacker| attacker.object_id)
            .collect(),
        _ => Vec::new(),
    };
    let is_own = |id: &ObjectId| {
        state
            .objects
            .get(id)
            .is_some_and(|attacker| attacker.controller == player)
    };
    attackers.into_iter().filter(is_own).collect()
}

/// Also against an opponent who never blocks.
fn deals_more_damage(keyword: &Keyword) -> bool {
    matches!(
        keyword,
        Keyword::DoubleStrike | Keyword::Infect | Keyword::Toxic(_) | Keyword::Poisonous(_)
    )
}

/// Whether the permanent is a creature that is better used in the coming combat.
pub(super) fn attacks_first(state: &GameState, object: &GameObject) -> bool {
    state.phase == Phase::PreCombatMain
        && object.card_types.core_types.contains(&CoreType::Creature)
        && object.power(Reader::Outside).unwrap_or(0) >= POWER_TO_ATTACK_WITH
}
