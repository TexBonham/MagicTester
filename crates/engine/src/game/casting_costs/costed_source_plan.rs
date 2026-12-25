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
//!
//! CR 106.6: mana for certain spells only (Ancient Ziggurat's, for creature
//! spells) can pay a part of the cost itself, but none of what the sources cost.
//! So the plan uses such sources before any other, while nothing but the cost is
//! owed, and they are activated at the end.

use std::cell::OnceCell;
use std::collections::{BTreeSet, HashSet};

use super::{
    auto_tap_needs, counted_single_color_bundle, match_auto_tap_output, option_units_for_context,
    plan_auto_tap_rows, rows_without_avoidable_drawback_combinations, AutoTapFunding,
    AutoTapOutput, AutoTapPlan, AutoTapRequirements, AutoTapUnit,
};
use crate::game::casting::{activation_payment_context, ActivationPaymentContext};
use crate::game::mana_payment::{self, ShardRequirement};
use crate::game::mana_sources::{self, ManaSourceOption};
use crate::game::{mana_abilities, restrictions};
use crate::types::ability::AbilityCost;
use crate::types::card_type::CoreType;
use crate::types::game_state::GameState;
use crate::types::identifiers::ObjectId;
use crate::types::mana::{
    ManaCost, ManaCostShard, ManaPool, ManaRestriction, ManaType, PaymentContext,
};

/// How many amounts owed the search looks at for one payment before it stops
/// and takes the best plan found so far, or none. Counted in steps and not in
/// time, so the listing of a play and its payment always agree.
///
/// How many it takes depends on the different sources that cost mana, since each of them
/// can be the last. With four of them no search on wide boards took more than 23 steps,
/// and none of 13,200 payments on small boards more than 37. With more it can be any
/// number: {U}{U}{B}{B}{R} from five Signets and three filter lands takes 645 steps, and
/// with 5 to 12 of them among 60 to 80 permanents 16 of 104 searches took more than 128,
/// of which three stopped here.
///
/// Beyond the limit a payment may use a source or two more than necessary or be left to
/// the player, although it could be made. The limit is there for costs that pass the
/// quick refusal ([`SourceLimits::least_price`]) and still can't be paid: each step may
/// ask the ordinary planner up to three times.
pub(super) const MAX_COSTED_SOURCE_PLAN_STEPS: usize = 1024;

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
pub(super) struct PlanPrice {
    sacrifices: usize,
    /// The permanent whose ability is being paid for.
    paid_for: usize,
    /// Activations that cost or do more than `{T}`, mana and adding mana: life,
    /// damage, exertion.
    drawbacks: usize,
    creatures: usize,
    /// Sources that make several mana of any one color (Gilded Lotus), which are
    /// worth more later.
    bundles: usize,
    taps: usize,
}

impl PlanPrice {
    /// Both prices count by count, joined by `join`.
    fn zip(self, other: Self, join: fn(usize, usize) -> usize) -> Self {
        Self {
            sacrifices: join(self.sacrifices, other.sacrifices),
            paid_for: join(self.paid_for, other.paid_for),
            drawbacks: join(self.drawbacks, other.drawbacks),
            creatures: join(self.creatures, other.creatures),
            bundles: join(self.bundles, other.bundles),
            taps: join(self.taps, other.taps),
        }
    }

    /// What activating `rows` uses up, without what is used up for their own costs.
    pub(super) fn of_rows<'a>(
        state: &GameState,
        rows: impl IntoIterator<Item = &'a ManaSourceOption>,
        paid_for: Option<ObjectId>,
    ) -> Self {
        rows.into_iter()
            .map(|option| Self::of_row(state, option, paid_for))
            .sum()
    }

    fn of_row(state: &GameState, option: &ManaSourceOption, paid_for: Option<ObjectId>) -> Self {
        let is_creature = state
            .objects
            .get(&option.object_id)
            .is_some_and(|object| object.card_types.core_types.contains(&CoreType::Creature));
        Self {
            sacrifices: usize::from(option.penalty.tier_byte() > 0),
            paid_for: usize::from(paid_for == Some(option.object_id)),
            drawbacks: usize::from(mana_sources::mana_source_option_has_drawback_beyond_mana(
                state, option,
            )),
            creatures: usize::from(is_creature),
            bundles: usize::from(counted_single_color_bundle(state, option, None)),
            taps: 1,
        }
    }

    /// Whether a source is sacrificed and another one hurts besides. A sacrifice is
    /// a drawback itself.
    pub(super) fn hurts_besides_a_sacrifice(&self) -> bool {
        self.sacrifices > 0 && self.drawbacks > self.sacrifices
    }
}

impl std::iter::Sum for PlanPrice {
    fn sum<I: Iterator<Item = Self>>(prices: I) -> Self {
        prices.fold(Self::default(), |sum, price| {
            sum.zip(price, std::ops::Add::add)
        })
    }
}

/// What mana may be spent on in a payment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spending {
    /// The cost itself and the costs of the sources on the way to it.
    Anything,
    /// The cost itself, and not every source on the way.
    TheCostOnly,
}

/// One way in which an activation can take part in the plan: with the mana that may
/// be spent like that.
struct Use {
    spending: Spending,
    mana: Vec<AutoTapUnit>,
}

/// The uses of one row.
struct Uses {
    uses: Vec<Use>,
    /// How many mana the row adds, for whatever use.
    units: usize,
    /// Some of its mana has no place in the plan, but could pay for a source on the
    /// way (Omen Hawker's beside a Signet, for a spell).
    more_for_a_source: bool,
}

impl CostedSourceBoard<'_> {
    fn price(&self, option: &ManaSourceOption) -> PlanPrice {
        PlanPrice::of_row(self.state, option, self.paid_for)
    }

    fn is_bundle(&self, option: &ManaSourceOption) -> bool {
        counted_single_color_bundle(self.state, option, None)
    }

    /// The mana that one activation of `option` adds.
    fn output(&self, option: &ManaSourceOption) -> Vec<AutoTapUnit> {
        option_units_for_context(option, None, self.output_projection)
    }

    /// The ways to use the mana that `option` adds. `on_the_way` tells the payments that
    /// the sources which cost mana ask for.
    ///
    /// CR 106.6: a restriction belongs to a unit of mana, and the units of one
    /// activation can differ (Ancient Ziggurat beside Mirari's Wake). So a use takes
    /// only the units that may be spent like that. Mana that pays for a source on the way
    /// and not for the cost has no use here: the search keeps no account of who is owed
    /// what.
    fn uses<'c>(
        &self,
        option: &ManaSourceOption,
        on_the_way: impl Fn() -> &'c [(ObjectId, ActivationPaymentContext)],
    ) -> Uses {
        let mana = self.output(option);
        let mut uses = Uses {
            uses: Vec::new(),
            units: mana.len(),
            more_for_a_source: false,
        };
        let projected = super::projected_mana_output(option, self.output_projection);
        let units = projected.map(|groups| {
            let of_triggers = groups.triggers.iter().flat_map(|(_, units)| units);
            groups.base.iter().chain(of_triggers)
        });
        let unrestricted = match units.clone() {
            Some(mut units) => units.all(|unit| unit.restrictions.is_empty()),
            None => option.restrictions.is_empty(),
        };
        if unrestricted {
            uses.uses.push(Use {
                spending: Spending::Anything,
                mana,
            });
            return uses;
        }
        let restrictions: Vec<&[ManaRestriction]> = match units {
            Some(units) => units.map(|unit| unit.restrictions.as_slice()).collect(),
            None => vec![option.restrictions.as_slice(); mana.len()],
        };
        let mut for_anything = Vec::new();
        let mut for_the_cost = Vec::new();
        for (unit, restrictions) in mana.into_iter().zip(restrictions) {
            let allowed = |context: &PaymentContext<'_>| {
                restrictions
                    .iter()
                    .all(|restriction| restriction.allows(context))
            };
            let sources: Vec<bool> = on_the_way()
                .iter()
                .filter(|(source, _)| *source != option.object_id)
                .map(|(_, context)| allowed(&context.as_payment_context()))
                .collect();
            if restrictions.is_empty() || self.payment_context.is_some_and(allowed) {
                for_the_cost.push(unit);
                if restrictions.is_empty()
                    || (!sources.is_empty() && sources.iter().all(|&pays| pays))
                {
                    for_anything.push(unit);
                }
            } else {
                uses.more_for_a_source |= sources.contains(&true);
            }
        }
        if for_the_cost.len() > for_anything.len() {
            uses.uses.push(Use {
                spending: Spending::TheCostOnly,
                mana: for_the_cost,
            });
        }
        if !for_anything.is_empty() {
            uses.uses.push(Use {
                spending: Spending::Anything,
                mana: for_anything,
            });
        }
        uses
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

    /// Whether a unit's type alone tells what it may pay for here, as far as the
    /// mana in the pool and the cost itself go. What the sources add is a matter of
    /// [`Self::spending`].
    fn any_mana_will_do(&self) -> bool {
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
/// payment is not one that can be planned here, or nothing better was found. A
/// source whose amount of mana can change (a Nykthos, Gilded Lotus) has rules of its
/// own in the ordinary planner, which also checks how its cost is paid
/// (`plan_all_auto_tap_rows`): a complete plan with one stands as well.
///
/// Mana that pays for a source and not for the cost (Omen Hawker beside a Signet, for a
/// spell) is left out of the plan. The ordinary payment can still find it, so
/// its choice also stands against a plan that sacrifices or hurts for want of it.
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
        || (ordinary.covers_cost && ordinary.to_tap.iter().any(|row| board.is_bundle(row)))
        || !can_be_planned(cost)
        || !board.any_mana_will_do()
    {
        return None;
    }
    let to_beat = (ordinary.covers_cost && !ordinary.to_tap.iter().any(costs_mana))
        .then(|| PlanPrice::of_rows(board.state, &ordinary.to_tap, board.paid_for));
    let mut search = CostedSourceSearch::new(board, steps, to_beat);
    let owed = strictest_first(cost.clone());
    // The sources that the ordinary planner chose come first, in its order, and
    // stand among plans of one price. The search names the last one first.
    let mut chosen: Vec<usize> = ordinary
        .to_tap
        .iter()
        .rev()
        .filter_map(|option| search.rows.iter().position(|row| row.option == option))
        .collect();
    chosen.sort_by_key(|&index| search.rows[index].turn());
    if !chosen.is_empty() {
        search.explore(&owed, &mut Vec::new(), &chosen, chosen.len());
        search.seen.clear();
    }
    let every_row: Vec<usize> = (0..search.rows.len()).collect();
    search.explore(&owed, &mut Vec::new(), &every_row, 0);
    let ordinary_may_be_cheaper = search.mana_left_out
        && ordinary.covers_cost
        && search
            .best
            .is_some_and(|price| price.sacrifices > 0 || price.drawbacks > 0);
    search.found.filter(|_| !ordinary_may_be_cheaper)
}

/// `cost` with the symbols that only one color pays in front: [`left_after`]
/// serves them in this order.
fn strictest_first(cost: ManaCost) -> ManaCost {
    match cost {
        ManaCost::Cost {
            mut shards,
            generic,
        } => {
            shards.sort_by_key(|&shard| (colors_that_pay(shard).count_ones() != 1, shard));
            ManaCost::Cost { shards, generic }
        }
        other => other,
    }
}

/// What `mana` leaves of `owed` when it pays as many symbols as it can, the first
/// ones first, and generic mana with the rest.
fn left_after(mana: &[AutoTapUnit], owed: &ManaCost) -> ManaCost {
    let ManaCost::Cost { shards, generic } = owed else {
        return owed.clone();
    };
    let (needs, _) = auto_tap_needs(shards, None);
    let paid = match_auto_tap_output(mana, &needs, 0..needs.len());
    let spare = u32::try_from(mana.len() - paid.len()).unwrap_or(u32::MAX);
    ManaCost::Cost {
        shards: shards
            .iter()
            .enumerate()
            .filter(|(index, _)| !paid.contains(index))
            .map(|(_, &shard)| shard)
            .collect(),
        generic: generic.saturating_sub(spare),
    }
}

/// A set of colors, one bit for each of the first five of [`ManaType::ALL`].
type ColorSet = usize;

const COLOR_SETS: usize = 1 << 5;

fn color_set(mana_type: ManaType) -> ColorSet {
    mana_payment::mana_type_to_demand_index(mana_type).map_or(0, |slot| 1 << slot)
}

/// The colors one of which has to pay `shard`; none when something else can.
fn colors_that_pay(shard: ManaCostShard) -> ColorSet {
    match mana_payment::shard_to_mana_type(shard) {
        ShardRequirement::Single(color) => color_set(color),
        ShardRequirement::Hybrid(one, other) => color_set(one) | color_set(other),
        ShardRequirement::Phyrexian(_)
        | ShardRequirement::TwoGenericHybrid(_)
        | ShardRequirement::Snow
        | ShardRequirement::TwoOrMoreColorSource
        | ShardRequirement::X
        | ShardRequirement::ColorlessHybrid(_)
        | ShardRequirement::HybridPhyrexian(..)
        | ShardRequirement::TwoGenericHybridPhyrexian(_) => 0,
    }
}

/// The least mana that pays `cost`.
pub(super) fn least_mana(cost: &ManaCost) -> usize {
    match cost {
        ManaCost::Cost { shards, generic } => shards.len() + *generic as usize,
        _ => 0,
    }
}

/// An amount of mana, in all and for each set of colors.
#[derive(Clone)]
struct ManaCount {
    mana: usize,
    of_colors: [usize; COLOR_SETS],
}

impl ManaCount {
    /// What is there: `of_colors` counts the units of any color of the set.
    fn added(units: &[AutoTapUnit]) -> Self {
        let mut of_colors = [0; COLOR_SETS];
        for unit in units {
            let color = color_set(unit.mana_type);
            for (set, count) in of_colors.iter_mut().enumerate() {
                *count += usize::from(set & color != 0);
            }
        }
        Self {
            mana: units.len(),
            of_colors,
        }
    }

    /// What `cost` needs: `of_colors` counts the symbols that only colors of the
    /// set pay.
    fn needed(cost: &ManaCost) -> Self {
        let mut of_colors = [0; COLOR_SETS];
        if let ManaCost::Cost { shards, .. } = cost {
            for colors in shards.iter().map(|&shard| colors_that_pay(shard)) {
                for (set, count) in of_colors.iter_mut().enumerate() {
                    *count += usize::from(colors != 0 && colors & !set == 0);
                }
            }
        }
        Self {
            mana: least_mana(cost),
            of_colors,
        }
    }

    /// The sets of colors that something is needed of, without those that need no
    /// more than a smaller set in them does.
    fn telling_sets(&self) -> impl Iterator<Item = (ColorSet, usize)> + '_ {
        self.of_colors
            .iter()
            .copied()
            .enumerate()
            .filter(|&(set, needed)| {
                let smaller = (0..5).map(|slot| set & !(1 << slot));
                needed > 0
                    && smaller
                        .filter(|&smaller| smaller != set)
                        .all(|smaller| self.of_colors[smaller] < needed)
            })
    }
}

/// The most that one source can do for a payment and the least it can take
/// for it, whichever of its rows is used: a limit, not a plan. Also that of one
/// row by itself.
#[derive(Clone)]
struct SourceLimit {
    object_id: ObjectId,
    most: ManaCount,
    price: PlanPrice,
}

/// The limits of a set of sources.
#[derive(Clone, Default)]
struct SourceLimits(Vec<SourceLimit>);

impl SourceLimits {
    /// Counts one more way to use a source.
    fn add(&mut self, row: &SourceLimit) {
        let Some(limit) = self.0.iter_mut().find(|l| l.object_id == row.object_id) else {
            self.0.push(row.clone());
            return;
        };
        limit.most.mana = limit.most.mana.max(row.most.mana);
        for (most, count) in limit.most.of_colors.iter_mut().zip(row.most.of_colors) {
            *most = count.max(*most);
        }
        limit.price = limit.price.zip(row.price, std::cmp::min);
    }

    /// A price that paying `cost` from `pool` and these sources, without the
    /// `used` ones, can't go below; `None` when they can't pay it at all.
    ///
    /// Looks at the mana in all and at each set of colors. One color by itself
    /// is not enough: two lands for white or blue are two sources of each, and still
    /// can't pay {W}{W}{U}{U}.
    fn least_price(
        &self,
        cost: &ManaCost,
        pool: &ManaCount,
        used: &[ObjectId],
    ) -> Option<PlanPrice> {
        let needed = ManaCount::needed(cost);
        let missing = needed.mana.saturating_sub(pool.mana);
        let mut least = self.least_price_of(missing, used, |most| most.mana)?;
        for (set, needed) in needed.telling_sets() {
            let missing = needed.saturating_sub(pool.of_colors[set]);
            let of_colors = self.least_price_of(missing, used, |most| most.of_colors[set])?;
            least = least.zip(of_colors, std::cmp::max);
        }
        Some(least)
    }

    /// The least price of `missing` units, when a source adds `amount` of them.
    fn least_price_of(
        &self,
        missing: usize,
        used: &[ObjectId],
        amount: impl Fn(&ManaCount) -> usize,
    ) -> Option<PlanPrice> {
        if missing == 0 {
            return Some(PlanPrice::default());
        }
        let mut supply: Vec<(usize, PlanPrice)> = self
            .0
            .iter()
            .map(|limit| (limit, amount(&limit.most)))
            .filter(|(limit, amount)| *amount > 0 && !used.contains(&limit.object_id))
            .map(|(limit, amount)| (amount, limit.price))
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
            bundles: fewest(|price| price.bundles),
            taps: fewest(|price| price.taps),
        })
    }
}

/// One way to use a source that the search itself decides on: one that costs mana,
/// or whose mana doesn't all pay for anything.
struct Row<'a> {
    option: &'a ManaSourceOption,
    cost: Option<&'a ManaCost>,
    spending: Spending,
    output: Vec<AutoTapUnit>,
    price: PlanPrice,
}

/// When a row can be used in a search that works backwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Turn {
    /// While nothing but the cost is owed; so it stays when the row costs nothing.
    First,
    /// The same, but this row adds its own cost.
    LastOfTheFirst,
    /// At any time.
    Any,
}

impl Row<'_> {
    fn turn(&self) -> Turn {
        match (self.spending, self.cost) {
            (Spending::TheCostOnly, None) => Turn::First,
            (Spending::TheCostOnly, Some(_)) => Turn::LastOfTheFirst,
            (Spending::Anything, _) => Turn::Any,
        }
    }

    /// Whether it makes no difference which of the two sources is used.
    fn is_twin_of(&self, other: &Self) -> bool {
        self.option.object_id != other.option.object_id
            && self.option.ability_index == other.option.ability_index
            && self.output == other.output
            && self.cost == other.cost
            && self.spending == other.spending
            && self.price == other.price
    }
}

/// The rows that cost no mana and pay for anything with all of it, in the ways the ordinary
/// planner is asked for them.
struct FreeRows {
    rows: Vec<ManaSourceOption>,
    orders: OnceCell<Vec<Vec<ManaSourceOption>>>,
}

impl FreeRows {
    /// Without those that sacrifice or hurt while the source has another row; the
    /// same with those that add the most in front, because the planner taps a
    /// Talisman before Sol Ring if that came first; and all of them. Made when the
    /// first plan is asked for, because many costs are refused before.
    fn orders(&self, board: &CostedSourceBoard<'_>) -> &[Vec<ManaSourceOption>] {
        self.orders.get_or_init(|| {
            let spared = rows_without_avoidable_drawback_combinations(
                board.state,
                &self.rows,
                board.output_projection,
            );
            let mut widest_first = spared.as_ref().unwrap_or(&self.rows).clone();
            widest_first.sort_by_cached_key(|option| std::cmp::Reverse(board.output(option).len()));
            match spared {
                Some(spared) => vec![spared, widest_first, self.rows.clone()],
                None => vec![self.rows.clone(), widest_first],
            }
        })
    }
}

struct CostedSourceSearch<'a> {
    board: &'a CostedSourceBoard<'a>,
    /// The mana that is floating already.
    pool: Vec<AutoTapUnit>,
    pool_count: ManaCount,
    /// In the order of their turns.
    rows: Vec<Row<'a>>,
    free: FreeRows,
    /// What the sources whose mana pays for anything can do, and what they can do
    /// without mana.
    limits: SourceLimits,
    free_limits: SourceLimits,
    /// What all sources can do while nothing but the cost is owed, if that is more.
    first_limits: Option<SourceLimits>,
    steps_left: usize,
    /// The sources used and the amount owed, as far as the search has been.
    seen: BTreeSet<(Vec<ObjectId>, ManaCost)>,
    /// The lowest price so far, and the plan that has it when the search found
    /// that plan itself.
    best: Option<PlanPrice>,
    found: Option<CostedSourcePlan>,
    /// Whether a source has mana for another one that the plan can't use
    /// ([`Uses::more_for_a_source`]).
    mana_left_out: bool,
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
        let contexts: OnceCell<Vec<(ObjectId, ActivationPaymentContext)>> = OnceCell::new();
        let on_the_way = || -> &[(ObjectId, ActivationPaymentContext)] {
            contexts.get_or_init(|| {
                board
                    .available
                    .iter()
                    .filter(|option| board.mana_cost(option).is_some())
                    .map(|option| {
                        let source = option.object_id;
                        let context =
                            activation_payment_context(board.state, source, option.ability_index);
                        (source, context)
                    })
                    .collect()
            })
        };
        let mut rows = Vec::new();
        let mut free = Vec::new();
        let mut limits = SourceLimits::default();
        let mut free_limits = SourceLimits::default();
        let mut for_the_cost_only = Vec::new();
        let mut mana_left_out = false;
        for option in board.available {
            let cost = board.mana_cost(option);
            if cost.is_none() && super::mana_source_has_mana_sub_cost(board.state, option) {
                continue;
            }
            let price = board.price(option);
            let Uses {
                uses,
                units,
                more_for_a_source,
            } = board.uses(option, on_the_way);
            mana_left_out |= more_for_a_source;
            for Use { spending, mana } in uses {
                let mut most = ManaCount::added(&mana);
                most.mana = most.mana.saturating_sub(cost.map_or(0, least_mana));
                let limit = SourceLimit {
                    object_id: option.object_id,
                    most,
                    price,
                };
                if spending == Spending::TheCostOnly {
                    for_the_cost_only.push(limit);
                } else {
                    limits.add(&limit);
                    if cost.is_none() && mana.len() == units {
                        free_limits.add(&limit);
                        free.push(option.clone());
                        continue;
                    }
                }
                rows.push(Row {
                    option,
                    cost,
                    spending,
                    output: mana,
                    price,
                });
            }
        }
        rows.sort_by_key(Row::turn);
        let first_limits = (!for_the_cost_only.is_empty()).then(|| {
            let mut all = limits.clone();
            for limit in &for_the_cost_only {
                all.add(limit);
            }
            all
        });
        let pool: Vec<AutoTapUnit> = board
            .pool
            .units()
            .map(|unit| AutoTapUnit {
                mana_type: unit.color,
                supertype: unit.supertype,
                source_color_capability: unit.source_could_produce_two_or_more_colors.into(),
            })
            .collect();
        Self {
            board,
            pool_count: ManaCount::added(&pool),
            pool,
            rows,
            free: FreeRows {
                rows: free,
                orders: OnceCell::new(),
            },
            limits,
            free_limits,
            first_limits,
            steps_left,
            seen: BTreeSet::new(),
            best: to_beat,
            found: None,
            mana_left_out,
        }
    }

    fn beats_best(&self, price: PlanPrice) -> bool {
        self.best.is_none_or(|best| price < best)
    }

    /// Look for a plan that pays `owed` once the rows of `path` have been used,
    /// the one that is activated last first. `rows`, in the order of their turns, may
    /// be used on top; plans with fewer than `fewest_rows` of them are not asked for.
    fn explore(
        &mut self,
        owed: &ManaCost,
        path: &mut Vec<Step>,
        rows: &[usize],
        fewest_rows: usize,
    ) {
        let mut used: Vec<ObjectId> = path
            .iter()
            .map(|step| self.rows[step.row].option.object_id)
            .collect();
        used.sort_unstable();
        if self.steps_left == 0 || !self.seen.insert((used.clone(), owed.clone())) {
            return;
        }
        self.steps_left -= 1;
        let so_far: PlanPrice = path.iter().map(|step| self.rows[step.row].price).sum();
        let at_least = |limits: &SourceLimits| {
            let rest = limits.least_price(owed, &self.pool_count, &used)?;
            Some([so_far, rest].into_iter().sum::<PlanPrice>())
        };
        let only_the_cost_is_owed = path
            .iter()
            .all(|step| self.rows[step.row].turn() == Turn::First);
        let limits = self
            .first_limits
            .as_ref()
            .filter(|_| only_the_cost_is_owed)
            .unwrap_or(&self.limits);
        if !at_least(limits).is_some_and(|price| self.beats_best(price)) {
            return;
        }
        let free_price = (path.len() >= fewest_rows)
            .then(|| at_least(&self.free_limits))
            .flatten();
        let orders = free_price.map_or(&[][..], |_| self.free.orders(self.board));
        for order in orders {
            // Each is asked only while the plans before it could be cheaper.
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
            let row = &self.rows[index];
            let is_used = |row: &Row<'_>| used.contains(&row.option.object_id);
            if is_used(row)
                || (row.turn() != Turn::Any && !only_the_cost_is_owed)
                || rows[..position].iter().any(|&earlier| {
                    let earlier = &self.rows[earlier];
                    !is_used(earlier) && earlier.is_twin_of(row)
                })
            {
                continue;
            }
            let left = left_after(&row.output, owed);
            let next = match row.cost {
                Some(cost) => strictest_first(restrictions::add_mana_cost(&left, cost)),
                None => left.clone(),
            };
            // Pays nothing, or nothing but its own cost.
            if left == *owed || next == *owed {
                continue;
            }
            // Rows that cost nothing come to the same in any order: one is enough.
            let further = match row.turn() {
                Turn::First => &rows[position + 1..],
                Turn::LastOfTheFirst | Turn::Any => rows,
            };
            path.push(Step { row: index, left });
            self.explore(&next, path, further, fewest_rows);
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
        let owed = left_after(&self.pool, owed);
        if least_mana(&owed) == 0 {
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
            self.board.payment_context,
            AutoTapFunding::Conservative,
            self.board.output_projection,
        );
        plan.covers_cost.then_some(plan.to_tap)
    }

    fn complete(&self, free: Vec<ManaSourceOption>, path: &[Step]) -> CostedSourcePlan {
        let planned = || path.iter().rev().map(|step| (&self.rows[step.row], step));
        let to_tap: Vec<ManaSourceOption> = free
            .into_iter()
            .chain(planned().map(|(row, _)| row.option.clone()))
            .collect();
        CostedSourcePlan {
            used_sources: to_tap.iter().map(|option| option.object_id).collect(),
            to_tap,
            left_to_pay: planned()
                .filter(|(row, _)| row.cost.is_some())
                .map(|(_, step)| step.left.clone())
                .collect(),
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
    use ManaCostShard::{Blue, Green, White};

    /// Hands `then` the board with `sources` on it and the ordinary planner's choice
    /// for `cost`.
    fn on_a_board_with<T>(
        sources: &[&str],
        cost: &ManaCost,
        then: impl FnOnce(&CostedSourceBoard<'_>, &AutoTapPlan) -> T,
    ) -> T {
        let mut scenario = GameScenario::new();
        for name in sources {
            scenario.add_real_card(P0, name, Zone::Battlefield, shared_card_db());
        }
        let runner = scenario.build();
        let state = runner.state();
        let snapshot =
            collect_sorted_auto_tap_source_options(state, P0, None, &HashSet::new(), None);
        let (ordinary, _) = choose_auto_tap_plan(
            state,
            &snapshot.mana_trigger_sources,
            &snapshot.sources,
            &AutoTapRequirements::new(cost, None).expect("a mana cost"),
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
        then(&board, &ordinary)
    }

    /// The ordinary planner's choice for a cost from `sources`, and for each limit
    /// from 0 to the real one what the search makes of it: the names of the
    /// sources in the order of their activation.
    fn plans_by_steps(
        sources: &[&str],
        shards: Vec<ManaCostShard>,
        generic: u32,
    ) -> (Vec<String>, Vec<Option<Vec<String>>>) {
        let cost = ManaCost::Cost { shards, generic };
        on_a_board_with(sources, &cost, |board, ordinary| {
            let names = |rows: &[ManaSourceOption]| -> Vec<String> {
                rows.iter()
                    .map(|row| board.state.objects[&row.object_id].name.clone())
                    .collect()
            };
            let plans = (0..=MAX_COSTED_SOURCE_PLAN_STEPS)
                .map(|steps| {
                    plan_within(steps, board, &cost, ordinary).map(|plan| names(&plan.to_tap))
                })
                .collect();
            (names(&ordinary.to_tap), plans)
        })
    }

    /// How many steps the whole search for a cost from `sources` takes, and whether
    /// it finds a plan.
    fn steps_taken(sources: &[&str], shards: Vec<ManaCostShard>, generic: u32) -> (usize, bool) {
        let cost = ManaCost::Cost { shards, generic };
        on_a_board_with(sources, &cost, |board, _| {
            let mut search = CostedSourceSearch::new(board, MAX_COSTED_SOURCE_PLAN_STEPS, None);
            let every_row: Vec<usize> = (0..search.rows.len()).collect();
            search.explore(
                &strictest_first(cost.clone()),
                &mut Vec::new(),
                &every_row,
                0,
            );
            (
                MAX_COSTED_SOURCE_PLAN_STEPS - search.steps_left,
                search.found.is_some(),
            )
        })
    }

    /// `{3}{W}{W}{U}{U}` beside two lands for white or blue: there is enough of each
    /// color by itself, but not of the two together, however many Signets of other
    /// colors there are. That is seen in the first step. With two more lands for
    /// those colors the cost is payable.
    #[test]
    fn colors_that_only_the_same_sources_make_are_counted_together() {
        let lands_and_signets = [
            "Adarkar Wastes",
            "Adarkar Wastes",
            "Forest",
            "Forest",
            "Forest",
            "Forest",
            "Gruul Signet",
            "Golgari Signet",
            "Rakdos Signet",
        ];
        let cost = || vec![White, White, Blue, Blue];
        assert_eq!(steps_taken(&lands_and_signets, cost(), 3), (1, false));

        let two_more = [&lands_and_signets[..], &["Plains", "Island"]].concat();
        let (_, paid) = steps_taken(&two_more, cost(), 3);
        assert!(paid);
    }

    /// `{G}{G}{W}` from Elvish Mystic, a Selesnya and a Simic Signet needs more than
    /// one step. With too few there is no plan, and the ordinary one stands; from
    /// there on the plan is whole and stays the same.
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
        let whole = ["Elvish Mystic", "Simic Signet", "Selesnya Signet"].map(str::to_string);
        assert!(plans[needed..]
            .iter()
            .all(|plan| plan.as_deref() == Some(&whole[..])));
    }

    /// A longer search never ends with a worse plan: none is the worst, then one
    /// that taps the Pilgrim, then one with more taps.
    #[test]
    fn more_steps_never_make_the_plan_worse() {
        for (sources, shards, generic, best) in [
            (
                &[
                    "Avacyn's Pilgrim",
                    "Selesnya Signet",
                    "Azorius Signet",
                    "Forest",
                    "Forest",
                ][..],
                vec![White, White],
                1,
                (false, 3),
            ),
            (
                &[
                    "Avacyn's Pilgrim",
                    "Selesnya Signet",
                    "Talisman of Unity",
                    "Sol Ring",
                ],
                vec![Green],
                3,
                (false, 3),
            ),
        ] {
            let (_, plans) = plans_by_steps(sources, shards, generic);
            let worth: Vec<(bool, usize)> = plans
                .iter()
                .map(|plan| {
                    plan.as_ref().map_or((true, usize::MAX), |plan| {
                        let taps_the_pilgrim = plan.iter().any(|name| name == "Avacyn's Pilgrim");
                        (taps_the_pilgrim, plan.len())
                    })
                })
                .collect();
            assert!(worth.is_sorted_by(|shorter, longer| shorter >= longer));
            assert_eq!(worth.last(), Some(&best), "{sources:?}: {:?}", plans.last());
        }
    }
}
