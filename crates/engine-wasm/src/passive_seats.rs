//! One engine call for the do-nothing seats of solo practice.
//!
//! A round against three such opponents is about a hundred automatic steps: a
//! land for each of them, their passes, and the passes the engine recommends to
//! the player. One at a time, each step costs the page a round trip, a new
//! board and a saved game. This call takes them one after another and gives the
//! page one result.
//!
//! Every step is the one the page would have sent. A seat's action comes from
//! the ordinary chooser and is submitted under its decision contract; the
//! player's pass is the engine's own pass submission, sent only where the
//! engine recommends it. Rules, log and replay recording are therefore those of
//! the single steps. What is decided here is only where the call ends.

use rand::Rng;
use serde::Deserialize;
use wasm_bindgen::prelude::*;

use engine::ai_support::{auto_pass_recommended_for_viewer, legal_actions, AiDecisionContract};
use engine::game::interaction::pass_submission;
use engine::game::layers::flush_layers;
use engine::game::turn_control::pending_decision_bindings;
use engine::types::events::GameEvent;
use engine::types::game_state::{ActionResult, GameState, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::interaction::InteractionSubmission;
use engine::types::phase::Phase;
use engine::types::{GameAction, PlayerId};
use phase_ai::auto_play::MAX_AI_ACTIONS_PER_SEQUENCE;
use phase_ai::config::AiDifficulty;

use super::{
    choose_ai_action, is_multiplayer_mode, issue_ai_proposal_token,
    submit_ai_action_proposal_inner, submit_interaction_inner, to_js, with_installed_state,
    with_installed_state_mut, AiProposalSubmission,
};

/// The seat of the person at the page, as in every local game.
const PLAYER: PlayerId = PlayerId(0);

/// Whether the call may pass for the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum PlayerPasses {
    /// Wherever the engine recommends it.
    WhereRecommended,
    /// Nowhere. The page holds the player's windows open for a reason the
    /// engine cannot know, such as a card in their hand or an undo just made.
    Held,
}

/// Play the steps of the do-nothing `seats`, and the player's recommended
/// passes, until there is something for the player to see or to decide.
///
/// Returns the outcome of one submission, like [`super::submit_ai_action_proposal`]:
/// `applied` with the events and log entries of all steps in order, `stale`
/// where there was nothing to play, or `rejected` where the first step was
/// refused. A step that fails later leaves the steps before it standing, and
/// the next call starts at it. Local games only.
#[wasm_bindgen]
pub fn play_passive_seats(seats: Vec<u8>, player_passes: JsValue) -> JsValue {
    let Ok(player_passes) = serde_wasm_bindgen::from_value(player_passes) else {
        return to_js(&AiProposalSubmission::Stale {
            reason: "unknown_player_passes",
        });
    };
    let seats: Vec<PlayerId> = seats.into_iter().map(PlayerId).collect();
    to_js(&play_passive_seats_inner(
        &seats,
        player_passes,
        &mut rand::rng(),
    ))
}

/// The natively-callable body of [`play_passive_seats`].
fn play_passive_seats_inner(
    seats: &[PlayerId],
    player_passes: PlayerPasses,
    rng: &mut impl Rng,
) -> AiProposalSubmission {
    if is_multiplayer_mode() {
        return AiProposalSubmission::Stale {
            reason: "multiplayer_game",
        };
    }
    let Ok(beginning) = with_installed_state(Beginning::of) else {
        return AiProposalSubmission::Stale {
            reason: "state_unavailable",
        };
    };
    play_steps(|| {
        let (step, stack) = with_installed_state_mut(|state| {
            let step = next_step(state, seats, player_passes, beginning, rng);
            (step, stack_ids(state))
        })
        .ok()?;
        let submission = step?.submit();
        let next = match &submission {
            AiProposalSubmission::Applied { result } => after_step(&stack, result),
            AiProposalSubmission::Stale { .. } | AiProposalSubmission::Rejected { .. } => {
                Next::HandBack
            }
        };
        Some((submission, next))
    })
}

/// What the call does after a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    Step,
    HandBack,
}

/// Take steps until one ends the call or there is none to take, and report them
/// as one submission. At most [`MAX_AI_ACTIONS_PER_SEQUENCE`] steps, so that a
/// loop of automatic steps cannot keep the page waiting for good.
fn play_steps(
    mut step: impl FnMut() -> Option<(AiProposalSubmission, Next)>,
) -> AiProposalSubmission {
    let mut played: Option<Box<ActionResult>> = None;
    for _ in 0..MAX_AI_ACTIONS_PER_SEQUENCE {
        let Some((submission, next)) = step() else {
            break;
        };
        let result = match submission {
            AiProposalSubmission::Applied { result } => result,
            failed @ (AiProposalSubmission::Stale { .. }
            | AiProposalSubmission::Rejected { .. }) => {
                if played.is_none() {
                    return failed;
                }
                break;
            }
        };
        match &mut played {
            Some(so_far) => {
                so_far.events.extend(result.events);
                so_far.log_entries.extend(result.log_entries);
                so_far.waiting_for = result.waiting_for;
            }
            None => played = Some(result),
        }
        match next {
            Next::Step => {}
            Next::HandBack => break,
        }
    }
    match played {
        Some(result) => AiProposalSubmission::Applied { result },
        None => AiProposalSubmission::Stale {
            reason: "nothing_to_play",
        },
    }
}

/// One automatic step, chosen for the current state and not taken yet.
enum Step {
    Seat {
        contract: AiDecisionContract,
        action: GameAction,
    },
    PlayerPass(InteractionSubmission),
}

impl Step {
    /// Submit it the way the page submits a single step.
    fn submit(self) -> AiProposalSubmission {
        match self {
            Self::Seat { contract, action } => {
                let actor = contract.authorized_actor;
                match issue_ai_proposal_token(contract) {
                    Some(token) => submit_ai_action_proposal_inner(&token, actor, action),
                    None => AiProposalSubmission::Stale {
                        reason: "no_proposal_issued",
                    },
                }
            }
            Self::PlayerPass(submission) => {
                match submit_interaction_inner(PLAYER, submission, None) {
                    Ok(Ok((result, _))) => AiProposalSubmission::Applied {
                        result: Box::new(result),
                    },
                    Ok(Err(rejection)) => AiProposalSubmission::Rejected { rejection },
                    Err(_) => AiProposalSubmission::Stale {
                        reason: "state_unavailable",
                    },
                }
            }
        }
    }
}

/// Where in the game the call began.
#[derive(Debug, Clone, Copy)]
struct Beginning {
    turn: u32,
    phase: Phase,
}

impl Beginning {
    fn of(state: &GameState) -> Self {
        Self {
            turn: state.turn_number,
            phase: state.phase,
        }
    }

    /// Whether the player's own main phase has come since then. A call can also
    /// begin inside their turn ahead of it, after a trigger in their upkeep.
    fn own_main_phase_has_come(self, state: &GameState) -> bool {
        state.active_player == PLAYER
            && state.phase >= Phase::PreCombatMain
            && (state.turn_number != self.turn || self.phase < Phase::PreCombatMain)
    }
}

/// The step the page would take next, or `None` where the player has to decide.
fn next_step(
    state: &mut GameState,
    seats: &[PlayerId],
    player_passes: PlayerPasses,
    beginning: Beginning,
    rng: &mut impl Rng,
) -> Option<Step> {
    flush_layers(state);
    let deciding_seat = pending_decision_bindings(state)
        .into_iter()
        .map(|binding| binding.authorized_actor)
        .find(|actor| seats.contains(actor));
    if let Some(seat) = deciding_seat {
        let (contract, action) = choose_ai_action(state, AiDifficulty::Passive, seat, rng)?;
        return contract
            .contains_action(state, &action)
            .then_some(Step::Seat { contract, action });
    }
    match player_passes {
        PlayerPasses::Held => return None,
        PlayerPasses::WhereRecommended => {}
    }
    // The player sees each of their turns before it goes on, even one in which
    // they can do nothing.
    if beginning.own_main_phase_has_come(state) {
        return None;
    }
    if !matches!(state.waiting_for, WaitingFor::Priority { .. }) {
        return None;
    }
    let pass = pass_submission(state, PLAYER)?;
    auto_pass_recommended_for_viewer(state, PLAYER, &legal_actions(state))
        .then_some(Step::PlayerPass(pass))
}

fn stack_ids(state: &GameState) -> Vec<ObjectId> {
    state.stack.iter().map(|entry| entry.id).collect()
}

/// Whether the player should see what a step did before anything more happens:
/// a spell or ability went on the stack or left it, whoever controls it, a
/// creature attacks, or combat damage was dealt. `stack` is the stack before the
/// step.
fn after_step(stack: &[ObjectId], result: &ActionResult) -> Next {
    let shown = result.events.iter().any(|event| match event {
        // Also where it was put there and resolved within the one step.
        GameEvent::StackPushed { .. } | GameEvent::StackResolved { .. } => true,
        GameEvent::AttackersDeclared { attacks, .. } => !attacks.is_empty(),
        GameEvent::DamageDealt {
            is_combat: true, ..
        } => true,
        _ => false,
    });
    let stack_changed = with_installed_state(|state| stack_ids(state) != stack).unwrap_or(true);
    if shown || stack_changed || !result.disposition.is_applied() {
        Next::HandBack
    } else {
        Next::Step
    }
}

#[cfg(test)]
mod tests;
