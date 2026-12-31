//! Plays a card at a table: who does what, and how each question is answered.
//!
//! The engine lists every legal answer to a question. The table says which of them it
//! wants, and among these the bot takes the one that it thinks best.

use std::collections::{HashSet, VecDeque};

use engine::ai_support::{legal_actions_full, AiDecisionContract};
use engine::game::casting::activated_ability_definitions;
use engine::game::flip::flip_permanent;
use engine::game::mana_abilities::is_mana_ability;
use engine::game::object_reads::Reader;
use engine::types::ability::{
    AbilityCost, AbilityDefinition, AdditionalCost, ChoiceType, TargetFilter, TargetRef,
};
use engine::types::actions::{
    AlternativeCastDecision, CastChoice, DebugAction, GameAction, LearnOption,
    ResolutionOptionalPaymentChoice,
};
use engine::types::attack_target::AttackTarget;
use engine::types::card_type::CoreType;
use engine::types::counter::CounterType;
use engine::types::game_state::{
    GameState, PayCostKind, PayableResource, ReplacementChoiceKind, WaitingFor,
};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;
use phase_ai::auto_play::eligible_ai_decision;
use phase_ai::config::{create_config_for_players, AiConfig, AiDifficulty, Platform};
use phase_ai::contest::settle_headless_contest;
use phase_ai::search::score_candidates;
use rand::rngs::StdRng;
use rand::SeedableRng;

use super::record::Recorder;
use super::table::{
    debug, move_to_battlefield, Entry, Half, Seated, TableKind, Way, FOE, FOES_DAMAGE,
    FOES_REMOVAL, ME,
};
use super::Game;

/// A game has about 300 steps. One that needs more than this goes in circles.
const STEPS: usize = 2000;

/// How often an ability that isn't the card's own, but came from it, is used in a turn.
const BORROWED_PER_TURN: usize = 2;

/// How often "do it again" is answered with yes.
const REPEATS: usize = 2;

/// The most life that is paid when the amount is free to choose.
const MOST_LIFE: i64 = 5;

/// For answers that take back the question itself, and those with a lasting effect.
const LAST_RESORT: i64 = 1_000_000;
const UNWANTED: i64 = 1_000;

pub(super) fn play(seated: Seated, kind: TableKind) -> Game {
    let mut state = seated.state;
    let mut recorder = Recorder::new(&state, &seated.copies);
    let mut director = Director::new(&state, kind, seated.way, seated.is_land, seated.copies);
    let stop = director.run(&mut state, &mut recorder);
    recorder.board(&state, "end");
    let zone_at_end = match state.objects.get(&director.copies[0]) {
        Some(card) => format!("{:?}", card.zone),
        None => "nowhere".to_string(),
    };
    let written = recorder.finish();
    Game {
        cast: director.arrived.is_some(),
        how: director.arrived.unwrap_or_else(|| "never".to_string()),
        stop,
        zone_at_end,
        abilities_used: written.abilities_used,
        triggers_fired: written.triggers_fired,
        prompts: written.prompts,
        boards: written.boards,
        log: written.log,
    }
}

/// Something of the table's own that a player does in a certain turn.
struct Planned {
    turn: u32,
    phase: Phase,
    player: PlayerId,
    deed: Deed,
}

enum Deed {
    Land,
    Cast(&'static str),
    /// At the tested card, if it is on the battlefield.
    CastAtTheCard(&'static str),
    Activate(&'static str),
}

fn planned(kind: TableKind) -> VecDeque<Planned> {
    use Deed::{Activate, Cast, CastAtTheCard, Land};
    let deed = |turn, phase, player, deed| Planned {
        turn,
        phase,
        player,
        deed,
    };
    let (first, second) = (Phase::PreCombatMain, Phase::PostCombatMain);
    match kind {
        TableKind::Willing => VecDeque::from([
            deed(11, first, ME, Land),
            deed(11, first, ME, Cast("Coral Merfolk")),
            deed(11, first, ME, Cast("Shock")),
            deed(13, first, ME, Cast("Divination")),
        ]),
        TableKind::Hostile => VecDeque::from([
            deed(8, first, FOE, Cast("Hill Giant")),
            deed(8, first, FOE, Cast("Inspiration")),
            deed(8, first, FOE, Activate("Rod of Ruin")),
            deed(10, first, FOE, Cast("Coral Merfolk")),
            deed(10, first, FOE, Cast("Shock")),
            deed(10, second, FOE, CastAtTheCard(FOES_DAMAGE)),
            deed(10, second, FOE, CastAtTheCard(FOES_REMOVAL)),
            deed(11, first, ME, Land),
            deed(13, first, ME, Cast("Coral Merfolk")),
            deed(14, second, FOE, CastAtTheCard(FOES_REMOVAL)),
        ]),
        TableKind::Rich => VecDeque::from([
            deed(10, first, FOE, Cast("Coral Merfolk")),
            deed(10, first, FOE, Cast("Shock")),
            deed(11, first, ME, Land),
            deed(11, first, ME, Cast("Goblin Piker")),
            deed(11, first, ME, Cast("Shock")),
            deed(13, first, ME, Cast("Holy Strength")),
            deed(13, first, ME, Cast("Divination")),
        ]),
    }
}

/// One way to use an object: the object, and what is done with it in words.
type Use = (ObjectId, String);

struct Director {
    kind: TableKind,
    way: Way,
    /// The tested face is a land, which is played and not cast.
    is_land: bool,
    copies: Vec<ObjectId>,
    /// Permanents that had abilities of their own before the card came. Their use would
    /// say nothing about the card.
    busy: HashSet<ObjectId>,
    first_turn: u32,
    planned: VecDeque<Planned>,
    /// Foe's last planned spell is meant for the card.
    aims_at_the_card: bool,
    /// How the card came to the table, in words.
    arrived: Option<String>,
    /// What is left to do with a face that comes from its front on the battlefield.
    to_turn_over: bool,
    tried_mana: bool,
    has_more_loyalty: bool,
    shown_after: bool,
    uses: Vec<(u32, Use)>,
    modes_chosen: usize,
    repeats: usize,
    refused: Vec<GameAction>,
    bot: AiConfig,
    rng: StdRng,
}

impl Director {
    fn new(
        state: &GameState,
        kind: TableKind,
        way: Way,
        is_land: bool,
        copies: Vec<ObjectId>,
    ) -> Self {
        let busy = state
            .battlefield
            .iter()
            .copied()
            .filter(|id| !activated_ability_definitions(state, *id).is_empty())
            .collect();
        let seed = kind.seed();
        Self {
            kind,
            way,
            is_land,
            copies,
            busy,
            first_turn: state.turn_number,
            planned: planned(kind),
            aims_at_the_card: false,
            arrived: None,
            to_turn_over: matches!(way, Way::Transformed | Way::Flipped | Way::Prepared),
            tried_mana: false,
            has_more_loyalty: false,
            shown_after: false,
            uses: Vec::new(),
            modes_chosen: 0,
            repeats: 0,
            refused: Vec::new(),
            bot: create_config_for_players(AiDifficulty::Easy, Platform::Native, 2)
                .into_measurement(seed),
            rng: StdRng::seed_from_u64(seed),
        }
    }

    /// My third or fourth turn with the card, or Foe's last word at the hostile table.
    fn last_turn(&self) -> u32 {
        self.first_turn
            + match self.kind {
                TableKind::Willing | TableKind::Hostile => 6,
                TableKind::Rich => 4,
            }
    }

    /// Of my turns with the card, the first is 1.
    fn own_turn(&self, state: &GameState) -> u32 {
        let first_of_mine = self.first_turn + u32::from(self.kind == TableKind::Hostile);
        (state.turn_number.saturating_sub(first_of_mine)) / 2 + 1
    }

    fn is_my_last_turn(&self, state: &GameState) -> bool {
        state.turn_number + 1 >= self.last_turn()
    }

    /// Plays until the end and says how it ended.
    fn run(&mut self, state: &mut GameState, recorder: &mut Recorder) -> String {
        let seats = HashSet::from([ME, FOE]);
        for _ in 0..STEPS {
            if let WaitingFor::GameOver { winner } = &state.waiting_for {
                return match winner {
                    Some(ME) => "game over: I won".to_string(),
                    Some(_) => "game over: Foe won".to_string(),
                    None => "game over: a draw".to_string(),
                };
            }
            if state.turn_number > self.last_turn() || self.is_quiet(state, recorder) {
                return "end".to_string();
            }
            let Some((owner, actor)) = eligible_ai_decision(state, &seats) else {
                if settle_headless_contest(state, &seats, &mut self.rng) {
                    continue;
                }
                return format!(
                    "stuck: nobody can answer {}",
                    state.waiting_for.variant_name()
                );
            };
            let is_priority = matches!(state.waiting_for, WaitingFor::Priority { .. });
            if is_priority {
                self.refused
                    .retain(|action| *action != GameAction::PassPriority);
                match self.prepare(state, recorder) {
                    Ok(true) => continue,
                    Ok(false) => {}
                    Err(error) => return format!("stuck: {error}"),
                }
            }
            let action = if is_priority {
                Some(self.at_priority(state, owner, recorder))
            } else {
                self.answer(state, owner)
            };
            let Some(action) = action else {
                return format!("stuck: no answer to {}", state.waiting_for.variant_name());
            };
            if !is_priority {
                recorder.answer(state, owner, &action);
            }
            let applied =
                engine::game::engine::apply_interaction(state, actor, owner, action.clone());
            match applied {
                Ok(result) => {
                    recorder.result(state, &result);
                    self.refused.clear();
                }
                Err(error) => {
                    recorder.note(&format!("refused: {error}"));
                    if action == GameAction::PassPriority {
                        return format!("stuck: priority can't be passed: {error}");
                    }
                    self.refused.push(action);
                }
            }
        }
        format!(
            "stuck: no end after {STEPS} steps, at {}",
            state.waiting_for.variant_name()
        )
    }

    /// The card is gone and nothing has happened with it for two turns.
    fn is_quiet(&self, state: &GameState, recorder: &Recorder) -> bool {
        self.arrived.is_some()
            && state.turn_number >= recorder.last_seen() + 2
            && !self.copies.iter().any(|id| {
                state.objects.get(id).is_some_and(|card| {
                    matches!(
                        card.zone,
                        Zone::Battlefield | Zone::Stack | Zone::Command | Zone::Hand
                    )
                })
            })
    }

    /// What the check does itself, outside the rules of the game. `true` if it did something.
    fn prepare(&mut self, state: &mut GameState, recorder: &mut Recorder) -> Result<bool, String> {
        if !state.stack.is_empty() {
            return Ok(false);
        }
        if self.arrived.is_some() && !self.to_turn_over && !self.shown_after {
            self.shown_after = true;
            recorder.board(state, "after");
        }
        let is_my_main_phase = state.active_player == ME && state.phase == Phase::PreCombatMain;
        if !is_my_main_phase {
            return Ok(false);
        }
        let card = self.copies[0];
        let is_put = !matches!(self.way, Way::Cast(_) | Way::FromGraveyard);
        if is_put && self.arrived.is_none() {
            let result = move_to_battlefield(state, card, Entry::Full)?;
            recorder.note("put onto the battlefield by the check");
            recorder.result(state, &result);
            self.arrived = Some("put onto the battlefield".to_string());
            return Ok(true);
        }
        if self.to_turn_over && is_put {
            self.to_turn_over = false;
            self.turn_over(state, card, recorder)?;
            return Ok(true);
        }
        // The last loyalty ability of a planeswalker costs more than three turns give.
        let loyalty = state
            .objects
            .get(&card)
            .filter(|card| card.zone == Zone::Battlefield)
            .and_then(|card| card.loyalty(Reader::Outside));
        if loyalty.is_some()
            && !self.has_more_loyalty
            && self.kind == TableKind::Rich
            && self.own_turn(state) == 2
        {
            self.has_more_loyalty = true;
            let result = debug(
                state,
                DebugAction::ModifyCounters {
                    object_id: card,
                    counter_type: CounterType::Loyalty,
                    delta: 10,
                },
            )?;
            recorder.note("10 loyalty counters added by the check");
            recorder.result(state, &result);
            return Ok(true);
        }
        Ok(false)
    }

    fn turn_over(
        &mut self,
        state: &mut GameState,
        card: ObjectId,
        recorder: &mut Recorder,
    ) -> Result<(), String> {
        let result = match self.way {
            Way::Transformed => debug(
                state,
                DebugAction::SetFaceState {
                    object_id: card,
                    face_down: None,
                    transformed: Some(true),
                    flipped: None,
                },
            )?,
            Way::Flipped => {
                flip_permanent(state, card, &mut Vec::new()).map_err(|error| error.to_string())?;
                debug(state, DebugAction::RunStateBasedActions)?
            }
            Way::Prepared => debug(
                state,
                DebugAction::SetPrepared {
                    object_id: card,
                    prepared: true,
                },
            )?,
            Way::Cast(_) | Way::FromGraveyard | Way::Placed => return Ok(()),
        };
        recorder.note(match self.way {
            Way::Prepared => "prepared by the check",
            _ => "turned over by the check",
        });
        recorder.result(state, &result);
        Ok(())
    }

    /// What a player with priority does. Mostly nothing.
    fn at_priority(
        &mut self,
        state: &GameState,
        owner: PlayerId,
        recorder: &mut Recorder,
    ) -> GameAction {
        self.aims_at_the_card = false;
        let looks = match owner {
            ME => i_look(state),
            _ => self.has_planned(state, owner),
        };
        if !looks {
            return GameAction::PassPriority;
        }
        let options: Vec<GameAction> = AiDecisionContract::issue(state, owner)
            .candidates
            .into_iter()
            .map(|candidate| candidate.action)
            .collect();
        let deed = match owner {
            ME => self
                .with_the_card(state, &options, recorder)
                .or_else(|| self.do_planned(state, owner, &options)),
            _ => self.do_planned(state, owner, &options),
        };
        deed.unwrap_or(GameAction::PassPriority)
    }

    fn is_copy(&self, id: ObjectId) -> bool {
        self.copies.contains(&id)
    }

    fn zone_of(state: &GameState, id: ObjectId) -> Option<Zone> {
        state.objects.get(&id).map(|object| object.zone)
    }

    /// Plays the card, or uses something that it can do.
    fn with_the_card(
        &mut self,
        state: &GameState,
        options: &[GameAction],
        recorder: &mut Recorder,
    ) -> Option<GameAction> {
        let from_elsewhere = options
            .iter()
            .filter(|action| self.can_come(state, action))
            .min_by_key(|action| self.kind_of_play(action))
            .cloned();
        if let Some(action) = from_elsewhere {
            let id = action.source_object()?;
            let zone = Self::zone_of(state, id)?;
            let label = label(state, &action);
            if self.arrived.is_none() {
                self.arrived = Some(format!("{label} from {zone:?}"));
            }
            recorder.note(&format!("{label} from {zone:?}"));
            if matches!(action, GameAction::ActivateAbility { .. }) {
                recorder.use_of(label.clone());
            }
            self.uses.push((state.turn_number, (id, label)));
            return Some(action);
        }

        let next = options
            .iter()
            .filter(|action| self.is_worth_using(state, action))
            .min_by_key(|action| self.times_used(state, action))
            .cloned()
            .or_else(|| self.mana_of_the_card(state))?;
        let id = next.source_object()?;
        let label = label(state, &next);
        if self.is_copy(id) {
            recorder.note(&label);
            // Mana is counted when it comes.
            if !is_for_mana(state, &next) {
                recorder.use_of(label.clone());
            }
        } else {
            let name = state.objects.get(&id).map_or("", |object| &object.name);
            recorder.note(&format!("{name}: {label}"));
        }
        self.uses.push((state.turn_number, (id, label)));
        Some(next)
    }

    /// Whether this plays a copy that isn't on the battlefield yet, or uses it from there.
    fn can_come(&self, state: &GameState, action: &GameAction) -> bool {
        let Some(id) = action.source_object() else {
            return false;
        };
        let Some(number) = self.copies.iter().position(|copy| *copy == id) else {
            return false;
        };
        let Some(zone) = Self::zone_of(state, id) else {
            return false;
        };
        let is_cast = matches!(
            action,
            GameAction::CastSpell { .. } | GameAction::PlayLand { .. }
        );
        let is_in_turn = match self.kind {
            // The next copy waits until the last one is gone.
            TableKind::Willing | TableKind::Hostile => !self.copies[..number].iter().any(|id| {
                matches!(
                    Self::zone_of(state, *id),
                    Some(Zone::Hand | Zone::Stack | Zone::Battlefield)
                )
            }),
            // Another copy in the hand is there for what else the hand allows.
            TableKind::Rich => {
                self.own_turn(state) as usize > number
                    && (number == 0 || zone != Zone::Hand || !is_cast)
            }
        };
        zone != Zone::Battlefield
            && is_in_turn
            && matches!(action, GameAction::PlayLand { .. }) <= self.is_land
            && !self.has_used(state, action)
    }

    /// The plain way to play a card comes first.
    fn kind_of_play(&self, action: &GameAction) -> usize {
        match action {
            GameAction::PlayLand { .. } => 0,
            GameAction::CastSpell { .. } => 1,
            _ => 2,
        }
    }

    fn has_used(&self, state: &GameState, action: &GameAction) -> bool {
        let Some(id) = action.source_object() else {
            return true;
        };
        let used = (id, label(state, action));
        self.uses
            .iter()
            .any(|(turn, known)| *turn == state.turn_number && *known == used)
    }

    fn times_used(&self, state: &GameState, action: &GameAction) -> usize {
        let Some(id) = action.source_object() else {
            return usize::MAX;
        };
        let used = (id, label(state, action));
        self.uses.iter().filter(|(_, known)| *known == used).count()
    }

    /// Whether to use this ability of a permanent now: each of the card's own once a turn,
    /// and a few that others have from it.
    fn is_worth_using(&self, state: &GameState, action: &GameAction) -> bool {
        let Some(id) = action.source_object() else {
            return false;
        };
        if Self::zone_of(state, id) != Some(Zone::Battlefield) || self.has_used(state, action) {
            return false;
        }
        if !self.is_copy(id) {
            let borrowed = self
                .uses
                .iter()
                .filter(|(turn, (id, _))| *turn == state.turn_number && !self.is_copy(*id))
                .count();
            return matches!(action, GameAction::ActivateAbility { .. })
                && !self.busy.contains(&id)
                && borrowed < BORROWED_PER_TURN;
        }
        let Some(ability) = ability_of(state, action) else {
            return true;
        };
        // In every other turn a creature attacks instead of tapping for an ability.
        let is_creature = state.objects.get(&id).is_some_and(|permanent| {
            permanent
                .card_types
                .core_types
                .contains(&CoreType::Creature)
        });
        let saves_itself_for_combat = is_creature
            && self.own_turn(state).is_multiple_of(2)
            && state.phase == Phase::PreCombatMain
            && costs(&ability, &is_tap);
        // An ability that uses the card up ends the test of all the others.
        let is_too_early = costs(&ability, &uses_itself_up) && !self.is_my_last_turn(state);
        !saves_itself_for_combat && !is_too_early
    }

    /// Mana abilities aren't on the engine's list of plays, only on that of each permanent.
    fn mana_of_the_card(&mut self, state: &GameState) -> Option<GameAction> {
        let card = self.copies[0];
        let is_there = Self::zone_of(state, card) == Some(Zone::Battlefield)
            && activated_ability_definitions(state, card)
                .iter()
                .any(|(_, ability)| is_mana_ability(ability));
        if self.tried_mana || !is_there || state.phase != Phase::PreCombatMain {
            return None;
        }
        let (_, _, mut by_object) = legal_actions_full(state);
        let action = by_object
            .remove(&card)?
            .into_iter()
            .filter(|action| is_for_mana(state, action))
            .min_by(|a, b| a.cmp_stable(b))?;
        self.tried_mana = true;
        Some(action)
    }

    fn has_planned(&self, state: &GameState, player: PlayerId) -> bool {
        state.active_player == player
            && state.stack.is_empty()
            && self
                .planned
                .iter()
                .any(|planned| planned.is_due(state, player))
    }

    /// The next of the table's own plays that can be made.
    fn do_planned(
        &mut self,
        state: &GameState,
        player: PlayerId,
        options: &[GameAction],
    ) -> Option<GameAction> {
        while self.has_planned(state, player) {
            let index = self
                .planned
                .iter()
                .position(|planned| planned.is_due(state, player))?;
            let planned = self.planned.remove(index)?;
            let is_of = |action: &GameAction, name: &str| {
                action.source_object().is_some_and(|id| {
                    !self.is_copy(id)
                        && state
                            .objects
                            .get(&id)
                            .is_some_and(|object| object.name == name)
                })
            };
            let found = options.iter().find(|action| match (&planned.deed, action) {
                (Deed::Land, GameAction::PlayLand { object_id, .. }) => !self.is_copy(*object_id),
                (Deed::Cast(name), GameAction::CastSpell { .. })
                | (Deed::Activate(name), GameAction::ActivateAbility { .. }) => is_of(action, name),
                (Deed::CastAtTheCard(name), GameAction::CastSpell { .. }) => {
                    is_of(action, name) && self.can_be_hit_by(state, name)
                }
                _ => false,
            });
            if let Some(action) = found {
                self.aims_at_the_card = matches!(planned.deed, Deed::CastAtTheCard(_));
                return Some(action.clone());
            }
        }
        None
    }

    fn can_be_hit_by(&self, state: &GameState, spell: &str) -> bool {
        self.copies.iter().any(|id| {
            state.objects.get(id).is_some_and(|card| {
                card.zone == Zone::Battlefield
                    && (spell != FOES_DAMAGE
                        || card.card_types.core_types.contains(&CoreType::Creature))
            })
        })
    }

    /// The best of the answers that the table wants.
    fn answer(&mut self, state: &GameState, owner: PlayerId) -> Option<GameAction> {
        let mut answers: Vec<(i64, GameAction)> = AiDecisionContract::issue(state, owner)
            .candidates
            .into_iter()
            .map(|candidate| candidate.action)
            .filter(|action| !self.refused.contains(action))
            .map(|action| (self.reluctance(state, owner, &action), action))
            .collect();
        let least = answers.iter().map(|(reluctance, _)| *reluctance).min()?;
        answers.retain(|(reluctance, _)| *reluctance == least);
        let answers: Vec<GameAction> = answers.into_iter().map(|(_, action)| action).collect();
        let chosen = match answers.as_slice() {
            [only] => only.clone(),
            _ => self.judge(state, owner, &answers),
        };
        match (&state.waiting_for, &chosen) {
            (WaitingFor::RepeatDecision { .. }, _) => self.repeats += 1,
            (_, GameAction::SelectModes { .. }) => self.modes_chosen += 1,
            _ => {}
        }
        Some(chosen)
    }

    /// What the bot likes best among answers that the table has no opinion about.
    fn judge(&self, state: &GameState, owner: PlayerId, answers: &[GameAction]) -> GameAction {
        let is_only_an_order = matches!(
            state.waiting_for,
            WaitingFor::OrderTriggers { .. }
                | WaitingFor::DigBottomOrder { .. }
                | WaitingFor::RevealUntilBottomOrder { .. }
                | WaitingFor::RippleBottomOrder { .. }
                | WaitingFor::ReplacementDecisionOrder { .. }
        );
        if is_only_an_order {
            return answers[0].clone();
        }
        score_candidates(state, owner, &self.bot)
            .into_iter()
            .filter(|(action, score)| !score.is_nan() && answers.contains(action))
            .reduce(|best, next| {
                let is_better = next
                    .1
                    .total_cmp(&best.1)
                    .then_with(|| best.0.cmp_stable(&next.0))
                    .is_gt();
                if is_better {
                    next
                } else {
                    best
                }
            })
            .map_or_else(|| answers[0].clone(), |(action, _)| action)
    }

    /// Whether a player pays for something that needn't be paid for. At the hostile table
    /// I don't and Foe does, elsewhere it's the other way round.
    fn pays(&self, player: PlayerId) -> bool {
        (player == ME) != (self.kind == TableKind::Hostile)
    }

    /// Whether a player lets an effect happen that is up to them.
    fn agrees(&self, state: &GameState, player: PlayerId) -> bool {
        match (&state.waiting_for, player) {
            (WaitingFor::RepeatDecision { .. }, _) => self.repeats < REPEATS,
            (_, ME) => true,
            _ => self.kind == TableKind::Hostile,
        }
    }

    /// The number that the table would like best, of a free choice.
    fn number(&self) -> i64 {
        match self.kind {
            TableKind::Willing => i64::from(u32::MAX),
            TableKind::Hostile => 3,
            TableKind::Rich => 1,
        }
    }

    /// The bigger, the less the table wants this answer. The bot decides between equals.
    fn reluctance(&self, state: &GameState, owner: PlayerId, action: &GameAction) -> i64 {
        let unless = |wanted: bool| i64::from(!wanted);
        let size = |count: usize| i64::try_from(count).unwrap_or(i64::MAX);
        match action {
            GameAction::CancelCast
            | GameAction::BackToManaPayment
            | GameAction::DecideOptionalEffectAndRemember { .. }
            | GameAction::ChooseReplacementAndRemember { .. } => LAST_RESORT,

            GameAction::DecideOptionalEffect { accept } => {
                unless(*accept == self.agrees(state, owner))
            }
            GameAction::DecideOptionalCost { index } => match &state.waiting_for {
                WaitingFor::OptionalCostChoice {
                    cost: AdditionalCost::Choice(_) | AdditionalCost::Required(_),
                    ..
                } => 0,
                WaitingFor::OptionalCostChoice { times_kicked, .. } => {
                    unless((*index == 0) == (self.pays(owner) && *times_kicked < 3))
                }
                _ => unless((*index == 0) == self.pays(owner)),
            },
            GameAction::PayUnlessCost { pay } => unless(*pay == self.pays(owner)),
            GameAction::ChooseResolutionOptionalPaymentBranch { choice } => {
                let pays = matches!(choice, ResolutionOptionalPaymentChoice::Pay { .. });
                unless(pays == self.pays(owner))
            }
            GameAction::RespondToSpliceOffer { card } => unless(card.is_some() == self.pays(owner)),
            GameAction::ChooseExert { exert } => unless(*exert == self.pays(owner)),
            GameAction::ChooseEnlist { target } => unless(target.is_some() == self.pays(owner)),
            GameAction::PayCombatTax { accept } => unless(*accept),
            GameAction::ChooseUntap { untap, .. } => unless(*untap),
            GameAction::DiscoverChoice { choice }
            | GameAction::CascadeChoice { choice }
            | GameAction::RippleChoice { choice }
            | GameAction::GraveyardPaidCastChoice { choice } => {
                unless(matches!(choice, CastChoice::Cast))
            }
            GameAction::FreeCastWindowChoice { selection } => unless(selection.is_some()),
            GameAction::CipherEncode { creature } => unless(creature.is_some()),
            GameAction::ChoosePair { partner } => unless(partner.is_some()),
            GameAction::HarmonizeTap { creature_id } => unless(creature_id.is_some()),
            GameAction::LearnDecision { choice } => {
                unless(matches!(choice, LearnOption::Rummage { .. }))
            }

            GameAction::ChooseTarget { target } => match target {
                Some(TargetRef::Object(id)) if self.aims_at_the_card => unless(self.is_copy(*id)),
                Some(_) => unless(!self.aims_at_the_card),
                None => UNWANTED,
            },
            GameAction::SelectTargets { targets } => -size(targets.len()),

            GameAction::ChooseX { value } => (i64::from(*value) - self.number()).abs(),
            GameAction::SubmitPayAmount { amount } => {
                let is_life = matches!(
                    state.waiting_for,
                    WaitingFor::PayAmountChoice {
                        resource: PayableResource::Life,
                        ..
                    }
                );
                let most = if is_life { MOST_LIFE } else { i64::MAX };
                (i64::from(*amount) - self.number().min(most)).abs()
            }
            GameAction::SelectModes { indices } => self.reluctance_for_modes(state, indices),
            GameAction::SelectCards { cards } => self.reluctance_for_cards(state, cards),
            GameAction::ChooseOption { choice } => self.reluctance_for_option(state, choice),

            GameAction::ChooseAdventureFace { creature } => {
                unless(*creature == (self.way == Way::Cast(Half::Front)))
            }
            GameAction::ChooseModalFace { back_face } => {
                unless(*back_face == (self.way == Way::Cast(Half::Back)))
            }
            GameAction::ChooseAlternativeCast { choice } => unless(
                matches!(choice, AlternativeCastDecision::Alternative)
                    == (self.kind == TableKind::Rich),
            ),
            GameAction::ChooseCastingVariant { index } => match self.kind {
                TableKind::Willing | TableKind::Hostile => size(*index),
                TableKind::Rich => -size(*index),
            },
            GameAction::ChooseReplacement { index } => match &state.waiting_for {
                WaitingFor::ReplacementChoice {
                    kind: ReplacementChoiceKind::OptionalBranch,
                    ..
                } => unless((*index == 0) == self.pays(owner)),
                _ => size(*index),
            },

            GameAction::DeclareAttackers { attacks, .. } => {
                self.reluctance_to_attack(state, owner, attacks)
            }
            GameAction::DeclareBlockers { assignments } => {
                self.reluctance_to_block(state, owner, assignments)
            }
            GameAction::CrewVehicle { creature_ids, .. }
            | GameAction::SaddleMount { creature_ids, .. } => {
                let taps_the_card = creature_ids.iter().any(|id| self.is_copy(*id));
                size(creature_ids.len()) + if taps_the_card { UNWANTED } else { 0 }
            }
            // The engine takes the mana itself where it can.
            GameAction::PassPriority => 0,
            _ if matches!(state.waiting_for, WaitingFor::ManaPayment { .. }) => 1,
            _ => 0,
        }
    }

    /// Each table begins with another mode, and goes on to the next at every choice. The
    /// willing one takes as many as it can.
    fn reluctance_for_modes(&self, state: &GameState, indices: &[usize]) -> i64 {
        let count = match &state.waiting_for {
            WaitingFor::ModeChoice { modal, .. } | WaitingFor::AbilityModeChoice { modal, .. } => {
                modal.mode_count.max(1)
            }
            _ => 1,
        };
        let Some(first) = indices.first() else {
            return LAST_RESORT / 2;
        };
        let wanted = (self.kind as usize + self.modes_chosen) % count;
        let distance = (first + count - wanted) % count;
        let number = match self.kind {
            TableKind::Willing => count.saturating_sub(indices.len()),
            TableKind::Hostile | TableKind::Rich => indices.len(),
        };
        i64::try_from(number * count + distance).unwrap_or(LAST_RESORT)
    }

    /// As many cards as possible, but not the tested one where something is given up.
    fn reluctance_for_cards(&self, state: &GameState, cards: &[ObjectId]) -> i64 {
        let gives_up = matches!(
            state.waiting_for,
            WaitingFor::PayCost { .. }
                | WaitingFor::DiscardChoice { .. }
                | WaitingFor::DiscardToHandSize { .. }
                | WaitingFor::ConniveDiscard { .. }
                | WaitingFor::WardDiscardChoice { .. }
                | WaitingFor::WardSacrificeChoice { .. }
                | WaitingFor::EffectZoneChoice { .. }
                | WaitingFor::BlightChoice { .. }
        );
        let is_free = matches!(
            state.waiting_for,
            WaitingFor::ScryChoice { .. } | WaitingFor::SurveilChoice { .. }
        );
        let is_paid_in_part = matches!(
            state.waiting_for,
            WaitingFor::PayCost {
                kind: PayCostKind::TapCreatures { .. },
                ..
            }
        );
        let has_the_card = cards.iter().any(|id| self.is_copy(*id));
        let number = i64::try_from(cards.len()).unwrap_or(i64::MAX);
        let for_number = if is_free {
            0
        } else if is_paid_in_part {
            number
        } else {
            -number
        };
        for_number
            + if gives_up && has_the_card {
                UNWANTED
            } else {
                0
            }
    }

    fn reluctance_for_option(&self, state: &GameState, choice: &str) -> i64 {
        let WaitingFor::NamedChoice { choice_type, .. } = &state.waiting_for else {
            return 0;
        };
        let count = |is_so: &dyn Fn(&engine::game::GameObject) -> bool| {
            let number = state
                .battlefield
                .iter()
                .filter(|id| !self.is_copy(**id))
                .filter_map(|id| state.objects.get(id))
                .filter(|permanent| is_so(permanent))
                .count();
            -i64::try_from(number).unwrap_or(0)
        };
        match choice_type {
            // The type that most of my other creatures have.
            ChoiceType::CreatureType { .. } => count(&|permanent| {
                permanent.controller == ME
                    && permanent.card_types.subtypes.iter().any(|t| t == choice)
            }),
            // Something that Foe has.
            ChoiceType::CardName { .. } => count(&|permanent| {
                permanent.controller == FOE
                    && permanent.name == choice
                    && !permanent.card_types.core_types.contains(&CoreType::Land)
            }),
            ChoiceType::NumberRange { .. } => choice
                .parse()
                .map_or(0, |number: i64| (number - self.number()).abs()),
            _ => 0,
        }
    }

    /// The card, or the creature that it is attached to.
    fn is_carrier(&self, state: &GameState, id: ObjectId) -> bool {
        self.is_copy(id)
            || self.copies.iter().any(|copy| {
                state
                    .objects
                    .get(copy)
                    .and_then(|card| card.attached_to)
                    .and_then(|host| host.as_object())
                    == Some(id)
            })
    }

    fn reluctance_to_attack(
        &self,
        state: &GameState,
        owner: PlayerId,
        attacks: &[(ObjectId, AttackTarget)],
    ) -> i64 {
        let number = i64::try_from(attacks.len()).unwrap_or(UNWANTED);
        let hits_the_card = attacks.iter().any(|(_, target)| match target {
            AttackTarget::Planeswalker(id) | AttackTarget::Battle(id) => self.is_copy(*id),
            AttackTarget::Player(_) => false,
        });
        let hits_others = !hits_the_card
            && attacks
                .iter()
                .any(|(_, target)| !matches!(target, AttackTarget::Player(_)));
        let aim = if hits_the_card {
            0
        } else if hits_others {
            2
        } else {
            1
        };
        let has_the_card = attacks.iter().any(|(id, _)| self.is_carrier(state, *id));
        let forces = match (owner, self.kind) {
            // One that the card can block.
            (FOE, TableKind::Hostile) => {
                let is_evasive = attacks.iter().any(|(id, _)| {
                    state
                        .objects
                        .get(id)
                        .is_some_and(|attacker| attacker.has_keyword(&Keyword::Flying))
                });
                (number - 1).abs() * 2 + i64::from(is_evasive)
            }
            (FOE, _) => number,
            // Everybody.
            (_, TableKind::Rich) => 100 - number,
            // The card alone; without it one other, once the card has been there for a turn.
            _ if has_the_card => number,
            _ if self.own_turn(state) > 1 && self.kind == TableKind::Willing => {
                100 + (number - 1).abs()
            }
            _ => 100 + number,
        };
        forces * 10 + aim
    }

    fn reluctance_to_block(
        &self,
        state: &GameState,
        owner: PlayerId,
        assignments: &[(ObjectId, ObjectId)],
    ) -> i64 {
        let number = i64::try_from(assignments.len()).unwrap_or(UNWANTED);
        let has_the_card = assignments.iter().any(|(blocker, attacker)| match owner {
            ME => self.is_copy(*blocker),
            _ => self.is_carrier(state, *attacker),
        });
        match self.kind {
            TableKind::Hostile if has_the_card => number,
            _ => 100 + number,
        }
    }
}

impl Planned {
    fn is_due(&self, state: &GameState, player: PlayerId) -> bool {
        self.turn == state.turn_number && self.phase == state.phase && self.player == player
    }
}

/// When I look for something to do: in each step of my turn with an empty stack, in
/// answer to what Foe does, and while Foe attacks or ends the turn.
fn i_look(state: &GameState) -> bool {
    match state.stack.last() {
        Some(top) => top.controller == FOE,
        None => match state.phase {
            Phase::DeclareAttackers | Phase::DeclareBlockers | Phase::End => true,
            Phase::Upkeep | Phase::PreCombatMain | Phase::PostCombatMain => {
                state.active_player == ME
            }
            Phase::Untap
            | Phase::Draw
            | Phase::BeginCombat
            | Phase::CombatDamage
            | Phase::EndCombat
            | Phase::Cleanup => false,
        },
    }
}

fn ability_of(state: &GameState, action: &GameAction) -> Option<AbilityDefinition> {
    let GameAction::ActivateAbility {
        source_id,
        ability_index,
        ..
    } = action
    else {
        return None;
    };
    activated_ability_definitions(state, *source_id)
        .into_iter()
        .find(|(index, _)| index == ability_index)
        .map(|(_, ability)| ability)
}

fn is_for_mana(state: &GameState, action: &GameAction) -> bool {
    match action {
        GameAction::TapLandForMana { .. } | GameAction::ActivateManaSource { .. } => true,
        _ => ability_of(state, action).is_some_and(|ability| is_mana_ability(&ability)),
    }
}

/// What a use is called in the log: an ability by its text, everything else by its kind.
fn label(state: &GameState, action: &GameAction) -> String {
    match action {
        GameAction::CastSpell { .. } => "cast".to_string(),
        GameAction::PlayLand { .. } => "played".to_string(),
        GameAction::ActivateAbility { ability_index, .. } => ability_of(state, action)
            .and_then(|ability| ability.description)
            .unwrap_or_else(|| format!("ability {}", ability_index + 1)),
        _ => action.variant_name().to_string(),
    }
}

/// Whether a part of the ability's cost is of that kind.
fn costs(ability: &AbilityDefinition, is_so: &dyn Fn(&AbilityCost) -> bool) -> bool {
    fn part(cost: &AbilityCost, is_so: &dyn Fn(&AbilityCost) -> bool) -> bool {
        match cost {
            AbilityCost::Composite { costs } => costs.iter().any(|cost| part(cost, is_so)),
            single => is_so(single),
        }
    }
    ability.cost.as_ref().is_some_and(|cost| part(cost, is_so))
}

fn is_tap(cost: &AbilityCost) -> bool {
    matches!(cost, AbilityCost::Tap)
}

fn uses_itself_up(cost: &AbilityCost) -> bool {
    match cost {
        AbilityCost::Sacrifice(sacrifice) => sacrifice.target == TargetFilter::SelfRef,
        AbilityCost::Exile { filter, .. } | AbilityCost::ReturnToHand { filter, .. } => {
            *filter == Some(TargetFilter::SelfRef)
        }
        _ => false,
    }
}
