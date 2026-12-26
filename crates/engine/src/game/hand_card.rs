//! Why a card stays in a hand: what a program that watches games asks about the
//! cards that a player didn't play.

use crate::types::game_state::GameState;
use crate::types::identifiers::ObjectId;
use crate::types::mana::{ManaType, ManaUnit};
use crate::types::player::PlayerId;

use super::casting;

/// Why a card in hand isn't being cast right now, asked while its owner has
/// priority in their own main phase with an empty stack. Whether a card can be
/// played as a land is a question for [`casting::can_play_land_now`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandCardStatus {
    /// It can be cast, an X of its cost being 1 or more.
    Playable,
    /// Only the mana is missing.
    CannotPay,
    /// No amount of mana would help: it has nothing to target, another of its costs
    /// can't be paid, or it is a land.
    NoLegalUse,
}

/// More mana of each type than any cost asks for.
const PLENTY: usize = 30;

/// Asks the rules for casting spells, and asks them once more for a player with
/// [`PLENTY`] of mana to learn whether it was only the mana.
pub fn hand_card_status(
    state: &GameState,
    player: PlayerId,
    object_id: ObjectId,
) -> HandCardStatus {
    if can_cast_from_hand(state, player, object_id) {
        HandCardStatus::Playable
    } else if can_cast_from_hand(&with_plenty_of_mana(state, player), player, object_id) {
        HandCardStatus::CannotPay
    } else {
        HandCardStatus::NoLegalUse
    }
}

/// Whether the card can be cast for some effect. With an X of 0, which the rules allow
/// as well, a spell does next to nothing.
pub fn can_cast_from_hand(state: &GameState, player: PlayerId, object_id: ObjectId) -> bool {
    let has_x = state
        .objects
        .get(&object_id)
        .is_some_and(|object| object.mana_cost.has_x());
    if !has_x {
        return casting::can_cast_object_now(state, player, object_id);
    }
    let mut with_x_of_one = state.clone();
    if let Some(object) = with_x_of_one.objects.get_mut(&object_id) {
        object.mana_cost.concretize_x(1);
    }
    casting::can_cast_object_now(&with_x_of_one, player, object_id)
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
