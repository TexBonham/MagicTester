//! What the programs that play whole games with the bot have in common.

use std::any::Any;

/// The most actions a game may take before its driver gives it up.
pub const DEFAULT_ACTION_CAP: usize = 200_000;

/// Stack size for the thread that actually drives games. Deep AI search
/// recursion (even at Easy difficulty — directly reproduced: every seed tried
/// overflowed the plain main thread's default stack immediately after game
/// start, under this crate's normal release profile) exceeds the platform
/// default. Mirrors the identical fix already established in `duel_suite::run`
/// for the same reason. Playing many games in one process makes this *more*
/// important, not less: more cumulative execution per process is more chances
/// to hit a deep-recursion case, even though no single game's peak depth
/// changes.
pub const GAME_THREAD_STACK_SIZE: usize = 32 << 20;

/// Best-effort extraction of a human-readable message from a `catch_unwind`
/// payload. `panic!`/`unwrap`/`expect` payloads are `&str` or `String` in
/// every case this codebase produces; anything else (a custom `panic_any`
/// payload) falls back to a fixed placeholder rather than failing to report.
pub fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "<non-string panic payload>".to_string()
    }
}
