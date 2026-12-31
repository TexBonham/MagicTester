//! Plays a card at a table: who does what, and how each question is answered.
//!
//! The engine lists every legal answer to a question. The table says which of them it
//! wants, and among these the bot takes the one that it thinks best.

use std::collections::{HashMap, HashSet, VecDeque};

use engine::ai_support::{legal_actions_full, AiDecisionContract};
use engine::game::casting::activated_ability_definitions;
use engine::game::day_night::resolve_set_day_night;
use engine::game::flip::flip_permanent;
use engine::game::game_object::GameObject;
use engine::game::mana_abilities::is_mana_ability;
use engine::game::object_reads::Reader;
use engine::types::ability::{
    AbilityCost, AbilityDefinition, AdditionalCost, ChoiceType, QuantityExpr, TargetFilter,
    TargetRef,
};
use engine::types::actions::{
    AlternativeCastDecision, CastChoice, DebugAction, GameAction, LearnOption,
    ResolutionOptionalPaymentChoice,
};
use engine::types::attack_target::AttackTarget;
use engine::types::card_type::CoreType;
use engine::types::counter::CounterType;
use engine::types::events::GameEvent;
use engine::types::game_state::{
    ActionResult, GameState, PayCostKind, PayableResource, ReplacementChoiceKind, WaitingFor,
};
use engine::types::game_state_kinds::DayNight;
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

use super::record::{name_of_ability, or_face_down, Recorder};
use super::table::{
    debug, host_of, move_to_battlefield, put_attached, Entry, Half, Seated, TableKind, Way, FOE,
    FOES_DAMAGE, FOES_REMOVAL, ME,
};
use super::Game;

/// A game has about 300 steps. One that needs more than this goes in circles.
pub(super) const STEPS: usize = 2000;

/// How often an ability that isn't the card's own, but came from it, is used in a turn.
const BORROWED_PER_TURN: usize = 2;

/// How many others attack beside the card at the rich table.
const COMPANIONS: usize = 3;

/// How often "do it again" is answered with yes.
const REPEATS: usize = 2;

/// How often a turn hears yes to the same "you may". Two cards that bring each other back
/// would never come to an end.
const SAME_YESES: usize = 6;

/// The most life that is paid when the amount is free to choose.
const MOST_LIFE: i64 = 5;

/// A creature that the card can't block. More than any power.
const NO_MATCH: i64 = 1_000;

/// How little the table wants an answer. The least reluctant one is taken, and the bot
/// decides between equals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Reluctance {
    /// What the table asks for, by its distance from the best answer: whatever the
    /// distance, better than what follows.
    Fine(i64),
    /// Only where there is nothing else: no target, or the tested card itself given up.
    Unwanted(i64),
    /// Takes back the question itself, or has a lasting effect.
    LastResort,
}

pub(super) fn play(seated: Seated, kind: TableKind, steps: usize) -> Game {
    let mut state = seated.state;
    let mut director = Director::new(&state, kind, seated.way, seated.is_land, seated.copies);
    let mut recorder = Recorder::new(&state, &director.copies, director.last_turn());
    let stop = director.run(&mut state, &mut recorder, steps);
    recorder.board(&state, "end");
    let zone_at_end = match state.objects.get(&director.copies[0]) {
        Some(card) => format!("{:?}", card.zone),
        None => "nowhere".to_string(),
    };
    let written = recorder.finish();
    Game {
        cast: director.arrived.is_some(),
        how: director
            .arrived
            .or(director.used_from_elsewhere)
            .unwrap_or_else(|| "never".to_string()),
        stop,
        zone_at_end,
        abilities_used: written.abilities_used,
        triggers_fired: written.triggers_fired,
        refused: written.refused,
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
    Cast(&'static str, Aim),
    Activate(&'static str, Aim),
}

/// What a planned spell is aimed at. The engine and the bot would try out every target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Aim {
    /// It has no target.
    Nothing,
    Player(PlayerId),
    /// A permanent of that player with that name.
    At(PlayerId, &'static str),
    /// The tested card. Not cast while there is none on the battlefield.
    TheCard,
    /// The tested card if it is a creature of mine, and else my creature with that name.
    TheCardOr(&'static str),
}

fn planned(kind: TableKind) -> VecDeque<Planned> {
    use Deed::{Activate, Cast, Land};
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
            deed(11, first, ME, Cast("Coral Merfolk", Aim::Nothing)),
            deed(
                11,
                first,
                ME,
                Cast("Have a Bite", Aim::At(ME, "Centaur Courser")),
            ),
            deed(11, first, ME, Cast("Shock", Aim::At(FOE, "Walking Corpse"))),
            deed(13, first, ME, Cast("Divination", Aim::Nothing)),
        ]),
        TableKind::Hostile => VecDeque::from([
            deed(8, first, FOE, Cast("Hill Giant", Aim::Nothing)),
            deed(8, first, FOE, Cast("Shock", Aim::Player(ME))),
            deed(8, first, FOE, Activate("Rod of Ruin", Aim::Player(ME))),
            deed(10, first, FOE, Cast("Coral Merfolk", Aim::Nothing)),
            deed(10, first, FOE, Cast("Shock", Aim::At(ME, "Wind Drake"))),
            deed(11, first, ME, Land),
            deed(11, Phase::End, FOE, Cast("Inspiration", Aim::Player(FOE))),
            deed(12, second, FOE, Cast(FOES_DAMAGE, Aim::TheCard)),
            deed(12, second, FOE, Cast(FOES_REMOVAL, Aim::TheCard)),
            deed(13, first, ME, Cast("Coral Merfolk", Aim::Nothing)),
            deed(14, second, FOE, Cast(FOES_REMOVAL, Aim::TheCard)),
        ]),
        // A card is discarded, a counter comes, I gain life, the card is targeted, tokens
        // enter; and a creature of every type is cast, enters and dies.
        TableKind::Rich => VecDeque::from([
            deed(9, first, ME, Activate("Barren Moor", Aim::Nothing)),
            deed(
                9,
                first,
                ME,
                Cast("Have a Bite", Aim::TheCardOr("Elvish Warrior")),
            ),
            deed(9, first, ME, Cast("Raise the Alarm", Aim::Nothing)),
            deed(10, first, FOE, Cast("Coral Merfolk", Aim::Nothing)),
            deed(10, first, FOE, Cast("Shock", Aim::At(ME, "Goblin Piker"))),
            deed(11, first, ME, Land),
            deed(10, Phase::End, ME, Cast("Inspiration", Aim::Player(ME))),
            deed(11, first, ME, Cast("Woodland Changeling", Aim::Nothing)),
            deed(11, first, ME, Cast("Shock", Aim::At(FOE, "Goblin Piker"))),
            deed(
                12,
                first,
                FOE,
                Cast("Shock", Aim::At(ME, "Woodland Changeling")),
            ),
            deed(
                13,
                first,
                ME,
                Cast("Holy Strength", Aim::At(ME, "Elvish Warrior")),
            ),
            deed(13, first, ME, Cast("Sky Skiff", Aim::Nothing)),
        ]),
    }
}

/// One way to use an object: the object, and what is done with it in words.
type Use = (ObjectId, String);

/// Something that I picked from the engine's list, until it went through or was taken back.
struct Attempt {
    source: ObjectId,
    /// What it's called in the log and, if not on the battlefield, from which zone.
    label: String,
    from: Zone,
    proof: Proof,
    /// The ability of the card that is used if it goes through.
    ability: Option<String>,
    /// The engine's last objection.
    problem: Option<String>,
}

/// How an attempt shows that it went through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Proof {
    /// The spell is cast, or the land played.
    Played,
    /// The ability is activated. Of what isn't one, like suspending a card or turning it
    /// face up, the engine says nothing: it's done when nobody asks any more.
    Used,
}

impl Proof {
    fn of(action: &GameAction) -> Self {
        match action {
            GameAction::CastSpell { .. } | GameAction::PlayLand { .. } => Self::Played,
            _ => Self::Used,
        }
    }
}

impl Attempt {
    fn is_through(&self, state: &GameState, result: &ActionResult) -> bool {
        let is_told = result.events.iter().any(|event| match (self.proof, event) {
            (Proof::Played, GameEvent::SpellCast { object_id, .. })
            | (Proof::Played, GameEvent::LandPlayed { object_id, .. }) => *object_id == self.source,
            (Proof::Used, GameEvent::AbilityActivated { source_id, .. }) => {
                *source_id == self.source
            }
            _ => false,
        });
        let is_done = is_priority(state) && result.disposition.is_applied();
        is_told || self.proof == Proof::Used && is_done
    }

    fn in_words(&self) -> String {
        match self.from {
            Zone::Battlefield => self.label.clone(),
            from => format!("{} from {from:?}", self.label),
        }
    }
}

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
    /// What the planned spell that is being cast is aimed at.
    aim: Aim,
    /// What I'm at the moment trying to do with the card, or with what I have from it.
    attempt: Option<Attempt>,
    /// How the card came to the table, in words.
    arrived: Option<String>,
    /// What the card did without coming to the table, like being cycled.
    used_from_elsewhere: Option<String>,
    /// What is left to do with a face that comes from its front on the battlefield.
    to_turn_over: bool,
    tried_mana: bool,
    /// What the card has offered in my main phases. The rest needs another moment.
    offered_in_main_phase: HashSet<String>,
    has_more_loyalty: bool,
    shown_after: bool,
    uses: Vec<(u32, Use)>,
    /// How many of the table's plays were still to come when I last played a copy.
    planned_at_last_play: usize,
    modes_chosen: usize,
    repeats: usize,
    /// How often a turn heard yes to the same question.
    yeses: HashMap<(u32, String), usize>,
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
            aim: Aim::Nothing,
            attempt: None,
            arrived: None,
            used_from_elsewhere: None,
            to_turn_over: matches!(way, Way::Transformed | Way::Flipped | Way::Prepared),
            tried_mana: false,
            offered_in_main_phase: HashSet::new(),
            has_more_loyalty: false,
            shown_after: false,
            uses: Vec::new(),
            planned_at_last_play: usize::MAX,
            modes_chosen: 0,
            repeats: 0,
            yeses: HashMap::new(),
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
    fn run(&mut self, state: &mut GameState, recorder: &mut Recorder, steps: usize) -> String {
        let seats = HashSet::from([ME, FOE]);
        for _ in 0..steps {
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
            let is_priority = is_priority(state);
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
                self.answer(state, owner, recorder)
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
                    self.follow(state, &action, &result, recorder);
                }
                Err(error) => {
                    recorder.note(state, &format!("refused: {error}"));
                    if let Some(attempt) = &mut self.attempt {
                        attempt.problem = Some(error.to_string());
                    }
                    if is_priority {
                        self.give_up(recorder);
                    }
                    if action == GameAction::PassPriority {
                        return format!("stuck: priority can't be passed: {error}");
                    }
                    self.refused.push(action);
                }
            }
        }
        format!(
            "stuck: no end after {steps} steps, at {}",
            state.waiting_for.variant_name()
        )
    }

    /// Whether the card came to the table, or did what it can do without that.
    fn was_there(&self) -> bool {
        self.arrived.is_some() || self.used_from_elsewhere.is_some()
    }

    /// Notes when the card has come to the table, and what became of my last attempt. What
    /// the engine only offered isn't a cast or a use yet.
    fn follow(
        &mut self,
        state: &GameState,
        action: &GameAction,
        result: &ActionResult,
        recorder: &mut Recorder,
    ) {
        for event in &result.events {
            let (id, how) = match event {
                GameEvent::SpellCast { object_id, .. } => (object_id, "cast"),
                GameEvent::LandPlayed { object_id, .. } => (object_id, "played"),
                GameEvent::ZoneChanged {
                    object_id,
                    to: Zone::Battlefield,
                    ..
                } => (object_id, "put onto the battlefield"),
                _ => continue,
            };
            if self.arrived.is_some() || !self.is_copy(*id) {
                continue;
            }
            let tried = self.attempt.as_ref().filter(|a| a.source == *id);
            let cast_from = state.objects.get(id).and_then(|card| card.cast_from_zone);
            self.arrived = Some(match (tried, cast_from, how) {
                (Some(attempt), _, _) => attempt.in_words(),
                (None, Some(from), "cast") => format!("{how} from {from:?}"),
                _ => how.to_string(),
            });
        }

        let is_taken_back = *action == GameAction::CancelCast;
        let is_through = |attempt: &mut Attempt| attempt.is_through(state, result);
        if is_taken_back {
            self.give_up(recorder);
        } else if let Some(attempt) = self.attempt.take_if(is_through) {
            let is_elsewhere = attempt.from != Zone::Battlefield;
            if is_elsewhere && attempt.ability.is_some() {
                self.used_from_elsewhere = Some(attempt.in_words());
            }
            if let Some(ability) = attempt.ability {
                recorder.use_of(ability);
            }
        } else if is_priority(state) {
            self.give_up(recorder);
        }
    }

    /// The engine had offered it, and then it didn't go through.
    fn give_up(&mut self, recorder: &mut Recorder) {
        if let Some(attempt) = self.attempt.take() {
            let problem = attempt.problem.as_deref().unwrap_or("taken back");
            recorder.refused(format!("{}: {problem}", attempt.in_words()));
        }
    }

    /// The card is gone and nothing has happened with it, also not in my next turn.
    fn is_quiet(&self, state: &GameState, recorder: &Recorder) -> bool {
        self.was_there()
            && state.turn_number >= recorder.last_seen() + 3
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
        if self.was_there() && !self.to_turn_over && !self.shown_after {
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
            // By day a nightbound face wouldn't stay.
            let is_of_the_night = state.objects.get(&card).is_some_and(|card| {
                let mut keywords = card.keywords.iter();
                keywords.any(|k| matches!(k, Keyword::Daybound | Keyword::Nightbound))
            });
            if is_of_the_night {
                resolve_set_day_night(state, DayNight::Night, &mut Vec::new());
                recorder.note(state, "it's night, by the check");
            }
            let result = match host_of(state, card) {
                Some(host) => put_attached(state, card, host)?,
                None => move_to_battlefield(state, card, Entry::Full)?,
            };
            recorder.note(state, "put onto the battlefield by the check");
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
            recorder.note(state, "10 loyalty counters added by the check");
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
        recorder.note(
            state,
            match self.way {
                Way::Prepared => "prepared by the check",
                _ => "turned over by the check",
            },
        );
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
        self.aim = Aim::Nothing;
        let looks = match owner {
            ME => i_look(state) && (self.has_planned(state, owner) || self.may_do_something(state)),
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
            .filter(|action| self.can_come(state, action, options))
            .min_by_key(|action| self.kind_of_play(action))
            .cloned();
        if let Some(action) = from_elsewhere {
            let id = action.source_object()?;
            let from = Self::zone_of(state, id)?;
            let label = label(state, &action);
            let attempt = Attempt {
                source: id,
                label: label.clone(),
                from,
                proof: Proof::of(&action),
                ability: (!is_plain_play(&action)).then(|| label.clone()),
                problem: None,
            };
            recorder.note(state, &attempt.in_words());
            self.attempt = Some(attempt);
            self.uses.push((state.turn_number, (id, label)));
            self.planned_at_last_play = self.planned.len();
            return Some(action);
        }

        let mana = self.mana_of_the_card(state);
        let abilities: Vec<&GameAction> = mana
            .iter()
            .chain(options)
            .filter(|action| self.is_usable(state, action))
            .collect();
        if is_my_main_phase(state) {
            let offered = abilities.iter().map(|action| label(state, action));
            self.offered_in_main_phase.extend(offered);
        }

        let worth: Vec<&GameAction> = abilities
            .into_iter()
            .filter(|action| self.is_worth_using(state, action))
            .collect();
        // Each table begins with another one.
        let first = match self.kind {
            TableKind::Willing => 0,
            TableKind::Hostile => 1 % worth.len().max(1),
            TableKind::Rich => worth.len().saturating_sub(1),
        };
        let (_, next) = worth.iter().enumerate().min_by_key(|(index, action)| {
            let turn = (index + worth.len() - first) % worth.len();
            (self.times_used(state, action), turn)
        })?;
        let next = (*next).clone();
        if mana.as_ref() == Some(&next) {
            self.tried_mana = true;
        }
        let id = next.source_object()?;
        let label = label(state, &next);
        let object = state.objects.get(&id)?;
        let is_own = self.is_copy(id);
        let attempt = Attempt {
            source: id,
            label: if is_own {
                label.clone()
            } else {
                format!("{}: {label}", or_face_down(&object.name))
            },
            from: object.zone,
            proof: Proof::of(&next),
            // Mana is counted when it comes.
            ability: (is_own && !is_for_mana(state, &next)).then(|| label.clone()),
            problem: None,
        };
        recorder.note(state, &attempt.in_words());
        self.attempt = Some(attempt);
        self.uses.push((state.turn_number, (id, label)));
        Some(next)
    }

    /// Whether this plays a copy that isn't on the battlefield yet, or uses it from there.
    /// `options` is everything that I could do.
    fn can_come(&self, state: &GameState, action: &GameAction, options: &[GameAction]) -> bool {
        let Some(id) = action.source_object() else {
            return false;
        };
        let Some(number) = self.copies.iter().position(|copy| *copy == id) else {
            return false;
        };
        let Some(zone) = Self::zone_of(state, id) else {
            return false;
        };
        let is_cast = is_plain_play(action);
        let is_land = matches!(action, GameAction::PlayLand { .. });
        let is_in_turn = match self.kind {
            TableKind::Willing | TableKind::Hostile if zone == Zone::Hand && !is_cast => {
                self.may_use_hand_ability(state, number, options)
            }
            // The next copy waits until the last one is gone, and also for the next turn or
            // the next thing that Foe does.
            TableKind::Willing | TableKind::Hostile => {
                let had_its_turn = |id: &ObjectId| {
                    let is_new = self
                        .uses
                        .iter()
                        .any(|(turn, (used, _))| *turn == state.turn_number && used == id);
                    let is_waiting = matches!(
                        Self::zone_of(state, *id),
                        Some(Zone::Hand | Zone::Stack | Zone::Battlefield)
                    );
                    !is_waiting && !(is_new && self.planned.len() == self.planned_at_last_play)
                };
                self.copies[..number].iter().all(had_its_turn)
            }
            // Another copy in the hand is there for what else the hand allows.
            TableKind::Rich => {
                self.own_turn(state) as usize > number
                    && (number == 0 || zone != Zone::Hand || !is_cast)
            }
        };
        zone != Zone::Battlefield
            && is_in_turn
            // The other face of a spell can be a land, which isn't tested then.
            && (self.is_land || !is_land)
            && !self.has_used(state, action)
    }

    /// Cycling, channel, suspend and the like use the card up, and then it never comes to
    /// the table. So that is for the second copy, once the first one was played, and for a
    /// first one that can't be played in my own main phase.
    fn may_use_hand_ability(
        &self,
        state: &GameState,
        number: usize,
        options: &[GameAction],
    ) -> bool {
        let first = self.copies[0];
        if number > 0 {
            return Self::zone_of(state, first) != Some(Zone::Hand);
        }
        let can_be_played = options
            .iter()
            .any(|option| is_plain_play(option) && option.source_object() == Some(first));
        is_my_main_phase(state) && !can_be_played
    }

    /// The plain way to play a card comes first. The second copy at the hostile table is
    /// there for its other ways too.
    fn kind_of_play(&self, action: &GameAction) -> usize {
        let is_second = self.kind == TableKind::Hostile
            && action.source_object() == self.copies.get(1).copied();
        match action {
            GameAction::PlayLand { .. } => 1,
            GameAction::CastSpell { .. } => 2,
            _ if is_second => 0,
            _ => 3,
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

    /// Whether this uses the card on the battlefield, or something that others have from it.
    fn is_usable(&self, state: &GameState, action: &GameAction) -> bool {
        let Some(id) = action.source_object() else {
            return false;
        };
        let is_ability = matches!(
            action,
            GameAction::ActivateAbility { .. } | GameAction::TurnFaceUp { .. }
        );
        let is_play = is_plain_play(action);
        match Self::zone_of(state, id) {
            Some(Zone::Battlefield) => self.is_copy(id) || is_ability && !self.busy.contains(&id),
            // Nothing of the table's own can be played from there.
            Some(Zone::Exile | Zone::Graveyard | Zone::Library) => is_play && !self.is_copy(id),
            _ => false,
        }
    }

    /// Whether to do it now: each of the card's own abilities once a turn, a few of others.
    fn is_worth_using(&self, state: &GameState, action: &GameAction) -> bool {
        let Some(id) = action.source_object() else {
            return false;
        };
        if self.has_used(state, action) {
            return false;
        }
        // Outside of my main phase only what can't be done there, like countering a spell.
        if !is_my_main_phase(state) {
            let is_too_early = state.phase == Phase::Upkeep && !self.is_my_last_turn(state);
            return !is_too_early && !self.offered_in_main_phase.contains(&label(state, action));
        }
        if !self.is_copy(id) {
            let borrowed = self
                .uses
                .iter()
                .filter(|(turn, (id, _))| *turn == state.turn_number && !self.is_copy(*id))
                .count();
            return borrowed < BORROWED_PER_TURN;
        }
        let Some(ability) = ability_of(state, action) else {
            return true;
        };
        // In my second turn a creature attacks instead of tapping for an ability.
        let is_creature = state.objects.get(&id).is_some_and(|permanent| {
            permanent
                .card_types
                .core_types
                .contains(&CoreType::Creature)
        });
        let saves_itself_for_combat =
            is_creature && self.own_turn(state) == 2 && costs(&ability, &is_tap);
        // An ability that uses the card up ends the test of all the others.
        let is_too_early = costs(&ability, &uses_itself_up) && !self.is_my_last_turn(state);
        !saves_itself_for_combat && !is_too_early
    }

    /// Mana abilities aren't on the engine's list of plays, only on that of each permanent.
    fn mana_of_the_card(&self, state: &GameState) -> Option<GameAction> {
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
        Some(action)
    }

    fn has_planned(&self, state: &GameState, player: PlayerId) -> bool {
        state.stack.is_empty()
            && self
                .planned
                .iter()
                .any(|planned| planned.is_due(state, player))
    }

    /// Whether a look at everything that I could do is worth its time.
    fn may_do_something(&self, state: &GameState) -> bool {
        let is_main_phase = matches!(state.phase, Phase::PreCombatMain | Phase::PostCombatMain);
        let is_elsewhere = self.copies.iter().any(|id| {
            Self::zone_of(state, *id).is_some_and(|zone| match zone {
                Zone::Hand | Zone::Command => true,
                Zone::Graveyard | Zone::Exile | Zone::Library => is_main_phase,
                Zone::Battlefield | Zone::Stack => false,
            })
        });
        is_elsewhere
            || state.battlefield.iter().any(|id| {
                !self.busy.contains(id)
                    && state.objects.get(id).is_some_and(|permanent| {
                        permanent.controller == ME
                            && (has_special_actions(permanent)
                                || activated_ability_definitions(state, *id)
                                    .iter()
                                    .any(|(_, ability)| !is_mana_ability(ability)))
                    })
            })
            || !self.tried_mana && is_main_phase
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
            let (found, aim) = match planned.deed {
                Deed::Land => {
                    let is_other_land = |action: &&GameAction| {
                        matches!(action, GameAction::PlayLand { object_id, .. }
                            if !self.is_copy(*object_id))
                    };
                    (options.iter().find(is_other_land), Aim::Nothing)
                }
                Deed::Cast(name, aim) => {
                    if aim == Aim::TheCard && !self.can_be_hit_by(state, name) {
                        continue;
                    }
                    let is_it = |action: &&GameAction| {
                        matches!(action, GameAction::CastSpell { .. }) && is_of(action, name)
                    };
                    (options.iter().find(is_it), aim)
                }
                Deed::Activate(name, aim) => {
                    let is_it = |action: &&GameAction| {
                        matches!(action, GameAction::ActivateAbility { .. }) && is_of(action, name)
                    };
                    (options.iter().find(is_it), aim)
                }
            };
            if let Some(action) = found {
                self.aim = aim;
                return Some(action.clone());
            }
        }
        None
    }

    /// The target of a planned spell. If the engine doesn't allow it, like that of a card
    /// with hexproof, the spell is taken back.
    fn planned_target(&mut self, state: &GameState, recorder: &mut Recorder) -> Option<GameAction> {
        let WaitingFor::TargetSelection {
            pending_cast,
            selection,
            ..
        } = &state.waiting_for
        else {
            return None;
        };
        let permanent = |is_it: &dyn Fn(&GameObject) -> bool| {
            state
                .battlefield
                .iter()
                .copied()
                .find(|id| state.objects.get(id).is_some_and(is_it))
                .map(TargetRef::Object)
        };
        let host = state
            .objects
            .get(&self.copies[0])
            .and_then(|card| card.attached_to)
            .and_then(|host| host.as_object());
        let target = match self.aim {
            // Damage does nothing to an Aura, but the creature that it's on can die.
            Aim::TheCard if host.is_some() && is_by(state, FOES_DAMAGE) => {
                host.map(TargetRef::Object)
            }
            Aim::Nothing => None,
            Aim::Player(player) => Some(TargetRef::Player(player)),
            Aim::At(player, name) => {
                permanent(&|object| object.controller == player && object.name == name)
            }
            Aim::TheCard => permanent(&|object| self.is_copy(object.id)),
            Aim::TheCardOr(name) => permanent(&|object| {
                self.is_copy(object.id)
                    && object.controller == ME
                    && object.card_types.core_types.contains(&CoreType::Creature)
            })
            .or_else(|| permanent(&|object| object.controller == ME && object.name == name)),
        };
        let target = target?;
        let action = if selection.current_legal_targets.contains(&target) {
            GameAction::ChooseTarget {
                target: Some(target),
            }
        } else {
            let spell = state.objects.get(&pending_cast.object_id);
            let spell = spell.map_or("the spell", |spell| or_face_down(&spell.name));
            recorder.is_no_target(state, &target, spell);
            self.aim = Aim::Nothing;
            GameAction::CancelCast
        };
        (!self.refused.contains(&action)).then_some(action)
    }

    /// Damage is for the first copy. The removal is for the first one if the damage didn't
    /// do, and for the next one if it did.
    fn can_be_hit_by(&self, state: &GameState, spell: &str) -> bool {
        let is_there = |id: &ObjectId, is_so: &dyn Fn(&GameObject) -> bool| {
            state
                .objects
                .get(id)
                .is_some_and(|card| card.zone == Zone::Battlefield && is_so(card))
        };
        let first = &self.copies[0];
        if spell == FOES_DAMAGE {
            is_there(first, &|card| {
                card.card_types.core_types.contains(&CoreType::Creature)
                    || card
                        .attached_to
                        .is_some_and(|host| host.as_object().is_some())
            })
        } else {
            is_there(first, &|_| true)
                || state.turn_number == self.last_turn()
                    && self.copies.iter().any(|id| is_there(id, &|_| true))
        }
    }

    /// The best of the answers that the table wants.
    fn answer(
        &mut self,
        state: &GameState,
        owner: PlayerId,
        recorder: &mut Recorder,
    ) -> Option<GameAction> {
        if let Some(target) = self.planned_target(state, recorder) {
            return Some(target);
        }
        let mut answers: Vec<(Reluctance, GameAction)> = AiDecisionContract::issue(state, owner)
            .candidates
            .into_iter()
            .map(|candidate| candidate.action)
            .chain(self.small_attack(state, owner))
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
            (_, GameAction::DecideOptionalEffect { accept: true }) => {
                if let Some(question) = question(state) {
                    *self.yeses.entry(question).or_default() += 1;
                }
            }
            _ => {}
        }
        Some(chosen)
    }

    /// The card and a few others together, which the engine doesn't list: it names each
    /// attacker alone and all of them. In every turn other companions, the weakest first.
    fn small_attack(&self, state: &GameState, owner: PlayerId) -> Option<GameAction> {
        let WaitingFor::DeclareAttackers {
            valid_attacker_ids, ..
        } = &state.waiting_for
        else {
            return None;
        };
        if owner != ME || self.kind != TableKind::Rich {
            return None;
        }
        let power = |id: &ObjectId| {
            let attacker = state.objects.get(id);
            (attacker.and_then(|a| a.power(Reader::Outside)), *id)
        };
        let (mut attackers, mut others): (Vec<ObjectId>, Vec<ObjectId>) = valid_attacker_ids
            .iter()
            .partition(|id| self.is_carrier(state, **id));
        others.sort_by_key(power);
        let had_their_turn = (self.own_turn(state) as usize - 1) * COMPANIONS;
        let companions = others.iter().cycle().skip(had_their_turn);
        attackers.extend(companions.take(COMPANIONS.min(others.len())));
        let attacked = self
            .copies
            .iter()
            .filter_map(|id| state.objects.get(id))
            .find(|card| {
                card.zone == Zone::Battlefield
                    && card.card_types.core_types.contains(&CoreType::Battle)
            })
            .map_or(AttackTarget::Player(FOE), |card| {
                AttackTarget::Battle(card.id)
            });
        Some(GameAction::DeclareAttackers {
            attacks: attackers.into_iter().map(|id| (id, attacked)).collect(),
            bands: Vec::new(),
        })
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
        if let Some(target) = self.one_with_kin(state, answers) {
            return target;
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

    /// Among my own creatures the rich table takes one that shares a type with most others,
    /// so that a card that counts them has something to count.
    fn one_with_kin(&self, state: &GameState, answers: &[GameAction]) -> Option<GameAction> {
        if self.kind != TableKind::Rich {
            return None;
        }
        let my_creatures: Vec<&GameObject> = state
            .battlefield
            .iter()
            .filter_map(|id| state.objects.get(id))
            .filter(|permanent| {
                permanent.controller == ME
                    && permanent
                        .card_types
                        .core_types
                        .contains(&CoreType::Creature)
            })
            .collect();
        let kin = |action: &GameAction| {
            let GameAction::ChooseTarget {
                target: Some(TargetRef::Object(id)),
            } = action
            else {
                return None;
            };
            let types = &my_creatures
                .iter()
                .find(|c| c.id == *id)?
                .card_types
                .subtypes;
            let is_kin = |other: &&&GameObject| {
                other.id != *id && other.card_types.subtypes.iter().any(|t| types.contains(t))
            };
            Some(my_creatures.iter().filter(is_kin).count())
        };
        let counted: Option<Vec<usize>> = answers.iter().map(kin).collect();
        let counted = counted?;
        let most = *counted.iter().max()?;
        let first = counted.iter().position(|count| *count == most)?;
        (most > 0).then(|| answers[first].clone())
    }

    /// Whether a player pays for something that needn't be paid for. At the hostile table
    /// I don't and Foe does, elsewhere it's the other way round.
    fn pays(&self, player: PlayerId) -> bool {
        (player == ME) != (self.kind == TableKind::Hostile)
    }

    /// Whether a player lets an effect happen that is up to them.
    fn agrees(&self, state: &GameState, player: PlayerId) -> bool {
        let said_enough = question(state)
            .and_then(|question| self.yeses.get(&question))
            .is_some_and(|yeses| *yeses >= SAME_YESES);
        match (&state.waiting_for, player) {
            (WaitingFor::RepeatDecision { .. }, _) => self.repeats < REPEATS,
            _ if said_enough => false,
            (_, ME) => true,
            _ => self.kind == TableKind::Hostile,
        }
    }

    /// How far a number is from the one that the table would like best, of a free choice.
    fn distance(&self, number: impl Into<i64>, is_life: bool) -> Reluctance {
        let best = match self.kind {
            TableKind::Willing => i64::from(u32::MAX),
            TableKind::Hostile => 3,
            TableKind::Rich => 1,
        };
        let best = if is_life { best.min(MOST_LIFE) } else { best };
        Reluctance::Fine((number.into() - best).abs())
    }

    fn reluctance(&self, state: &GameState, owner: PlayerId, action: &GameAction) -> Reluctance {
        use Reluctance::{Fine, LastResort, Unwanted};
        let unless = |wanted: bool| Fine(i64::from(!wanted));
        match action {
            GameAction::CancelCast
            | GameAction::BackToManaPayment
            | GameAction::DecideOptionalEffectAndRemember { .. }
            | GameAction::ChooseReplacementAndRemember { .. } => LastResort,

            GameAction::DecideOptionalEffect { accept } => {
                unless(*accept == self.agrees(state, owner))
            }
            GameAction::DecideOptionalCost { index } => match &state.waiting_for {
                WaitingFor::OptionalCostChoice {
                    cost: AdditionalCost::Choice(_) | AdditionalCost::Required(_),
                    ..
                } => Fine(0),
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
                // What Foe has for the card comes later, and everything else goes elsewhere.
                Some(target) if owner == FOE => {
                    let is_the_card = matches!(target, TargetRef::Object(id) if self.is_copy(*id));
                    unless(is_the_card == (self.aim == Aim::TheCard))
                }
                Some(_) => Fine(0),
                None => Unwanted(0),
            },
            GameAction::SelectTargets { targets } => Fine(-size(targets.len())),

            GameAction::ChooseDamageSource { source } => {
                let is_on_the_stack = state.stack.iter().any(|entry| entry.id == *source);
                let object = state.objects.get(source);
                let is_foes = object.is_some_and(|object| object.controller == FOE);
                let strikes = object
                    .and_then(|object| object.power(Reader::Outside))
                    .is_some_and(|power| power > 0);
                Fine(match (is_foes, is_on_the_stack, strikes) {
                    (true, true, _) => 0,
                    (true, false, true) => 1,
                    (true, false, false) => 2,
                    (false, _, _) => 3,
                })
            }
            GameAction::ChooseX { value } => self.distance(*value, is_x_paid_in_life(state)),
            GameAction::SubmitPayAmount { amount } => {
                let is_life = matches!(
                    state.waiting_for,
                    WaitingFor::PayAmountChoice {
                        resource: PayableResource::Life,
                        ..
                    }
                );
                self.distance(*amount, is_life)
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
            GameAction::ChooseCastingVariant { index } => Fine(match self.kind {
                TableKind::Willing | TableKind::Hostile => size(*index),
                TableKind::Rich => -size(*index),
            }),
            GameAction::ChooseReplacement { index } => match &state.waiting_for {
                WaitingFor::ReplacementChoice {
                    kind: ReplacementChoiceKind::OptionalBranch,
                    ..
                } => unless((*index == 0) == self.pays(owner)),
                _ => Fine(size(*index)),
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
                let number = size(creature_ids.len());
                if taps_the_card {
                    Unwanted(number)
                } else {
                    Fine(number)
                }
            }
            // The engine takes the mana itself where it can.
            GameAction::PassPriority => Fine(0),
            _ if matches!(state.waiting_for, WaitingFor::ManaPayment { .. }) => Fine(1),
            // The table has no opinion: the bot decides.
            GameAction::ChooseMeldPair { .. }
            | GameAction::ChooseEntryAttackTarget { .. }
            | GameAction::PlayLand { .. }
            | GameAction::CastSpell { .. }
            | GameAction::Foretell { .. }
            | GameAction::ActivateAbility { .. }
            | GameAction::ChooseClashOpponent { .. }
            | GameAction::ChooseZoneOpponentChooser { .. }
            | GameAction::ChoosePileOpponent { .. }
            | GameAction::ChooseAnnouncingOpponent { .. }
            | GameAction::ChooseGiftRecipient { .. }
            | GameAction::ChooseAssistPlayer { .. }
            | GameAction::CommitAssistPayment { .. }
            | GameAction::MulliganDecision { .. }
            | GameAction::ReorderHand { .. }
            | GameAction::TapLandForMana { .. }
            | GameAction::ActivateManaSource { .. }
            | GameAction::UntapLandForMana { .. }
            | GameAction::SpendPoolMana { .. }
            | GameAction::UnspendPoolMana { .. }
            | GameAction::ArrangeLibraryTop { .. }
            | GameAction::ChooseRemoveCounterCostDistribution { .. }
            | GameAction::SelectCoinFlips { .. }
            | GameAction::SelectDieRolls { .. }
            | GameAction::ChooseOutsideGameCards { .. }
            | GameAction::SetReplacementAutoChoice { .. }
            | GameAction::ChooseEntryController { .. }
            | GameAction::OrderTriggers { .. }
            | GameAction::OrderCostReductions { .. }
            | GameAction::Equip { .. }
            | GameAction::ActivateStation { .. }
            | GameAction::Transform { .. }
            | GameAction::PlayFaceDown { .. }
            | GameAction::TurnFaceUp { .. }
            | GameAction::SubmitSideboard { .. }
            | GameAction::ChoosePlayDraw { .. }
            | GameAction::ChooseStartingPlayer { .. }
            | GameAction::ChooseDrawStepPlayer { .. }
            | GameAction::SubmitVoteCandidate { .. }
            | GameAction::SubmitSpellbookDraft { .. }
            | GameAction::SubmitPilePartition { .. }
            | GameAction::ChoosePile { .. }
            | GameAction::ChooseBranch { .. }
            | GameAction::SubmitLifeRedistribution { .. }
            | GameAction::KeepAllCopyTargets
            | GameAction::ChoosePermanentTypeSlot { .. }
            | GameAction::ActivateNinjutsu { .. }
            | GameAction::CastSpellAsSneak { .. }
            | GameAction::CastSpellAsWebSlinging { .. }
            | GameAction::CastSpellForFree { .. }
            | GameAction::CastSpellAsMiracle { .. }
            | GameAction::CastSpellAsMadness { .. }
            | GameAction::SayPhrase { .. }
            | GameAction::ChooseUnlessCostBranch { .. }
            | GameAction::ChooseActivationCostBranch { .. }
            | GameAction::ChooseRingBearer { .. }
            | GameAction::ChooseDungeon { .. }
            | GameAction::ChooseDungeonRoom { .. }
            | GameAction::UnlockRoomDoor { .. }
            | GameAction::RollPlanarDie
            | GameAction::ChooseRoomDoor { .. }
            | GameAction::TapForConvoke { .. }
            | GameAction::ChooseSecretAgendaNames { .. }
            | GameAction::DeclareCompanion { .. }
            | GameAction::CompanionToHand
            | GameAction::ChooseTopOrBottom { .. }
            | GameAction::ChooseMutateMergeSide { .. }
            | GameAction::ChooseLegend { .. }
            | GameAction::ChooseBattleProtector { .. }
            | GameAction::SetAutoPass { .. }
            | GameAction::CancelAutoPass
            | GameAction::SetPhaseStops { .. }
            | GameAction::SetPriorityPassingMode { .. }
            | GameAction::SetPriorityYield { .. }
            | GameAction::SetMayTriggerAutoChoice { .. }
            | GameAction::UnAction { .. }
            | GameAction::SetTriggerOrderTemplate { .. }
            | GameAction::AssignCombatDamage { .. }
            | GameAction::AssignBlockerDamage { .. }
            | GameAction::DistributeAmong { .. }
            | GameAction::ChooseCounterMoveDistribution { .. }
            | GameAction::ChooseCountersToRemove { .. }
            | GameAction::RetargetSpell { .. }
            | GameAction::SelectCategoryPermanents { .. }
            | GameAction::ChooseKeptCreatures { .. }
            | GameAction::ChooseKeptPermanents { .. }
            | GameAction::SubmitPhyrexianChoices { .. }
            | GameAction::ChooseManaColor { .. }
            | GameAction::PayManaAbilityMana { .. }
            | GameAction::CastPreparedCopy { .. }
            | GameAction::ChooseSpecializeColor { .. }
            | GameAction::CastParadigmCopy { .. }
            | GameAction::PassParadigmOffer
            | GameAction::Debug(_)
            | GameAction::GrantDebugPermission { .. }
            | GameAction::RevokeDebugPermission { .. }
            | GameAction::Concede { .. }
            | GameAction::DeclareShortcut { .. }
            | GameAction::RespondToShortcut { .. }
            | GameAction::DeclineShortcut
            | GameAction::PrecastCopyShortcut { .. }
            | GameAction::EndContinuousEffect { .. }
            | GameAction::BeginResolveAll { .. }
            | GameAction::RespondResolveAllConsent { .. }
            | GameAction::RevokeResolveAllConsent { .. }
            | GameAction::SetLoopRecordingKey { .. } => Fine(0),
        }
    }

    /// Each table begins with another mode, and goes on to the next at every choice. The
    /// willing one takes as many as it can.
    fn reluctance_for_modes(&self, state: &GameState, indices: &[usize]) -> Reluctance {
        let count = match &state.waiting_for {
            WaitingFor::ModeChoice { modal, .. } | WaitingFor::AbilityModeChoice { modal, .. } => {
                modal.mode_count.max(1)
            }
            _ => 1,
        };
        let Some(first) = indices.first() else {
            return Reluctance::Unwanted(0);
        };
        let wanted = (self.kind as usize + self.modes_chosen) % count;
        let distance = (first + count - wanted) % count;
        let number = match self.kind {
            TableKind::Willing => count.saturating_sub(indices.len()),
            TableKind::Hostile | TableKind::Rich => indices.len(),
        };
        Reluctance::Fine(size(number * count + distance))
    }

    /// As many cards as possible, but not the tested one where something is given up.
    fn reluctance_for_cards(&self, state: &GameState, cards: &[ObjectId]) -> Reluctance {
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
        let number = size(cards.len());
        let for_number = if is_free {
            0
        } else if is_paid_in_part {
            number
        } else {
            -number
        };
        if gives_up && has_the_card {
            Reluctance::Unwanted(for_number)
        } else {
            Reluctance::Fine(for_number)
        }
    }

    fn reluctance_for_option(&self, state: &GameState, choice: &str) -> Reluctance {
        use Reluctance::Fine;
        let WaitingFor::NamedChoice { choice_type, .. } = &state.waiting_for else {
            return Fine(0);
        };
        let count = |is_so: &dyn Fn(&GameObject) -> bool| {
            let number = state
                .battlefield
                .iter()
                .filter(|id| !self.is_copy(**id))
                .filter_map(|id| state.objects.get(id))
                .filter(|permanent| is_so(permanent))
                .count();
            Fine(-size(number))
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
            // One side of a Siege, one of two words: each table another one.
            ChoiceType::Labeled { options } => {
                let wanted = self.kind as usize % options.len().max(1);
                let is_wanted = options.iter().position(|option| option == choice) == Some(wanted);
                Fine(i64::from(!is_wanted))
            }
            ChoiceType::NumberRange { .. } => choice
                .parse()
                .map_or(Fine(0), |number: i64| self.distance(number, false)),
            _ => Fine(0),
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
    ) -> Reluctance {
        let number = size(attacks.len());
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
            (FOE, TableKind::Hostile) if state.turn_number > self.first_turn => {
                let power: i64 = attacks
                    .iter()
                    .filter_map(|(id, _)| state.objects.get(id))
                    .map(|attacker| match attacker.power(Reader::Outside) {
                        Some(power) if power > 0 && !attacker.has_keyword(&Keyword::Flying) => {
                            power.into()
                        }
                        _ => NO_MATCH,
                    })
                    .sum();
                (number - 1).abs() * NO_MATCH + power
            }
            (FOE, _) => number,
            // A few of them, see `small_attack`.
            (_, TableKind::Rich) => {
                let others = attacks.len() - usize::from(has_the_card);
                100 + size(others.abs_diff(COMPANIONS)) - i64::from(has_the_card)
            }
            // The card alone; without it one other, once the card has been there for a turn.
            _ if has_the_card => number,
            _ if self.own_turn(state) > 1 => 100 + (number - 1).abs(),
            _ => 100 + number,
        };
        Reluctance::Fine(forces * 10 + aim)
    }

    fn reluctance_to_block(
        &self,
        state: &GameState,
        owner: PlayerId,
        assignments: &[(ObjectId, ObjectId)],
    ) -> Reluctance {
        let number = size(assignments.len());
        let has_the_card = assignments.iter().any(|(blocker, attacker)| match owner {
            // The other one attacks and is removed.
            ME => *blocker == self.copies[0],
            _ => self.is_carrier(state, *attacker),
        });
        let is_mine = owner == ME && self.kind == TableKind::Hostile;
        Reluctance::Fine(match self.kind {
            TableKind::Hostile if has_the_card => number,
            // As long as I hold the card there is another block to look at.
            _ if is_mine && self.arrived.is_none() => 100 + (number - 1).abs(),
            _ => 100 + number,
        })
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

fn is_priority(state: &GameState) -> bool {
    matches!(state.waiting_for, WaitingFor::Priority { .. })
}

/// Casting a spell or playing a land the way that everybody can.
fn is_plain_play(action: &GameAction) -> bool {
    matches!(
        action,
        GameAction::CastSpell { .. } | GameAction::PlayLand { .. }
    )
}

/// What a "you may" is about, in which turn. Every copy of a card asks the same question.
fn question(state: &GameState) -> Option<(u32, String)> {
    let (source, text) = match &state.waiting_for {
        WaitingFor::OptionalEffectChoice {
            source_id,
            description,
            ..
        }
        | WaitingFor::OpponentMayChoice {
            source_id,
            description,
            ..
        } => (source_id, description),
        _ => return None,
    };
    let name = state.objects.get(source).map_or("", |source| &source.name);
    let text = text.as_deref().unwrap_or_default();
    Some((state.turn_number, format!("{name}: {text}")))
}

/// Whether the X that is asked for costs life, of which I need some.
fn is_x_paid_in_life(state: &GameState) -> bool {
    let WaitingFor::ChooseXValue { pending_cast, .. } = &state.waiting_for else {
        return false;
    };
    let is_life = |cost: &AbilityCost| match cost {
        AbilityCost::PayLife { amount } => !matches!(amount, QuantityExpr::Fixed { .. }),
        _ => false,
    };
    let spell = state.objects.get(&pending_cast.object_id);
    let of_the_spell = spell.and_then(|spell| match &spell.additional_cost {
        Some(AdditionalCost::Required(cost)) => Some(cost),
        _ => None,
    });
    let of_the_ability = pending_cast.activation_cost.as_ref();
    let mut costs = of_the_spell.into_iter().chain(of_the_ability);
    costs.any(|cost| has_part(cost, &is_life))
}

/// Whether the spell that needs a target is this one.
fn is_by(state: &GameState, spell: &str) -> bool {
    matches!(&state.waiting_for, WaitingFor::TargetSelection { pending_cast, .. }
        if state.objects.get(&pending_cast.object_id).is_some_and(|object| object.name == spell))
}

fn is_my_main_phase(state: &GameState) -> bool {
    state.active_player == ME
        && state.stack.is_empty()
        && matches!(state.phase, Phase::PreCombatMain | Phase::PostCombatMain)
}

/// What isn't an activated ability on the list of the engine: crewing, saddling, turning
/// face up, the other door of a Room, a prepared spell.
fn has_special_actions(permanent: &GameObject) -> bool {
    permanent.face_down
        || permanent.prepared.is_some()
        || permanent
            .card_types
            .subtypes
            .iter()
            .any(|kind| matches!(kind.as_str(), "Vehicle" | "Mount" | "Room" | "Spacecraft"))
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
        GameAction::ActivateAbility { ability_index, .. } => {
            name_of_ability(*ability_index, ability_of(state, action).as_ref())
        }
        _ => action.variant_name().to_string(),
    }
}

fn size(count: usize) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX / 2)
}

/// Whether a part of the ability's cost is of that kind.
fn costs(ability: &AbilityDefinition, is_so: &dyn Fn(&AbilityCost) -> bool) -> bool {
    let cost = ability.cost.as_ref();
    cost.is_some_and(|cost| has_part(cost, is_so))
}

fn has_part(cost: &AbilityCost, is_so: &dyn Fn(&AbilityCost) -> bool) -> bool {
    match cost {
        AbilityCost::Composite { costs } => costs.iter().any(|cost| has_part(cost, is_so)),
        single => is_so(single),
    }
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
