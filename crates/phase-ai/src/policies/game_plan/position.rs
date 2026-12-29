//! A plan read against a position: what each rule says about a move.

use engine::ai_support::CandidateAction;
use engine::game::casting::effective_spell_cost;
use engine::game::engine::apply_as_current_for_simulation;
use engine::game::game_object::GameObject;
use engine::game::mana_abilities::is_mana_ability;
use engine::game::mana_sources::{activatable_mana_options, max_mana_yield};
use engine::game::restrictions::ability_usage_key;
use engine::game::turns::unspent_mana_stays;
use engine::game::{extract_x_mana_cost, max_x_value, players};
use engine::types::ability::{AbilityDefinition, AbilityKind, CostCategory};
use engine::types::actions::GameAction;
use engine::types::card_type::CoreType;
use engine::types::game_state::{GameState, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaType;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

use crate::cast_facts::effective_activated_ability;
use crate::combat_ai::unblocked_attack_beats;
use crate::config::Goal;
use crate::game_plan::{GamePlan, PlanRule, Until};
use crate::projection::settle_after;

use super::super::context::PolicyContext;
use super::super::effect_classify::ability_is_temporary_combat_modifier;
use super::super::win_fast::without_altars;
use super::agenda::{Moment, Move, Word};
use super::notes::with_notes;

/// So many times a card has to win with other libraries and other dice before it counts as
/// winning. Otherwise a card that wins now and then would be cast after a few turns.
const ATTEMPTS_THAT_AGREE: u64 = 3;

/// The plan and the position it is read against.
pub(super) struct Position<'a> {
    pub(super) state: &'a GameState,
    pub(super) player: PlayerId,
    pub(super) plan: &'a GamePlan,
}

impl<'a> Position<'a> {
    pub(super) fn of(ctx: &PolicyContext<'a>, plan: &'a GamePlan) -> Self {
        Self {
            state: ctx.state,
            player: ctx.ai_player,
            plan,
        }
    }

    pub(super) fn rules(&self) -> impl Iterator<Item = (usize, &'a PlanRule)> {
        self.plan.rules.iter().enumerate()
    }

    fn is_own_turn(&self) -> bool {
        self.state.active_player == self.player
    }

    pub(super) fn moment(&self) -> Moment {
        match self.state.phase {
            _ if !self.is_own_turn() || !self.state.stack.is_empty() => Moment::Other,
            Phase::PreCombatMain => Moment::MainPhaseBeforeCombat,
            Phase::PostCombatMain => Moment::MainPhaseAfterCombat,
            _ => Moment::Other,
        }
    }

    fn is_own_main_phase(&self) -> bool {
        self.moment() != Moment::Other
    }

    /// The bot's turns so far, this one included if it is one.
    pub(super) fn own_turns(&self) -> u32 {
        self.state.players[usize::from(self.player.0)].turns_taken
    }

    /// Whether a rule above the one at this place names a card to cast that the bot has in
    /// hand or in the command zone, castable or not.
    pub(super) fn a_card_is_due_before(&self, rule: usize) -> bool {
        let hand = self.state.players[usize::from(self.player.0)].hand.iter();
        let mut at_hand = hand
            .chain(self.state.command_zone.iter())
            .filter_map(|id| self.state.objects.get(id))
            .filter(|object| object.owner == self.player && !is_a_land(object));
        at_hand.any(|object| {
            self.plan.rules[..rule].iter().any(|rule| match rule {
                PlanRule::PlayEarly { card } | PlanRule::SaveUntil { card, .. } => {
                    card == goes_by(object)
                }
                PlanRule::FindFirst { .. }
                | PlanRule::UseEveryTurn { .. }
                | PlanRule::SpareMana { .. }
                | PlanRule::StopAtLife { .. } => false,
            })
        })
    }

    /// What the first rule with a word on `mv` says.
    pub(super) fn word_on(
        &self,
        ctx: &PolicyContext<'_>,
        mv: Move,
        candidate: &CandidateAction,
    ) -> Option<Word> {
        let object = self.state.objects.get(&mv.object())?;
        let name = goes_by(object);
        self.rules()
            .filter(|(_, rule)| names_the_card(rule, name))
            .find_map(|(place, rule)| match (rule, mv) {
                // The rule means the spell, not the land on its back.
                (PlanRule::PlayEarly { .. } | PlanRule::SaveUntil { .. }, Move::Play(_))
                    if !is_a_land(object) =>
                {
                    Some(Word::No("game_plan_wanted_for_its_front"))
                }
                (PlanRule::PlayEarly { .. }, Move::Play(_) | Move::Cast(_)) => {
                    self.is_own_main_phase().then_some(Word::Now(place))
                }
                (PlanRule::SaveUntil { until, .. }, Move::Play(_) | Move::Cast(_)) => {
                    match (until, self.has_come(ctx, until, object, mv, candidate)) {
                        (Until::ItWins, true) => Some(Word::Wins),
                        (_, true) => self.is_own_main_phase().then_some(Word::Now(place)),
                        (Until::Turn { .. }, false) => Some(Word::Later),
                        (
                            Until::ItWins | Until::XIsAtLeast { .. } | Until::Creatures { .. },
                            false,
                        ) => Some(Word::Saved(place)),
                    }
                }
                // Neither cycled nor put away.
                (PlanRule::SaveUntil { .. }, Move::Use { .. }) if object.zone == Zone::Hand => {
                    Some(Word::No("game_plan_stays_in_hand"))
                }
                (PlanRule::SaveUntil { .. }, Move::PutAway(_)) => {
                    Some(Word::No("game_plan_stays_in_hand"))
                }
                (PlanRule::UseEveryTurn { .. }, Move::Use { source, ability }) => {
                    let definition = self.definition(&candidate.action)?;
                    let is_due = self.is_own_main_phase()
                        && object.zone != Zone::Hand
                        && is_meant_by_use(object, &definition)
                        && !self.was_used_this_turn(source, ability)
                        && self.has_mana_for_x(&definition);
                    is_due.then_some(Word::Now(place))
                }
                (PlanRule::SpareMana { .. }, Move::Use { .. }) => {
                    let definition = self.definition(&candidate.action)?;
                    // A bonus until end of turn is of no use after combat. The bot has its
                    // own eye for the moment of those.
                    let gets_the_mana = self.is_own_turn()
                        && object.zone != Zone::Hand
                        && costs_mana(&definition)
                        && !ability_is_temporary_combat_modifier(&definition)
                        && self.has_mana_for_x(&definition);
                    gets_the_mana.then_some(Word::Spare(place))
                }
                (PlanRule::StopAtLife { life, .. }, Move::Use { .. }) => self
                    .is_at_life(*life)
                    .then_some(Word::No("game_plan_life_is_low")),
                (
                    PlanRule::FindFirst { .. }
                    | PlanRule::PlayEarly { .. }
                    | PlanRule::SaveUntil { .. }
                    | PlanRule::UseEveryTurn { .. }
                    | PlanRule::SpareMana { .. }
                    | PlanRule::StopAtLife { .. },
                    _,
                ) => None,
            })
    }

    fn definition(&self, action: &GameAction) -> Option<AbilityDefinition> {
        effective_activated_ability(self.state, action)
    }

    /// Whether an ability that is paid with X would get more than nothing.
    fn has_mana_for_x(&self, ability: &AbilityDefinition) -> bool {
        ability
            .cost
            .as_ref()
            .and_then(extract_x_mana_cost)
            .is_none_or(|(cost, _)| max_x_value(self.state, self.player, &cost, None) > 0)
    }

    /// Whether the bot can do this and pay for it with mana that would go away. Mana that an
    /// effect keeps in the pool when the steps end isn't spare. Asked on a copy of the game,
    /// because which mana pays is the engine's choice: if that takes some that stays, the
    /// ability waits. What costs X is asked for the least that does something.
    pub(super) fn spares_what_stays(&self, action: &GameAction) -> bool {
        let kept: Vec<ManaType> = ManaType::ALL
            .into_iter()
            .filter(|mana| unspent_mana_stays(self.state, self.player, *mana).is_some())
            .collect();
        if kept.is_empty() {
            return true;
        }
        let mut after = self.state.clone();
        if apply_as_current_for_simulation(&mut after, action.clone()).is_err() {
            return false;
        }
        if let WaitingFor::ChooseXValue { min, .. } = after.waiting_for {
            let least = GameAction::ChooseX { value: min.max(1) };
            if apply_as_current_for_simulation(&mut after, least).is_err() {
                return false;
            }
        }
        // Another question comes before the payment: it can't be told yet.
        matches!(after.waiting_for, WaitingFor::Priority { .. })
            && mana_that_stays(&after, self.player, &kept)
                >= mana_that_stays(self.state, self.player, &kept)
    }

    fn was_used_this_turn(&self, source: ObjectId, ability: usize) -> bool {
        ability_usage_key(self.state, source, ability)
            .and_then(|key| self.state.activated_abilities_this_turn.get(&key).copied())
            .is_some_and(|times| times > 0)
    }

    pub(super) fn is_at_life(&self, life: u32) -> bool {
        i64::from(self.state.players[usize::from(self.player.0)].life) <= i64::from(life)
    }

    /// Whether the moment for a saved card has come.
    fn has_come(
        &self,
        ctx: &PolicyContext<'_>,
        until: &Until,
        card: &GameObject,
        mv: Move,
        candidate: &CandidateAction,
    ) -> bool {
        match until {
            // Only the decision that is really taken is worth playing the card out.
            Until::ItWins => ctx.at_root() && self.wins_with(ctx, mv, &candidate.action),
            Until::XIsAtLeast { x } => self.greatest_x(card, ctx.config.goal) >= *x,
            Until::Creatures { count } => {
                let creatures = self
                    .state
                    .battlefield
                    .iter()
                    .filter_map(|id| self.state.objects.get(id))
                    .filter(|object| {
                        object.controller == self.player
                            && object.is_phased_in_permanent()
                            && object.card_types.core_types.contains(&CoreType::Creature)
                    })
                    .count();
                creatures as u64 >= u64::from(*count)
            }
            Until::Turn { turn } => self.own_turns() >= *turn,
        }
    }

    /// Without the mana that the bot will not pay with when it chooses X.
    fn greatest_x(&self, card: &GameObject, goal: Goal) -> u32 {
        let cost = effective_spell_cost(self.state, self.player, card.id)
            .unwrap_or_else(|| card.mana_cost.clone());
        let without_altars = match goal {
            Goal::WinFast => without_altars(self.state, self.player),
            Goal::BeatOpponents => None,
        };
        let state = without_altars.as_ref().unwrap_or(self.state);
        max_x_value(state, self.player, &cost, Some(card.id))
    }

    /// Whether an opponent loses this turn if the card is played now. Asked once in a
    /// position, because it plays the card out on a copy of the game.
    fn wins_with(&self, ctx: &PolicyContext<'_>, mv: Move, action: &GameAction) -> bool {
        let asked_at = crate::planner::cached_position_hash(self.state);
        let session = &ctx.context.session;
        if let Some(answer) = with_notes(session, |notes| notes.answer(asked_at, mv)).flatten() {
            return answer;
        }
        let answer = players::opponents(self.state, self.player)
            .into_iter()
            .any(|opponent| {
                (0..ATTEMPTS_THAT_AGREE).all(|attempt| {
                    settle_after(self.state, self.player, opponent, action, attempt)
                        .is_some_and(|after| self.has_beaten(opponent, &after))
                })
            });
        with_notes(session, |notes| {
            notes.keep(asked_at, mv, answer);
            if answer {
                notes.winner = Some((self.state.turn_number, mv.object()));
            }
        });
        answer
    }

    /// Whether `opponent` has lost in `after`, or loses to the attack that is still to
    /// come in this turn.
    fn has_beaten(&self, opponent: PlayerId, after: &GameState) -> bool {
        if let WaitingFor::GameOver { winner } = &after.waiting_for {
            return *winner == Some(self.player);
        }
        if after.players[usize::from(self.player.0)].is_eliminated {
            return false;
        }
        after.players[usize::from(opponent.0)].is_eliminated
            || (self.is_own_turn()
                && matches!(
                    self.state.phase,
                    Phase::Upkeep | Phase::Draw | Phase::PreCombatMain | Phase::BeginCombat
                )
                && unblocked_attack_beats(after, self.player, opponent))
    }

    /// The lands that can be played, the wanted ones first. The others only count when a
    /// card waits to be cast after the land, or when the bot would play the only one before
    /// it looks at anything else. A spell with a land on its back is wanted for the spell.
    pub(super) fn lands_in_order(
        &self,
        lands: Vec<Move>,
        the_others_count: bool,
    ) -> Vec<Vec<Move>> {
        let ids: Vec<ObjectId> = lands
            .iter()
            .map(|mv| mv.object())
            .filter(|id| self.state.objects.get(id).is_some_and(is_a_land))
            .collect();
        let mut wanted: Vec<(usize, ObjectId)> = self
            .wanted_places(&ids)
            .into_iter()
            .zip(ids)
            .filter_map(|(place, land)| Some((place?, land)))
            .collect();
        wanted.sort_by_key(|(place, _)| *place);
        let mut order: Vec<Vec<Move>> = wanted
            .into_iter()
            .map(|(_, land)| vec![Move::Play(land)])
            .collect();
        if the_others_count {
            order.push(lands);
        }
        order
    }

    /// Whether the plan saves the card for later.
    pub(super) fn stays_in_hand(&self, card: ObjectId) -> bool {
        self.state.objects.get(&card).is_some_and(|object| {
            self.plan.rules.iter().any(
                |rule| matches!(rule, PlanRule::SaveUntil { card, .. } if card == goes_by(object)),
            )
        })
    }
}

/// How much mana of these types there is: in the pool, and what the untapped sources of them
/// can still add.
fn mana_that_stays(state: &GameState, player: PlayerId, kept: &[ManaType]) -> u32 {
    let pool = &state.players[usize::from(player.0)].mana_pool;
    let floating: usize = kept.iter().map(|mana| pool.count_color(*mana)).sum();
    let makes_it = |source: &ObjectId| {
        activatable_mana_options(state, *source, player)
            .iter()
            .any(|option| kept.contains(&option.mana_type))
    };
    let to_come = state
        .battlefield
        .iter()
        .filter(|source| makes_it(source))
        .map(|source| max_mana_yield(state, *source, player))
        .sum::<u32>();
    floating as u32 + to_come
}

/// The name of the face that the card has in every other zone: the front one. A copy goes
/// by the name it has copied.
pub(super) fn goes_by(object: &GameObject) -> &str {
    let shows_the_back = object.transformed != object.modal_back_face;
    match &object.back_face {
        Some(front) if shows_the_back || object.face_down => &front.name,
        _ => &object.name,
    }
}

/// Of a card in hand: whether its front is a land.
pub(super) fn is_a_land(card: &GameObject) -> bool {
    card.card_types.core_types.contains(&CoreType::Land)
}

pub(super) fn names_the_card(rule: &PlanRule, name: &str) -> bool {
    match rule {
        PlanRule::FindFirst { .. } => false,
        PlanRule::PlayEarly { card }
        | PlanRule::SaveUntil { card, .. }
        | PlanRule::UseEveryTurn { card }
        | PlanRule::SpareMana { card }
        | PlanRule::StopAtLife { card, .. } => card == name,
    }
}

fn costs_mana(ability: &AbilityDefinition) -> bool {
    ability.cost_categories().contains(&CostCategory::ManaOnly)
}

/// Which ability "use it each turn" means: those that cost mana, or any that isn't for
/// mana when the card has none of that kind.
fn is_meant_by_use(object: &GameObject, ability: &AbilityDefinition) -> bool {
    let counts = |ability: &AbilityDefinition| {
        ability.kind == AbilityKind::Activated && !is_mana_ability(ability)
    };
    counts(ability)
        && (costs_mana(ability)
            || !object
                .abilities
                .iter()
                .any(|other| counts(other) && costs_mana(other)))
}
