//! How much life automatic payment may spend on mana: Mana Confluence's `Pay 1 life`,
//! Thran Portal's additional life, a painland's damage.
//!
//! CR 704.5a: a player with 0 life loses the game. So automatic payment leaves one life if
//! it can: another source pays, be it a creature or one that is sacrificed. For a spell or
//! an ability the last life is the player's own decision: when nothing else pays,
//! automatic payment doesn't either, and the player taps the source by hand.
//!
//! A payment without a payment window (one inside a resolving effect, a special action) is
//! different: nothing else pays for it, so it takes the last life if it must. The player is
//! told before the answer ([`crate::game::last_life`]), which asks with
//! [`only_with_the_last_life`].

use std::cell::Cell;
use std::collections::HashSet;

use super::costed_source_plan::PlanPrice;
use super::{mana_source_has_mana_sub_cost, AutoTapActivationOrder, PlannedPayment};
use crate::game::life_costs::life_cost_amount;
use crate::game::mana_payment::{self, ShardRequirement};
use crate::game::{players, sba, static_abilities};
use crate::types::ability::{AbilityCost, QuantityExpr};
use crate::types::game_state::GameState;
use crate::types::identifiers::ObjectId;
use crate::types::mana::ManaCost;
use crate::types::player::PlayerId;

use crate::game::mana_sources::{life_for_all_mana, ManaSourceOption, ManaSourcePenalty};

/// How many choices of sources that cost life are planned for one payment. Eight such
/// lands of which four may be used make 70. Beyond that the best plan found so far
/// counts, or the player pays by hand.
const MAX_LIFE_CHOICES: usize = 64;

/// Whether the sources of one payment may cost the last life.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::game) enum LifeForMana {
    /// Never. For spells and abilities, which the player can pay for by hand.
    #[default]
    SpareTheLast,
    /// When nothing else pays. To ask whether the player can pay by hand.
    TheLastIfNeeded,
    /// Like [`Self::TheLastIfNeeded`], and lands may also deal more damage than there is life:
    /// CR 119.4 limits only what is paid. For payments that are only made automatically
    /// (foretelling, a tax on attacking, "you may pay").
    AllItTakes,
}

impl LifeForMana {
    /// For a payment without a payment window.
    pub(super) fn without_a_window() -> Self {
        if last_life_is_held_back() {
            Self::SpareTheLast
        } else {
            Self::AllItTakes
        }
    }
}

thread_local! {
    static LAST_LIFE_HELD_BACK: Cell<bool> = const { Cell::new(false) };
}

/// Whether [`holding_back_the_last_life`] is running.
pub(in crate::game) fn last_life_is_held_back() -> bool {
    LAST_LIFE_HELD_BACK.get()
}

/// Runs `pay`, a payment or the question whether one is possible, in which no player spends
/// the last life: not for mana, and not as a cost of its own.
pub(in crate::game) fn holding_back_the_last_life<T>(pay: impl FnOnce() -> T) -> T {
    struct Before(bool);
    impl Drop for Before {
        fn drop(&mut self) {
            LAST_LIFE_HELD_BACK.set(self.0);
        }
    }
    let _before = Before(LAST_LIFE_HELD_BACK.replace(true));
    pay()
}

/// CR 704.5a: whether something can be paid for, and only with the last life. `possible` asks
/// the payment itself: once where life is left, and a second time where it isn't. Ask
/// [`life_is_short_for`] first, which tries no payment.
pub(in crate::game) fn only_with_the_last_life(possible: impl Fn() -> bool) -> bool {
    !holding_back_the_last_life(&possible) && possible()
}

/// CR 704.5a: whether a payment can cost `player` the last life at all, with every land and the
/// life that the cost takes itself (`own`: [`life_in_mana_cost`], [`life_in_cost`]; `None` is
/// unknown). Without it the answer is no and nothing needs to be tried.
pub(in crate::game) fn life_is_short_for(
    state: &GameState,
    player: PlayerId,
    own: Option<u32>,
) -> bool {
    let spare = life_to_spare(state, player);
    spare != u32::MAX
        && own.is_none_or(|own| {
            let life = life_for_all_mana(state, player).saturating_add(own);
            life > 0 && life > spare
        })
}

/// CR 107.4f: the most life that `cost` can be paid with itself: 2 for each Phyrexian pip, and for
/// each pip that K'rrik, Son of Yawgmoth lets `player` pay so. `None` for a cost that isn't
/// known yet.
pub(in crate::game) fn life_in_mana_cost(
    state: &GameState,
    player: PlayerId,
    cost: &ManaCost,
) -> Option<u32> {
    match cost {
        ManaCost::NoCost => Some(0),
        ManaCost::SelfManaCost | ManaCost::SelfManaValue | ManaCost::SelfManaCostReduced { .. } => {
            None
        }
        ManaCost::Cost { shards, .. } if shards.is_empty() => Some(0),
        ManaCost::Cost { shards, .. } => {
            let life_colors = static_abilities::player_life_payment_colors(state, player);
            let pips = shards.iter().filter(|shard| {
                matches!(
                    mana_payment::effective_shard_requirement(
                        mana_payment::shard_to_mana_type(**shard),
                        life_colors,
                    ),
                    ShardRequirement::Phyrexian(..)
                        | ShardRequirement::HybridPhyrexian(..)
                        | ShardRequirement::TwoGenericHybridPhyrexian(..)
                )
            });
            Some(u32::try_from(pips.count()).map_or(u32::MAX, |pips| pips.saturating_mul(2)))
        }
    }
}

/// [`life_in_mana_cost`] for a cost of any kind, with the life that it asks for by name.
/// `source` is the permanent or spell that asks, where the amount depends on nothing but it and
/// the board. An amount that a resolving ability has to say is unknown (`None`).
pub(in crate::game) fn life_in_cost(
    state: &GameState,
    player: PlayerId,
    cost: &AbilityCost,
    source: Option<ObjectId>,
) -> Option<u32> {
    let parts = |costs: &[AbilityCost]| {
        costs
            .iter()
            .map(|part| life_in_cost(state, player, part, source))
            .try_fold(0, |sum: u32, life| Some(sum.saturating_add(life?)))
    };
    match cost {
        AbilityCost::Mana { cost }
        | AbilityCost::Waterbend { cost }
        | AbilityCost::NinjutsuFamily {
            mana_cost: cost, ..
        } => life_in_mana_cost(state, player, cost),
        AbilityCost::ManaDynamic { printed, .. } => printed
            .as_ref()
            .map_or(Some(0), |cost| life_in_mana_cost(state, player, cost)),
        AbilityCost::PayLife {
            amount: QuantityExpr::Fixed { value },
        } => Some(u32::try_from(*value).unwrap_or(0)),
        // One of them is paid. The sum is enough for "can it at all".
        AbilityCost::Composite { costs } | AbilityCost::OneOf { costs } => parts(costs),
        AbilityCost::PayLife { amount } => {
            source.map(|source| life_cost_amount(state, amount, player, source))
        }
        AbilityCost::EffectCost { .. }
        | AbilityCost::PerCounter { .. }
        | AbilityCost::KeywordCostOfCastSpell { .. }
        | AbilityCost::Unimplemented { .. } => None,
        AbilityCost::Tap
        | AbilityCost::Untap
        | AbilityCost::Loyalty { .. }
        | AbilityCost::SayPhrase { .. }
        | AbilityCost::Sacrifice(_)
        | AbilityCost::Discard { .. }
        | AbilityCost::Exile { .. }
        | AbilityCost::ExileMaterials { .. }
        | AbilityCost::CollectEvidence { .. }
        | AbilityCost::ExileWithAggregate { .. }
        | AbilityCost::TapCreatures { .. }
        | AbilityCost::RemoveCounter { .. }
        | AbilityCost::PayEnergy { .. }
        | AbilityCost::PaySpeed { .. }
        | AbilityCost::ReturnToHand { .. }
        | AbilityCost::Unattach { .. }
        | AbilityCost::UnattachFrom { .. }
        | AbilityCost::Mill { .. }
        | AbilityCost::Exert
        | AbilityCost::Blight { .. }
        | AbilityCost::Reveal { .. }
        | AbilityCost::Behold { .. }
        | AbilityCost::GetPlayerCounters { .. } => Some(0),
    }
}

/// CR 119.4 + CR 120.3: the life that `player` can spend. Mana costs none of it for a player
/// who can't lose life (Platinum Emperion).
fn life_to_spend(state: &GameState, player: PlayerId) -> u32 {
    if static_abilities::player_has_cant_lose_life(state, player) {
        return u32::MAX;
    }
    u32::try_from(players::team_life_total(state, player).max(0)).unwrap_or(0)
}

/// CR 704.5a: [`life_to_spend`] without the last one, which only a player who can't lose
/// the game over it has to spare (Platinum Angel, Phyrexian Unlife).
pub(in crate::game) fn life_to_spare(state: &GameState, player: PlayerId) -> u32 {
    let life = life_to_spend(state, player);
    if life == u32::MAX || sba::player_survives_zero_life(state, player) {
        life
    } else {
        life.saturating_sub(1)
    }
}

/// What a plan comes to, the best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Outcome {
    /// It pays the cost, and what its sources cost themselves.
    Paid,
    /// It pays the cost, but what a source on the way costs (a Signet's `{1}`) wasn't
    /// looked at.
    PaidIfItsSourcesAre,
    FallsShort,
}

impl Outcome {
    fn of(state: &GameState, planned: &PlannedPayment) -> Self {
        let plan = &planned.plan;
        if !plan.covers_cost {
            return Self::FallsShort;
        }
        // The other orders belong to plans that were made or checked with those costs.
        match plan.activation_order {
            AutoTapActivationOrder::FreeSourcesFirst
                if plan
                    .to_tap
                    .iter()
                    .any(|option| mana_source_has_mana_sub_cost(state, option)) =>
            {
                Self::PaidIfItsSourcesAre
            }
            AutoTapActivationOrder::FreeSourcesFirst
            | AutoTapActivationOrder::ManaCostsFirst
            | AutoTapActivationOrder::AsPlanned => Self::Paid,
        }
    }
}

/// The sources of `available` that can cost life, each with the most that one of its rows
/// costs. Those with the fewest rows come first: Mana Confluence is worth more later than a
/// land for one color.
fn life_sources(available: &[ManaSourceOption]) -> Vec<(ObjectId, u32)> {
    let mut sources: Vec<(ObjectId, u32)> = Vec::new();
    for option in available {
        let life = option.penalty.expected_life_cost();
        if life == 0 {
            continue;
        }
        match sources.iter_mut().find(|(id, _)| *id == option.object_id) {
            Some((_, most)) => *most = life.max(*most),
            None => sources.push((option.object_id, life)),
        }
    }
    sources.sort_by_key(|(id, _)| {
        available
            .iter()
            .filter(|option| option.object_id == *id)
            .count()
    });
    sources
}

/// The payment that `plan` makes from the rows of `available` for no more life than
/// `life` allows.
///
/// With enough life for every source, that is the plan itself. Otherwise the usual plan
/// stands as long as it leaves enough, and if it doesn't, the best one from a choice of
/// sources that together cost no more. A source outside the choice keeps the rows that
/// cost nothing (Brushland's `{C}`).
pub(super) fn plan_within_life(
    state: &GameState,
    player: PlayerId,
    life: LifeForMana,
    available: &[ManaSourceOption],
    paid_for: Option<ObjectId>,
    plan: impl Fn(&[ManaSourceOption]) -> Option<PlannedPayment>,
) -> Option<PlannedPayment> {
    let sources = life_sources(available);
    if sources.is_empty() {
        return plan(available);
    }
    let all_of_them = sources
        .iter()
        .fold(0u32, |sum, (_, life)| sum.saturating_add(*life));
    let to_spare = life_to_spare(state, player);
    if all_of_them <= to_spare {
        return plan(available);
    }
    let usual = plan(available)?;
    let within = |budget| plan_within(state, available, &sources, budget, paid_for, &usual, &plan);
    let sparing = within(to_spare);
    let is_paid = |planned: &PlannedPayment| Outcome::of(state, planned) == Outcome::Paid;
    if life == LifeForMana::SpareTheLast || sparing.as_ref().is_some_and(is_paid) {
        return sparing;
    }
    within(life_to_spend(state, player))
        .filter(is_paid)
        .or_else(|| {
            (life == LifeForMana::AllItTakes)
                .then(|| plan_with_too_much_damage(available, &plan))
                .flatten()
                .filter(is_paid)
        })
        .or(sparing)
}

/// CR 119.4 + CR 120.3: the plan in which lands deal more damage than there is life. A source
/// that is paid for with life stays out: it couldn't be, once the damage is dealt.
fn plan_with_too_much_damage(
    available: &[ManaSourceOption],
    plan: &impl Fn(&[ManaSourceOption]) -> Option<PlannedPayment>,
) -> Option<PlannedPayment> {
    let (paid_with_life, rows): (Vec<ManaSourceOption>, Vec<ManaSourceOption>) =
        available.iter().cloned().partition(|option| {
            matches!(
                option.penalty,
                ManaSourcePenalty::PaysLifeOnActivation { .. }
            )
        });
    let spared = paid_with_life
        .iter()
        .map(|option| option.object_id)
        .collect();
    plan(&rows).map(|planned| PlannedPayment { spared, ..planned })
}

/// [`plan_within_life`] for at most `budget` life, which isn't enough for all `sources`.
/// `usual` is the plan from all rows.
fn plan_within(
    state: &GameState,
    available: &[ManaSourceOption],
    sources: &[(ObjectId, u32)],
    budget: u32,
    paid_for: Option<ObjectId>,
    usual: &PlannedPayment,
    plan: &impl Fn(&[ManaSourceOption]) -> Option<PlannedPayment>,
) -> Option<PlannedPayment> {
    let costs = usual
        .plan
        .to_tap
        .iter()
        .map(|option| option.penalty.expected_life_cost())
        .sum::<u32>();
    if costs <= budget {
        let spared = sources
            .iter()
            .map(|(id, _)| *id)
            .filter(|id| !usual.plan.used_sources.contains(id))
            .collect();
        return Some(PlannedPayment {
            spared,
            ..usual.clone()
        });
    }
    // Fewer rows pay for no more. What falls short may still be a part of the payment
    // (convoke), so it keeps to the limit as well.
    let choices = if usual.plan.covers_cost {
        MAX_LIFE_CHOICES
    } else {
        1
    };
    let mut best: Option<(Outcome, PlanPrice, PlannedPayment)> = None;
    for chosen in choices_within(sources, budget, choices) {
        let rows: Vec<ManaSourceOption> = available
            .iter()
            .filter(|option| {
                option.penalty.expected_life_cost() == 0 || chosen.contains(&option.object_id)
            })
            .cloned()
            .collect();
        let Some(planned) = plan(&rows) else {
            continue;
        };
        let outcome = Outcome::of(state, &planned);
        let price = PlanPrice::of_rows(state, &planned.plan.to_tap, paid_for);
        if best
            .as_ref()
            .is_none_or(|(other, best, _)| (outcome, price) < (*other, *best))
        {
            let spared = sources
                .iter()
                .map(|(id, _)| *id)
                .filter(|id| !chosen.contains(id))
                .collect();
            best = Some((outcome, price, PlannedPayment { spared, ..planned }));
        }
    }
    best.map(|(_, _, planned)| planned)
}

/// The largest choices of `sources` that cost at most `budget` together, no more than
/// `limit` of them. Each other choice is a part of one of these.
fn choices_within(
    sources: &[(ObjectId, u32)],
    budget: u32,
    limit: usize,
) -> Vec<HashSet<ObjectId>> {
    fn choose(
        rest: &[(ObjectId, u32)],
        left: u32,
        chosen: &mut Vec<ObjectId>,
        cheapest_skipped: u32,
        limit: usize,
        found: &mut Vec<HashSet<ObjectId>>,
    ) {
        if found.len() == limit {
            return;
        }
        let Some((&(source, life), rest)) = rest.split_first() else {
            // With room for a source that was skipped it is a part of a larger choice.
            if cheapest_skipped > left {
                found.push(chosen.iter().copied().collect());
            }
            return;
        };
        if life <= left {
            chosen.push(source);
            choose(rest, left - life, chosen, cheapest_skipped, limit, found);
            chosen.pop();
        }
        let skipped = cheapest_skipped.min(life);
        choose(rest, left, chosen, skipped, limit, found);
    }
    let mut found = Vec::new();
    choose(
        sources,
        budget,
        &mut Vec::new(),
        u32::MAX,
        limit,
        &mut found,
    );
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every choice that fits is a part of one that is found, and none that is found
    /// has room for another source.
    #[test]
    fn choices_within_the_budget_are_the_largest_ones() {
        let sources: Vec<(ObjectId, u32)> = [1, 1, 2, 3]
            .into_iter()
            .zip(1..)
            .map(|(life, id)| (ObjectId(id), life))
            .collect();
        let found = |budget, limit| -> Vec<Vec<u64>> {
            choices_within(&sources, budget, limit)
                .into_iter()
                .map(|chosen| {
                    let mut ids: Vec<u64> = chosen.into_iter().map(|id| id.0).collect();
                    ids.sort_unstable();
                    ids
                })
                .collect()
        };
        assert_eq!(found(0, 64), vec![Vec::<u64>::new()]);
        assert_eq!(found(1, 64), [[1], [2]]);
        assert_eq!(found(2, 64), [vec![1, 2], vec![3]]);
        assert_eq!(found(3, 64), [vec![1, 2], vec![1, 3], vec![2, 3], vec![4]]);
        assert_eq!(found(7, 64), [[1, 2, 3, 4]]);
        assert_eq!(found(3, 2), [[1, 2], [1, 3]]);
    }
}
