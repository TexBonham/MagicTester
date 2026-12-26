//! Why a card stays in a hand: what a program that watches games asks about the
//! cards that a player didn't play.

use crate::types::game_state::GameState;
use crate::types::identifiers::ObjectId;
use crate::types::mana::{ManaType, ManaUnit};
use crate::types::player::PlayerId;

use super::casting;

/// Why a card in hand isn't being played right now, asked while its owner has
/// priority in their own main phase with an empty stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandCardStatus {
    /// It can be cast or, if it has a land face, played as a land.
    Playable,
    /// Only the mana is missing.
    CannotPay,
    /// No amount of mana would help: it has nothing to target, another of its costs
    /// can't be paid, or the turn's land is already played.
    NoLegalUse,
}

/// More mana of each type than any cost asks for.
const PLENTY: usize = 30;

/// Asks the rules for casting spells and playing lands, and asks them once more for
/// a player with [`PLENTY`] of mana to learn whether it was only the mana.
pub fn hand_card_status(
    state: &GameState,
    player: PlayerId,
    object_id: ObjectId,
) -> HandCardStatus {
    if casting::can_cast_object_now(state, player, object_id)
        || casting::can_play_land_now(state, player, object_id)
    {
        HandCardStatus::Playable
    } else if casting::can_cast_object_now(&with_plenty_of_mana(state, player), player, object_id) {
        HandCardStatus::CannotPay
    } else {
        HandCardStatus::NoLegalUse
    }
}

fn with_plenty_of_mana(state: &GameState, player: PlayerId) -> GameState {
    let mut rich = state.clone();
    if let Some(player) = rich.players.iter_mut().find(|seat| seat.id == player) {
        for mana in ManaType::ALL {
            // Good for every symbol: snow, and from a source of several colors.
            let unit = ManaUnit {
                source_could_produce_two_or_more_colors: true,
                ..ManaUnit::new(mana, ObjectId(0), true, Vec::new())
            };
            for _ in 0..PLENTY {
                player.mana_pool.add(unit.clone());
            }
        }
    }
    rich
}
