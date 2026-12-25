//! The plan of a payment through sources whose mana abilities cost mana
//! themselves: a Signet (`{1}, {T}: Add {G}{W}`), a filter land
//! (`{W/U}, {T}: Add {W}{U}`).
//!
//! The plan is made backwards. The source used last pays a part of what is owed
//! and adds its own cost to the rest: `{G}{W}{U}` through an Azorius Signet
//! leaves `{G}` and `{1}`, and that through a Selesnya Signet leaves `{1}`. What
//! is owed in the end is paid from the pool and by sources that cost no mana,
//! which is a question for the ordinary planner. Carried out, the plan runs
//! forwards: the free sources first, then the others, the one found last
//! leading. Each payment on the way leaves in the pool what the later ones
//! count on ([`CostedSourcePlan::left_to_pay`]).
//!
//! CR 106.4: mana stays in the pool while a cost is paid, so taking the free
//! sources first loses nothing, and every payment can be put into this form.

use std::collections::{BTreeSet, HashSet};

use super::{
    option_units_for_context, plan_auto_tap_rows, AutoTapFunding, AutoTapOutput, AutoTapPlan,
    AutoTapRequirements,
};
use crate::game::mana_payment::{self, ColorDemand, ShardRequirement};
use crate::game::mana_sources::{self, ManaSourceOption, SourceColorCapability};
use crate::game::{mana_abilities, restrictions};
use crate::types::ability::AbilityCost;
use crate::types::card_type::CoreType;
use crate::types::game_state::GameState;
use crate::types::identifiers::ObjectId;
use crate::types::mana::{ManaCost, ManaCostShard, ManaPool, ManaType, ManaUnit, PaymentContext};

/// How many amounts owed the search looks at for one payment before it stops
/// and takes the best plan found so far, or none. Counted in steps and not in
/// time, so the listing of a play and its payment always agree.
///
/// Of 3,479 payments on random boards of 2 to 8 sources, with and without filter
/// lands and mana multipliers, none took more than 32 steps, and the best plan was
/// known after 16 at the latest. A board of 69 permanents with seven sources that
/// cost mana took 32 as well. Four times that leaves room for larger boards. The
/// limit is for costs that pass the quick refusal
/// ([`SourceLimits::least_price`]) and still can't be paid: each step may ask the
/// ordinary planner twice.
pub(super) const MAX_COSTED_SOURCE_PLAN_STEPS: usize = 128;

/// The board and the payment that a plan is made for.
pub(super) struct CostedSourceBoard<'a> {
    pub state: &'a GameState,
    pub mana_trigger_sources: &'a [ObjectId],
    /// Every row the payment may use, in the ordinary planner's order.
    pub available: &'a [ManaSourceOption],
    pub output_projection: Option<&'a AutoTapOutput>,
    pub pool: &'a ManaPool,
    pub payment_context: Option<&'a PaymentContext<'a>>,
    /// The permanent whose ability is being paid for: used last.
    pub paid_for: Option<ObjectId>,
}

/// A payment, usually through at least one source that costs mana.
pub(super) struct CostedSourcePlan {
    /// The rows in the order of their activation.
    pub to_tap: Vec<ManaSourceOption>,
    pub used_sources: HashSet<ObjectId>,
    /// For each row of `to_tap` that costs mana, in that order: what the pool
    /// must still be able to pay when that cost has been paid.
    pub left_to_pay: Vec<ManaCost>,
}

/// What a plan uses up. The fields stand in the order in which the ordinary
/// planner spares its sources (`collect_sorted_auto_tap_source_options`) and are
/// compared in that order, so no number of saved lands outweighs a sacrificed
/// Treasure.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
struct PlanPrice {
    sacrifices: usize,
    /// The permanent whose ability is being paid for.
    paid_for: usize,
    /// Activations that cost or do more than `{T}`, mana and adding mana: life,
    /// damage, exertion.
    drawbacks: usize,
    creatures: usize,
    taps: usize,
}

impl std::iter::Sum for PlanPrice {
    fn sum<I: Iterator<Item = Self>>(prices: I) -> Self {
        prices.fold(Self::default(), |sum, price| Self {
            sacrifices: sum.sacrifices + price.sacrifices,
            paid_for: sum.paid_for + price.paid_for,
            drawbacks: sum.drawbacks + price.drawbacks,
            creatures: sum.creatures + price.creatures,
            taps: sum.taps + price.taps,
        })
    }
}

impl CostedSourceBoard<'_> {
    fn price(&self, option: &ManaSourceOption) -> PlanPrice {
        let is_creature = self
            .state
            .objects
            .get(&option.object_id)
            .is_some_and(|object| object.card_types.core_types.contains(&CoreType::Creature));
        PlanPrice {
            sacrifices: usize::from(option.penalty.tier_byte() > 0),
            paid_for: usize::from(self.paid_for == Some(option.object_id)),
            drawbacks: usize::from(mana_sources::mana_source_option_has_drawback_beyond_mana(
                self.state, option,
            )),
            creatures: usize::from(is_creature),
            taps: 1,
        }
    }

    /// The mana that one activation of `option` adds; `None` when some of it may
    /// be spent on certain things only.
    fn output(&self, option: &ManaSourceOption) -> Option<ManaPool> {
        let restricted = !option.restrictions.is_empty()
            || super::projected_mana_output(option, self.output_projection).is_some_and(|groups| {
                groups
                    .base
                    .iter()
                    .chain(groups.triggers.iter().flat_map(|(_, units)| units))
                    .any(|unit| !unit.restrictions.is_empty())
            });
        (!restricted).then(|| {
            option_units_for_context(option, None, self.output_projection)
                .into_iter()
                .map(|unit| {
                    let mut mana =
                        ManaUnit::new(unit.mana_type, option.object_id, false, Vec::new());
                    mana.supertype = unit.supertype;
                    mana.source_could_produce_two_or_more_colors =
                        unit.source_color_capability == SourceColorCapability::TwoOrMore;
                    mana
                })
                .collect()
        })
    }

    /// The mana cost of an activation of `option`, when it can be planned: one
    /// payment of colored, hybrid and generic mana.
    fn mana_cost(&self, option: &ManaSourceOption) -> Option<&ManaCost> {
        let ability = super::source_mana_ability(self.state, option)?;
        let cost = mana_abilities::mana_sub_cost_of(&ability.cost)?;
        let payments = mana_abilities::mana_ability_cost_components(ability.cost.as_ref()?)
            .iter()
            .filter(|component| matches!(component, AbilityCost::Mana { .. }))
            .count();
        (payments == 1 && can_be_planned(cost)).then_some(cost)
    }

    /// Whether the mana of this payment is plain enough: any unit pays for
    /// whatever its type allows, on the way and in the end.
    fn mana_is_unrestricted(&self) -> bool {
        self.pool.count_where(|unit| !unit.restrictions.is_empty()) == 0
            && self.payment_context.is_none_or(|context| {
                ManaType::ALL
                    .into_iter()
                    .all(|mana_type| context.permits_actual_mana_type(mana_type))
            })
    }
}

/// Costs whose symbols the search can weigh: colorless mana has no place among
/// the colors that a payment on the way is told to spare
/// (`mana_payment::OuterCostColors`), and an `{X}` is no amount yet.
fn can_be_planned(cost: &ManaCost) -> bool {
    matches!(cost, ManaCost::Cost { shards, .. } if shards.iter().all(|&shard| {
        !matches!(
            mana_payment::shard_to_mana_type(shard),
            ShardRequirement::X
                | ShardRequirement::Single(ManaType::Colorless)
                | ShardRequirement::ColorlessHybrid(_)
        )
    }))
}

/// The cheapest way to pay `cost` on a board with sources that cost mana, when
/// it is better than `ordinary`, the ordinary planner's choice. That planner
/// doesn't look ahead at what its sources cost, so of its plans only those
/// without such a source are complete, and count as something to beat.
///
/// `None` when the ordinary choice should stand: no source costs mana, the
/// payment is not one that can be planned here, or nothing better was found.
pub(super) fn plan_through_costed_sources(
    board: &CostedSourceBoard<'_>,
    cost: &ManaCost,
    ordinary: &AutoTapPlan,
) -> Option<CostedSourcePlan> {
    plan_within(MAX_COSTED_SOURCE_PLAN_STEPS, board, cost, ordinary)
}

/// [`plan_through_costed_sources`] with at most `steps`.
fn plan_within(
    steps: usize,
    board: &CostedSourceBoard<'_>,
    cost: &ManaCost,
    ordinary: &AutoTapPlan,
) -> Option<CostedSourcePlan> {
    let costs_mana = |option: &ManaSourceOption| board.mana_cost(option).is_some();
    if !board.available.iter().any(costs_mana)
        || !can_be_planned(cost)
        || !board.mana_is_unrestricted()
    {
        return None;
    }
    let to_beat = (ordinary.covers_cost && !ordinary.to_tap.iter().any(costs_mana)).then(|| {
        ordinary
            .to_tap
            .iter()
            .map(|option| board.price(option))
            .sum()
    });
    let mut search = CostedSourceSearch::new(board, steps, to_beat);
    let owed = strictest_first(cost.clone());
    // The sources that the ordinary planner chose come first, and stand among
    // plans of one price.
    let chosen: Vec<usize> = ordinary
        .to_tap
        .iter()
        .filter_map(|option| search.costed.iter().position(|row| row.option == option))
        .collect();
    if !chosen.is_empty() {
        search.explore(&owed, &mut Vec::new(), &chosen, chosen.len());
        search.seen.clear();
    }
    let every_row: Vec<usize> = (0..search.costed.len()).collect();
    search.explore(&owed, &mut Vec::new(), &every_row, 0);
    search.found
}

/// `cost` with the symbols that only one color pays in front, since the pool
/// pays symbols in their order and a unit should go to the strictest.
fn strictest_first(cost: ManaCost) -> ManaCost {
    match cost {
        ManaCost::Cost {
            mut shards,
            generic,
        } => {
            shards.sort_by_key(|&shard| (strict_color(shard).is_none(), shard));
            ManaCost::Cost { shards, generic }
        }
        other => other,
    }
}

/// The slot of the one color that pays `shard`.
fn strict_color(shard: ManaCostShard) -> Option<usize> {
    match mana_payment::shard_to_mana_type(shard) {
        ShardRequirement::Single(color) => mana_payment::mana_type_to_demand_index(color),
        _ => None,
    }
}

/// The least mana that pays `cost`, and how much of each color it needs.
pub(super) fn least_mana(cost: &ManaCost) -> (usize, ColorDemand) {
    let ManaCost::Cost { shards, generic } = cost else {
        return (0, ColorDemand::default());
    };
    let mut colors = ColorDemand::default();
    for color in shards.iter().filter_map(|&shard| strict_color(shard)) {
        colors[color] += 1;
    }
    (shards.len() + *generic as usize, colors)
}

/// The most that one source can do for a payment and the least it can take
/// for it, whichever of its rows is used: a limit, not a plan.
struct SourceLimit {
    object_id: ObjectId,
    mana: usize,
    colors: ColorDemand,
    price: PlanPrice,
}

/// The limits of a set of sources.
struct SourceLimits(Vec<SourceLimit>);

impl SourceLimits {
    fn new(rows: impl IntoIterator<Item = SourceLimit>) -> Self {
        let mut limits: Vec<SourceLimit> = Vec::new();
        for row in rows {
            let Some(limit) = limits.iter_mut().find(|l| l.object_id == row.object_id) else {
                limits.push(row);
                continue;
            };
            limit.mana = limit.mana.max(row.mana);
            for (most, count) in limit.colors.iter_mut().zip(row.colors) {
                *most = count.max(*most);
            }
            limit.price = PlanPrice {
                sacrifices: limit.price.sacrifices.min(row.price.sacrifices),
                paid_for: limit.price.paid_for.min(row.price.paid_for),
                drawbacks: limit.price.drawbacks.min(row.price.drawbacks),
                creatures: limit.price.creatures.min(row.price.creatures),
                taps: limit.price.taps.min(row.price.taps),
            };
        }
        Self(limits)
    }

    /// A price that paying `cost` from `pool` and these sources, without the
    /// `used` ones, can't go below; `None` when they can't pay it at all. Looks at
    /// the mana in all and at each color by itself.
    fn least_price(
        &self,
        cost: &ManaCost,
        pool: &ManaPool,
        used: &[ObjectId],
    ) -> Option<PlanPrice> {
        let (mana, colors) = least_mana(cost);
        let mut least =
            self.least_price_of(mana.saturating_sub(pool.total()), used, |limit| limit.mana)?;
        for (slot, needed) in colors.into_iter().enumerate() {
            let missing = (needed as usize).saturating_sub(pool.count_color(ManaType::ALL[slot]));
            let of_color =
                self.least_price_of(missing, used, |limit| limit.colors[slot] as usize)?;
            least = PlanPrice {
                sacrifices: least.sacrifices.max(of_color.sacrifices),
                paid_for: least.paid_for.max(of_color.paid_for),
                drawbacks: least.drawbacks.max(of_color.drawbacks),
                creatures: least.creatures.max(of_color.creatures),
                taps: least.taps.max(of_color.taps),
            };
        }
        Some(least)
    }

    /// The least price of `missing` units, when a source adds `amount` of them.
    fn least_price_of(
        &self,
        missing: usize,
        used: &[ObjectId],
        amount: impl Fn(&SourceLimit) -> usize,
    ) -> Option<PlanPrice> {
        if missing == 0 {
            return Some(PlanPrice::default());
        }
        let mut supply: Vec<(usize, PlanPrice)> = self
            .0
            .iter()
            .filter(|limit| amount(limit) > 0 && !used.contains(&limit.object_id))
            .map(|limit| (amount(limit), limit.price))
            .collect();
        if supply.iter().map(|(amount, _)| amount).sum::<usize>() < missing {
            return None;
        }
        supply.sort_by_key(|&(amount, _)| std::cmp::Reverse(amount));
        // Each count by itself: the sources without it help first, then those
        // that add the most.
        let fewest = |count: fn(&PlanPrice) -> usize| {
            let without: usize = supply
                .iter()
                .filter(|(_, price)| count(price) == 0)
                .map(|(amount, _)| amount)
                .sum();
            let mut missing = missing.saturating_sub(without);
            supply
                .iter()
                .filter(|(_, price)| count(price) > 0)
                .take_while(|(amount, _)| {
                    let wanted = missing > 0;
                    missing = missing.saturating_sub(*amount);
                    wanted
                })
                .count()
        };
        Some(PlanPrice {
            sacrifices: fewest(|price| price.sacrifices),
            paid_for: fewest(|price| price.paid_for),
            drawbacks: fewest(|price| price.drawbacks),
            creatures: fewest(|price| price.creatures),
            taps: fewest(|price| price.taps),
        })
    }
}

/// One way to use a source that costs mana.
struct CostedRow<'a> {
    option: &'a ManaSourceOption,
    cost: &'a ManaCost,
    output: ManaPool,
    price: PlanPrice,
}

impl CostedRow<'_> {
    /// Whether it makes no difference which of the two sources is used.
    fn is_twin_of(&self, other: &Self) -> bool {
        self.option.object_id != other.option.object_id
            && self.option.ability_index == other.option.ability_index
            && self.option.mana_type == other.option.mana_type
            && self.option.atomic_combination == other.option.atomic_combination
            && self.cost == other.cost
            && self.price == other.price
            && self
                .output
                .shapes()
                .map(|(_, count)| count)
                .eq(other.output.shapes().map(|(_, count)| count))
    }
}

struct CostedSourceSearch<'a> {
    board: &'a CostedSourceBoard<'a>,
    costed: Vec<CostedRow<'a>>,
    /// The rows that cost no mana, in the ordinary planner's order and with those
    /// that add the most in front.
    free: Vec<ManaSourceOption>,
    free_widest_first: Vec<ManaSourceOption>,
    /// What all sources can do, and what they can do without mana.
    limits: SourceLimits,
    free_limits: SourceLimits,
    steps_left: usize,
    /// The sources used and the amount owed, as far as the search has been.
    seen: BTreeSet<(Vec<ObjectId>, ManaCost)>,
    /// The lowest price so far, and the plan that has it when the search found
    /// that plan itself.
    best: Option<PlanPrice>,
    found: Option<CostedSourcePlan>,
}

/// A row used, and what is left to pay of the amount owed before it.
struct Step {
    row: usize,
    left: ManaCost,
}

impl<'a> CostedSourceSearch<'a> {
    fn new(
        board: &'a CostedSourceBoard<'a>,
        steps_left: usize,
        to_beat: Option<PlanPrice>,
    ) -> Self {
        let mut costed = Vec::new();
        let mut free = Vec::new();
        let mut limits = Vec::new();
        let mut free_limits = Vec::new();
        for option in board.available {
            let Some(output) = board.output(option) else {
                continue;
            };
            let price = board.price(option);
            let limit = |own_cost: usize| SourceLimit {
                object_id: option.object_id,
                mana: output.total().saturating_sub(own_cost),
                colors: std::array::from_fn(|slot| output.count_color(ManaType::ALL[slot]) as u32),
                price,
            };
            if let Some(cost) = board.mana_cost(option) {
                limits.push(limit(least_mana(cost).0));
                costed.push(CostedRow {
                    option,
                    cost,
                    output,
                    price,
                });
            } else if !super::mana_source_has_mana_sub_cost(board.state, option) {
                limits.push(limit(0));
                free_limits.push(limit(0));
                free.push(option.clone());
            }
        }
        let mut free_widest_first = free.clone();
        free_widest_first.sort_by_cached_key(|option| {
            let mana = option_units_for_context(option, None, board.output_projection).len();
            std::cmp::Reverse(mana)
        });
        Self {
            board,
            costed,
            free,
            free_widest_first,
            limits: SourceLimits::new(limits),
            free_limits: SourceLimits::new(free_limits),
            steps_left,
            seen: BTreeSet::new(),
            best: to_beat,
            found: None,
        }
    }

    fn beats_best(&self, price: PlanPrice) -> bool {
        self.best.is_none_or(|best| price < best)
    }

    /// Look for a plan that pays `owed` once the rows of `path` have been used,
    /// the one that is activated last first. `rows` may be used on top; plans
    /// with fewer than `fewest_rows` of them are not asked for.
    fn explore(
        &mut self,
        owed: &ManaCost,
        path: &mut Vec<Step>,
        rows: &[usize],
        fewest_rows: usize,
    ) {
        let mut used: Vec<ObjectId> = path
            .iter()
            .map(|step| self.costed[step.row].option.object_id)
            .collect();
        used.sort_unstable();
        if self.steps_left == 0 || !self.seen.insert((used.clone(), owed.clone())) {
            return;
        }
        self.steps_left -= 1;
        let so_far: PlanPrice = path.iter().map(|step| self.costed[step.row].price).sum();
        let at_least = |limits: &SourceLimits| {
            let rest = limits.least_price(owed, self.board.pool, &used)?;
            Some([so_far, rest].into_iter().sum::<PlanPrice>())
        };
        if !at_least(&self.limits).is_some_and(|price| self.beats_best(price)) {
            return;
        }
        let free_price = (path.len() >= fewest_rows)
            .then(|| at_least(&self.free_limits))
            .flatten();
        for order in [&self.free, &self.free_widest_first] {
            // The second order is asked only while the first one's plan could be
            // cheaper: it taps a Talisman before Sol Ring if that came first.
            if !free_price.is_some_and(|price| self.beats_best(price)) {
                break;
            }
            if let Some(free) = self.free_plan(order, owed, &used) {
                let price = std::iter::once(so_far)
                    .chain(free.iter().map(|option| self.board.price(option)))
                    .sum();
                if self.beats_best(price) {
                    self.best = Some(price);
                    self.found = Some(self.complete(free, path));
                }
            }
        }
        for (position, &index) in rows.iter().enumerate() {
            let row = &self.costed[index];
            let is_used = |row: &CostedRow<'_>| used.contains(&row.option.object_id);
            if is_used(row)
                || rows[..position].iter().any(|&earlier| {
                    let earlier = &self.costed[earlier];
                    !is_used(earlier) && earlier.is_twin_of(row)
                })
            {
                continue;
            }
            let left = strictest_first(mana_payment::reduce_cost_by_pool(
                &row.output,
                owed,
                None,
                None,
                None,
            ));
            let next = strictest_first(restrictions::add_mana_cost(&left, row.cost));
            // Pays nothing, or nothing but its own cost.
            if left == *owed || next == *owed {
                continue;
            }
            path.push(Step { row: index, left });
            self.explore(&next, path, rows, fewest_rows);
            path.pop();
        }
    }

    /// The ordinary planner's rows for `owed`, from the pool and the unused rows of
    /// `order`, all of which cost no mana.
    fn free_plan(
        &self,
        order: &[ManaSourceOption],
        owed: &ManaCost,
        used: &[ObjectId],
    ) -> Option<Vec<ManaSourceOption>> {
        let owed = mana_payment::reduce_cost_by_pool(self.board.pool, owed, None, None, None);
        if least_mana(&owed).0 == 0 {
            return Some(Vec::new());
        }
        let rows: Vec<ManaSourceOption> = order
            .iter()
            .filter(|option| !used.contains(&option.object_id))
            .cloned()
            .collect();
        let plan = plan_auto_tap_rows(
            self.board.state,
            self.board.mana_trigger_sources,
            &rows,
            &AutoTapRequirements::new(&owed, None)?,
            None,
            AutoTapFunding::Conservative,
            self.board.output_projection,
        );
        plan.covers_cost.then_some(plan.to_tap)
    }

    fn complete(&self, free: Vec<ManaSourceOption>, path: &[Step]) -> CostedSourcePlan {
        let costed = path.iter().rev();
        let to_tap: Vec<ManaSourceOption> = free
            .into_iter()
            .chain(
                costed
                    .clone()
                    .map(|step| self.costed[step.row].option.clone()),
            )
            .collect();
        CostedSourcePlan {
            used_sources: to_tap.iter().map(|option| option.object_id).collect(),
            to_tap,
            left_to_pay: costed.map(|step| step.left.clone()).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{choose_auto_tap_plan, collect_sorted_auto_tap_source_options};
    use super::*;
    use crate::game::casting_costs::AutoTapRowPolicy;
    use crate::game::scenario::{GameScenario, P0};
    use crate::game::scenario_db::GameScenarioDbExt;
    use crate::test_support::shared_card_db;
    use crate::types::zones::Zone;
    use ManaCostShard::{Green, White};

    /// The ordinary planner's choice for `cost` from `sources`, and for each limit
    /// from 0 to the real one what the search makes of it: the names of the
    /// sources in the order of their activation.
    fn plans_by_steps(
        sources: &[&str],
        shards: Vec<ManaCostShard>,
        generic: u32,
    ) -> (Vec<String>, Vec<Option<Vec<String>>>) {
        let mut scenario = GameScenario::new();
        for name in sources {
            scenario.add_real_card(P0, name, Zone::Battlefield, shared_card_db());
        }
        let runner = scenario.build();
        let state = runner.state();
        let cost = ManaCost::Cost { shards, generic };
        let snapshot =
            collect_sorted_auto_tap_source_options(state, P0, None, &HashSet::new(), None);
        let (ordinary, _) = choose_auto_tap_plan(
            state,
            &snapshot.mana_trigger_sources,
            &snapshot.sources,
            &AutoTapRequirements::new(&cost, None).expect("a mana cost"),
            None,
            AutoTapRowPolicy::Choose,
            false,
            None,
        );
        let board = CostedSourceBoard {
            state,
            mana_trigger_sources: &snapshot.mana_trigger_sources,
            available: &snapshot.sources,
            output_projection: None,
            pool: &state.players[0].mana_pool,
            payment_context: None,
            paid_for: None,
        };
        let names = |rows: &[ManaSourceOption]| -> Vec<String> {
            rows.iter()
                .map(|row| state.objects[&row.object_id].name.clone())
                .collect()
        };
        let plans = (0..=MAX_COSTED_SOURCE_PLAN_STEPS)
            .map(|steps| {
                plan_within(steps, &board, &cost, &ordinary).map(|plan| names(&plan.to_tap))
            })
            .collect();
        (names(&ordinary.to_tap), plans)
    }

    /// `{G}{G}{W}` from Elvish Mystic, a Selesnya and a Simic Signet takes four
    /// steps: the cost, two wrong ways through one Signet and the right one through
    /// both. With fewer there is no plan, and the ordinary one stands; from there on
    /// the plan is whole and stays the same.
    #[test]
    fn a_search_that_runs_out_of_steps_leaves_the_ordinary_plan() {
        let (ordinary, plans) = plans_by_steps(
            &["Elvish Mystic", "Selesnya Signet", "Simic Signet"],
            vec![Green, Green, White],
            0,
        );
        assert_eq!(ordinary, ["Selesnya Signet", "Simic Signet"]);
        let needed = plans
            .iter()
            .position(Option::is_some)
            .expect("the search finds a plan within its limit");
        assert!(needed > 1, "reach: a shorter search finds nothing");
        assert!(plans[..needed].iter().all(Option::is_none));
        let whole: Vec<String> = ["Elvish Mystic", "Simic Signet", "Selesnya Signet"]
            .map(str::to_string)
            .to_vec();
        assert!(plans[needed..]
            .iter()
            .all(|plan| *plan == Some(whole.clone())));
    }

    /// Two steps are enough for a plan with a creature, and more of them find the
    /// one with a third land. A plan that a longer search replaces is whole as well.
    #[test]
    fn more_steps_only_ever_find_a_cheaper_plan() {
        let (_, plans) = plans_by_steps(
            &[
                "Avacyn's Pilgrim",
                "Selesnya Signet",
                "Azorius Signet",
                "Forest",
                "Forest",
            ],
            vec![White, White],
            1,
        );
        let last = plans.last().expect("one plan for each limit");
        assert_eq!(
            last.as_deref().map(<[String]>::len),
            Some(3),
            "a land and two Signets: {last:?}"
        );
        assert!(last.iter().flatten().all(|name| name != "Avacyn's Pilgrim"));
    }
}
