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
use engine::types::events::{GameEvent, LossReason};
use engine::types::format::FormatConfig;
use engine::types::game_state::{GameState, WaitingFor};
use engine::types::match_config::MatchConfig;
use engine::types::player::PlayerId;
use engine::types::replay::{RecordedActionKind, ReplayHeader, ReplayLog};
use phase_ai::auto_play::{run_ai_actions_bounded_headless, AiActionResult, AiActionsStop};
use phase_ai::config::{create_config_for_players, AiConfig, AiDifficulty, Platform};
use phase_ai::harness_game::{panic_message, GAME_THREAD_STACK_SIZE};
use phase_ai::session::AiSession;
use rand::rngs::StdRng;
use rand::SeedableRng;

use crate::report::{
    Ending, GameRecord, GameRecording, RunSettings, SettingsProblem, MAX_GAMES, TURN_LIMIT,
};

pub use phase_ai::harness_game::DEFAULT_ACTION_CAP as ACTION_CAP;

/// Each action keeps the state after it until its batch is looked through, what a
/// batch plays beyond the end of a game is thrown away, and a game can be cancelled
/// only between two batches.
pub const ACTIONS_PER_BATCH: usize = 5;

/// As many as a solo game in the app can have.
const MAX_OPPONENTS: usize = 3;

const TESTED_DECK: AiDifficulty = AiDifficulty::Easy;
const OPPONENT: AiDifficulty = AiDifficulty::Passive;

/// Called after each action of a game, with what it did and the state after it.
pub type Observer<'a> = dyn FnMut(&AiActionResult) + Send + 'a;

/// The cards, ready for any number of games on any number of threads.
pub struct GameTable {
    cards: Arc<CardDatabase>,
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
            validate_player_deck_for_format(
                &self.cards,
                deck.clone(),
                &decks.draft_set_codes,
                &FormatConfig::commander(),
                Some(MatchConfig::default().match_type),
                seats(decks).count(),
            )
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
        let mut recording = GameRecording {
            replay: ReplayLog::new(header(settings, number)),
            log: Vec::new(),
        };
        let nobody_cancels = AtomicBool::new(false);
        let game = self.play_observed(settings, number, ACTION_CAP, &nobody_cancels, &mut |done| {
            push_action(&mut recording.replay, done);
            recording.log.push(done.log_entries.clone());
        });
        if let Some(Ending::Crashed { message }) = game.map(|game| game.ending) {
            if recording.log.is_empty() {
                return Err(message);
            }
        }
        Ok(recording)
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
        let ending = on_deep_stack(|| {
            self.play_out(
                &header(settings, number),
                action_cap,
                cancel,
                &mut own_turns,
                on_action,
            )
        })
        .unwrap_or_else(|payload| {
            Some(Ending::Crashed {
                message: panic_message(&*payload),
            })
        })?;
        Some(GameRecord {
            number,
            ending,
            own_turns,
            turns: Vec::new(),
            damage: BTreeMap::new(),
            cards: Vec::new(),
        })
    }

    fn play_out(
        &self,
        header: &ReplayHeader,
        action_cap: usize,
        cancel: &AtomicBool,
        own_turns: &mut u32,
        on_action: &mut Observer<'_>,
    ) -> Option<Ending> {
        let mut state = match reconstruct_initial_state(header, Some(&self.cards), &self.combos) {
            Ok(state) => state,
            Err(error) => {
                return Some(Ending::Crashed {
                    message: format!("the game could not start: {error}"),
                })
            }
        };
        let configs = seat_configs(header);
        let bots: HashSet<PlayerId> = configs.keys().copied().collect();
        let mut rng = StdRng::seed_from_u64(header.seed);
        let session = AiSession::arc_from_game(&state);
        let mut losses = Losses::default();
        let mut actions = 0;
        while actions < action_cap {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let run = run_ai_actions_bounded_headless(
                &mut state,
                &bots,
                &configs,
                &mut rng,
                &session,
                ACTIONS_PER_BATCH.min(action_cap - actions),
            );
            actions += run.results.len();
            for done in &run.results {
                let turn = done.state.players[usize::from(PLAYER.0)].turns_taken;
                if turn > TURN_LIMIT {
                    return Some(Ending::TurnLimit);
                }
                *own_turns = turn;
                losses.note(&done.events);
                on_action(done);
                let ending = losses.ending(&done.state, turn);
                if ending.is_some() {
                    return ending;
                }
            }
            match run.stop {
                AiActionsStop::ActionBudgetReached { .. } => {}
                stop @ (AiActionsStop::NoEligibleAiActor
                | AiActionsStop::MissingAiConfig { .. }
                | AiActionsStop::ChooseActionNone { .. }
                | AiActionsStop::ApplyFailed { .. }
                | AiActionsStop::ActionSafetyCapReached { .. }) => {
                    return Some(Ending::Stalled {
                        reason: format!("{stop:?} at {}", state.waiting_for.variant_name()),
                    });
                }
            }
        }
        Some(Ending::Stalled {
            reason: format!("no end after {action_cap} actions"),
        })
    }
}

/// Why the tested deck and the last opponent to go have lost, as far as they have.
#[derive(Default)]
struct Losses {
    own: BTreeSet<LossReason>,
    last_opponent: BTreeSet<LossReason>,
}

impl Losses {
    fn note(&mut self, events: &[GameEvent]) {
        for event in events {
            if let GameEvent::PlayerLost { player_id, reasons } = event {
                if *player_id == PLAYER {
                    self.own.clone_from(reasons);
                } else {
                    self.last_opponent.clone_from(reasons);
                }
            }
        }
    }

    /// How the game ended for the tested deck, if it is over for it. Three opponents
    /// would play on without it, so its own loss is the end.
    fn ending(&mut self, state: &GameState, turn: u32) -> Option<Ending> {
        let winner = match &state.waiting_for {
            WaitingFor::GameOver { winner } => Some(*winner),
            _ => None,
        };
        if state.players[usize::from(PLAYER.0)].is_eliminated {
            Some(Ending::LostToOwnCards {
                turn,
                reasons: std::mem::take(&mut self.own),
                card: None,
            })
        } else if winner == Some(Some(PLAYER)) {
            Some(Ending::Won {
                turn,
                reasons: std::mem::take(&mut self.last_opponent),
                card: None,
            })
        } else {
            // Nobody lost, such as in a loop that no player can stop.
            winner.map(|_| Ending::Stalled {
                reason: format!("a draw on turn {turn}"),
            })
        }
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

fn seat_configs(header: &ReplayHeader) -> HashMap<PlayerId, AiConfig> {
    (0..header.player_count)
        .map(PlayerId)
        .map(|seat| {
            let difficulty = if seat == PLAYER {
                TESTED_DECK
            } else {
                OPPONENT
            };
            let config =
                create_config_for_players(difficulty, Platform::Native, header.player_count)
                    .into_measurement(header.seed);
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
fn on_deep_stack<T: Send>(
    work: impl FnOnce() -> T + Send,
) -> Result<T, Box<dyn Any + Send + 'static>> {
    thread::scope(|scope| {
        thread::Builder::new()
            .name("solo-bots".to_string())
            .stack_size(GAME_THREAD_STACK_SIZE)
            .spawn_scoped(scope, work)
            .expect("the system starts another thread")
            .join()
    })
}
