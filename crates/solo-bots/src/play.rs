//! Plays one numbered game, and plays it again as a recording for the replay viewer.
//!
//! The number is the seed. A game starts from the header of its own recording, so
//! the two can't start differently. The bot's seat plays in measurement mode, which
//! looks at no clock: a game depends on the settings and its number, not on how fast
//! the computer is or what else it plays at the same time.

use std::any::Any;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::panic::resume_unwind;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

use engine::database::{CardDatabase, ComboTable};
use engine::game::deck_loading::{DeckList, PlayerDeckList};
use engine::game::deck_validation::validate_player_deck_for_format;
use engine::game::replay::reconstruct_initial_state;
use engine::game::scheduled_events::{unplayable_event_cards, PLAYER};
use engine::types::card::CardFace;
use engine::types::card_printing::validate_deck_printings_bounds;
use engine::types::format::FormatConfig;
use engine::types::match_config::MatchConfig;
use engine::types::player::PlayerId;
use engine::types::replay::{RecordedActionKind, ReplayHeader, ReplayLog};
use phase_ai::auto_play::{run_ai_actions_bounded_headless, AiActionResult, AiActionsStop};
use phase_ai::config::{create_config_for_players, AiConfig, AiDifficulty, Platform};
use phase_ai::harness_game::{panic_message, GAME_THREAD_STACK_SIZE};
use phase_ai::session::AiSession;
use rand::rngs::StdRng;
use rand::SeedableRng;

use crate::observe::{has_begun, own_turns, GameObserver};
use crate::report::{
    DeckCards, Ending, GameRecord, GameRecording, RunSettings, SettingsProblem, MAX_GAMES,
    MAX_PLAN_RULES, TURN_LIMIT,
};

pub use phase_ai::harness_game::DEFAULT_ACTION_CAP as ACTION_CAP;

/// As many as a solo game in the app can have.
const MAX_OPPONENTS: usize = 3;

const TESTED_DECK: AiDifficulty = AiDifficulty::Easy;
const OPPONENT: AiDifficulty = AiDifficulty::Passive;

/// Called after each action of a game, with what it did and the state after it.
pub type Observer<'a> = dyn FnMut(&AiActionResult) + Send + 'a;

/// The cards, ready for any number of games on any number of threads.
pub struct GameTable {
    pub(crate) cards: Arc<CardDatabase>,
    /// Empty, as in the app's download, which has no combo table. The table only
    /// feeds the bot's idea of how strong a deck is (its estimated bracket), so it
    /// can change what the bot chooses. A recording holds the choices themselves,
    /// so the viewer's own table changes neither its start nor its course.
    combos: ComboTable,
}

impl GameTable {
    /// Reads the app's card file.
    pub fn open(card_data: &Path) -> Result<Self, String> {
        on_deep_stack(|| CardDatabase::from_export(card_data).map_err(|error| error.to_string()))
            .unwrap_or_else(|payload| Err(panic_message(&*payload)))
            .map(|cards| Self {
                cards: Arc::new(cards),
                combos: ComboTable::default(),
            })
            .map_err(|error| format!("{}: {error}", card_data.display()))
    }

    /// What keeps a run from starting. The app asks the engine the same questions
    /// before a solo game.
    pub fn check(&self, settings: &RunSettings) -> Result<(), SettingsProblem> {
        on_deep_stack(|| self.check_settings(settings))
            .unwrap_or_else(|payload| resume_unwind(payload))
    }

    fn check_settings(&self, settings: &RunSettings) -> Result<(), SettingsProblem> {
        let decks = &settings.deck_list;
        if !(1..=MAX_GAMES).contains(&settings.games) {
            return Err(SettingsProblem::Games);
        }
        if settings.plan.rules.len() > MAX_PLAN_RULES {
            return Err(SettingsProblem::PlanRules);
        }
        if seats(decks).count() > 1 + MAX_OPPONENTS {
            return Err(SettingsProblem::Opponents);
        }
        let unknown: BTreeSet<&String> = seats(decks)
            .flat_map(card_names)
            .filter(|name| self.cards.get_face_by_name(name).is_none())
            .collect();
        if !unknown.is_empty() {
            return Err(SettingsProblem::UnknownCards {
                cards: unknown.into_iter().cloned().collect(),
            });
        }
        let unplayable = unplayable_event_cards(&self.cards, &decks.scheduled_events);
        if !unplayable.is_empty() {
            return Err(SettingsProblem::UnplayableEvents { cards: unplayable });
        }
        for (seat, deck) in seats(decks).enumerate() {
            validate_deck_printings_bounds("printings", &deck.printings)
                .map_err(|reason| vec![reason])
                .and_then(|()| {
                    validate_player_deck_for_format(
                        &self.cards,
                        deck.clone(),
                        &decks.draft_set_codes,
                        &FormatConfig::commander(),
                        Some(MatchConfig::default().match_type),
                        seats(decks).count(),
                    )
                })
                .map_err(|reasons| {
                    let reasons = reasons.join("; ");
                    SettingsProblem::NotACommanderDeck {
                        reason: match seat {
                            0 => reasons,
                            opponent => format!("Opponent {opponent}: {reasons}"),
                        },
                    }
                })?;
        }
        Ok(())
    }

    /// The cards of the tested deck, each by the name of its front face, whatever the list
    /// calls it: an alternate-art name, one of both faces or both.
    pub fn deck_cards(&self, settings: &RunSettings) -> DeckCards {
        let deck = &settings.deck_list.player;
        let named = |lists: &[&Vec<String>]| {
            let mut cards: Vec<String> = lists
                .iter()
                .copied()
                .flatten()
                .map(|name| match self.front_face(name) {
                    Some(front) => front.name.clone(),
                    None => name.clone(),
                })
                .collect();
            cards.sort();
            cards
        };
        DeckCards {
            commanders: named(&[&deck.commander]),
            cards: named(&[&deck.commander, &deck.main_deck, &deck.companion]),
        }
    }

    /// The front face of the card that a list calls `name`.
    pub(crate) fn front_face(&self, name: &str) -> Option<&CardFace> {
        let face = self.cards.get_face_by_name(name)?;
        let card = face.scryfall_oracle_id.as_deref();
        card.and_then(|card| self.cards.get_face_by_oracle_id(card))
            .or(Some(face))
    }

    /// Plays one game of settings that passed [`Self::check`]. Crashes and games
    /// without an end are results too, so a run goes on after them. `None` once
    /// `cancel` is set: the game was given up.
    pub fn play(
        &self,
        settings: &RunSettings,
        number: u32,
        cancel: &AtomicBool,
    ) -> Option<GameRecord> {
        self.play_observed(settings, number, ACTION_CAP, cancel, &mut |_| {})
    }

    /// The same game again, for the replay viewer. A game that crashed or stalled is
    /// recorded as far as it came.
    pub fn record(&self, settings: &RunSettings, number: u32) -> Result<GameRecording, String> {
        let mut replay = ReplayLog::new(header(settings, number));
        let mut log = Vec::new();
        let mut turn_starts = Vec::new();
        let nobody_cancels = AtomicBool::new(false);
        let record = self
            .play_observed(settings, number, ACTION_CAP, &nobody_cancels, &mut |done| {
                push_action(&mut replay, done);
                log.push(done.log_entries.clone());
                // The first turn begins with the end of the mulligans.
                let turns = has_begun(&done.state).then_some(done.state.turn_number as usize);
                turn_starts.resize(
                    turn_starts.len().max(turns.unwrap_or(0)),
                    replay.actions.len() as u32,
                );
            })
            .ok_or("the game was cancelled")?;
        match &record.ending {
            Ending::Crashed { message } if log.is_empty() => Err(message.clone()),
            Ending::Won { .. }
            | Ending::LostToOwnCards { .. }
            | Ending::TurnLimit
            | Ending::Stalled { .. }
            | Ending::Crashed { .. } => Ok(GameRecording {
                replay,
                log,
                turn_starts,
                record,
            }),
        }
    }

    /// [`Self::play`] for someone who wants to see each action of the game itself.
    #[doc(hidden)]
    pub fn play_observed(
        &self,
        settings: &RunSettings,
        number: u32,
        action_cap: usize,
        cancel: &AtomicBool,
        on_action: &mut Observer<'_>,
    ) -> Option<GameRecord> {
        let mut own_turns = 0;
        on_deep_stack(|| {
            self.play_out(
                settings,
                number,
                action_cap,
                cancel,
                &mut own_turns,
                on_action,
            )
        })
        .unwrap_or_else(|payload| {
            Some(without_details(
                number,
                own_turns,
                Ending::Crashed {
                    message: panic_message(&*payload),
                },
            ))
        })
    }

    /// `None` once `cancel` is set. `reached` keeps the own turn that the game came to,
    /// for the case that it panics.
    fn play_out(
        &self,
        settings: &RunSettings,
        number: u32,
        action_cap: usize,
        cancel: &AtomicBool,
        reached: &mut u32,
        on_action: &mut Observer<'_>,
    ) -> Option<GameRecord> {
        let header = header(settings, number);
        let mut state = match reconstruct_initial_state(&header, Some(&self.cards), &self.combos) {
            Ok(state) => state,
            Err(error) => {
                let message = format!("the game could not start: {error}");
                return Some(without_details(number, 0, Ending::Crashed { message }));
            }
        };
        let configs = seat_configs(&header);
        let bots: HashSet<PlayerId> = configs.keys().copied().collect();
        let mut rng = StdRng::seed_from_u64(header.seed);
        let session =
            AiSession::arc_from_game(&state).with_game_plan(PLAYER, settings.plan.clone());
        let mut observer = GameObserver::new(&state);
        let mut actions = 0;
        let ending = 'game: loop {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            if actions >= action_cap {
                break Ending::Stalled {
                    reason: format!("no end after {action_cap} actions"),
                };
            }
            // One at a time: what a longer batch had done would be lost if it crashed.
            let run =
                run_ai_actions_bounded_headless(&mut state, &bots, &configs, &mut rng, &session, 1);
            actions += run.results.len();
            for done in run.results {
                let turn = own_turns(&done.state);
                if turn > TURN_LIMIT {
                    break 'game Ending::TurnLimit;
                }
                *reached = turn;
                on_action(&done);
                observer.note(done);
                if let Some(ending) = observer.ending() {
                    break 'game ending;
                }
            }
            match run.stop {
                AiActionsStop::ActionBudgetReached { .. } => {}
                stop @ (AiActionsStop::NoEligibleAiActor
                | AiActionsStop::MissingAiConfig { .. }
                | AiActionsStop::ChooseActionNone { .. }
                | AiActionsStop::ApplyFailed { .. }
                | AiActionsStop::ActionSafetyCapReached { .. }) => {
                    break Ending::Stalled {
                        reason: format!("{stop:?} at {}", state.waiting_for.variant_name()),
                    };
                }
            }
        };
        Some(observer.finish(number, ending))
    }
}

/// The record of a game that nobody could watch to its end.
fn without_details(number: u32, own_turns: u32, ending: Ending) -> GameRecord {
    GameRecord {
        number,
        ending,
        own_turns,
        turns: Vec::new(),
        damage: BTreeMap::new(),
        cards: Vec::new(),
    }
}

/// Everything a game starts from.
fn header(settings: &RunSettings, number: u32) -> ReplayHeader {
    ReplayHeader {
        format_config: FormatConfig::commander(),
        match_config: MatchConfig::default(),
        player_count: seats(&settings.deck_list).count() as u8,
        first_player: None,
        seed: number.into(),
        deck_data: Some(settings.deck_list.clone()),
        accepted_registrations: None,
    }
}

/// How the bot plays the tested deck in the game of that number.
#[doc(hidden)]
pub fn tested_seat(settings: &RunSettings, number: u32) -> AiConfig {
    seat_configs(&header(settings, number))
        .remove(&PLAYER)
        .expect("the tested deck has a seat")
}

fn seat_configs(header: &ReplayHeader) -> HashMap<PlayerId, AiConfig> {
    (0..header.player_count)
        .map(PlayerId)
        .map(|seat| {
            let level = |difficulty| {
                create_config_for_players(difficulty, Platform::Native, header.player_count)
                    .into_measurement(header.seed)
            };
            let config = if seat == PLAYER {
                level(TESTED_DECK).winning_fast()
            } else {
                level(OPPONENT)
            };
            (seat, config)
        })
        .collect()
}

/// The decks in seat order, the tested one first.
fn seats(decks: &DeckList) -> impl Iterator<Item = &PlayerDeckList> {
    [&decks.player, &decks.opponent]
        .into_iter()
        .chain(&decks.ai_decks)
}

/// Every card a deck names, in any of its parts.
fn card_names(deck: &PlayerDeckList) -> impl Iterator<Item = &String> {
    [
        &deck.commander,
        &deck.main_deck,
        &deck.sideboard,
        &deck.companion,
        &deck.signature_spell,
        &deck.attraction_deck,
        &deck.contraption_deck,
        &deck.planar_deck,
        &deck.scheme_deck,
    ]
    .into_iter()
    .flatten()
}

fn push_action(log: &mut ReplayLog, done: &AiActionResult) {
    let (actor, events) = (done.actor, done.events.as_slice());
    match done.kind {
        RecordedActionKind::Submitted => {
            log.push_action_with_events(actor, done.action.clone(), events);
        }
        RecordedActionKind::OwnedPriorityPass { semantic_owner } => {
            log.push_owned_priority_pass_with_events(actor, semantic_owner, events);
        }
        RecordedActionKind::VerifiedAiPriorityPass { semantic_owner } => {
            log.push_verified_ai_priority_pass_with_events(actor, semantic_owner, events);
        }
    }
}

/// Runs the engine or the bot with the stack they need, whatever thread asks, and
/// hands back a panic instead of passing it on.
pub fn on_deep_stack<T: Send>(work: impl FnOnce() -> T + Send) -> thread::Result<T> {
    on_stack(GAME_THREAD_STACK_SIZE, work)
}

/// A thread that the system doesn't start counts as one that panicked.
fn on_stack<T: Send>(size: usize, work: impl FnOnce() -> T + Send) -> thread::Result<T> {
    thread::scope(|scope| {
        thread::Builder::new()
            .name("solo-bots".to_string())
            .stack_size(size)
            .spawn_scoped(scope, work)
            .map_err(|error| {
                Box::new(format!("no thread to play on: {error}")) as Box<dyn Any + Send>
            })?
            .join()
    })
}

#[cfg(test)]
mod tests {
    use phase_ai::config::{ExecutionMode, Goal};

    use super::*;

    /// With a clock, the same number could be another game on a slower computer.
    #[test]
    fn every_seat_plays_by_the_seed_and_never_by_the_clock() {
        for opponents in 1..=MAX_OPPONENTS {
            let deck_list = DeckList {
                ai_decks: vec![PlayerDeckList::default(); opponents - 1],
                ..Default::default()
            };
            let settings = RunSettings {
                deck_name: "Made up".to_string(),
                deck_list,
                games: 1,
                plan: Default::default(),
            };
            let configs = seat_configs(&header(&settings, 7));
            assert_eq!(configs.len(), 1 + opponents);
            for (seat, config) in configs {
                assert_eq!(
                    config.execution_mode,
                    ExecutionMode::Measurement { seed: 7 }
                );
                assert_eq!(usize::from(config.player_count), 1 + opponents);
                let expected = match seat {
                    PLAYER => (AiDifficulty::Easy, Goal::WinFast),
                    _ => (AiDifficulty::Passive, Goal::BeatOpponents),
                };
                assert_eq!((config.difficulty, config.goal), expected, "{seat:?}");
            }
        }
    }

    #[test]
    fn a_thread_that_cannot_start_is_an_error_and_no_panic() {
        assert_eq!(on_stack(GAME_THREAD_STACK_SIZE, || 5).ok(), Some(5));
        // More than any address space has.
        let error = on_stack(1 << 60, || 5).expect_err("no such stack");
        let message = panic_message(&*error);
        assert!(message.starts_with("no thread to play on: "), "{message}");
    }
}
