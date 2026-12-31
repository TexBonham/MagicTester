//! "If you sacrificed a creature this way, you may return another permanent card from your
//! graveyard": not the one that was just sacrificed (ruling on both cards).

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const RISE_OF_THE_WITCH_KING: &str = "Each player sacrifices a creature of their choice. If you sacrificed a creature this way, you may return another permanent card from your graveyard to the battlefield.";
const DEADLY_BREW: &str = "Each player sacrifices a creature or planeswalker of their choice. If you sacrificed a permanent this way, you may return another permanent card from your graveyard to your hand.";

struct Table {
    runner: GameRunner,
    sacrificed: ObjectId,
    in_graveyard: [ObjectId; 2],
}

/// Casts the spell with one creature on each side and two permanent cards in the graveyard, up to
/// the choice of the card to return.
fn cast(name: &str, text: &str) -> (Table, Vec<ObjectId>) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let sacrificed = scenario.add_creature(P0, "Eager Cadet", 1, 1).id();
    scenario.add_creature(P1, "Hill Giant", 3, 3);
    let in_graveyard = [
        scenario
            .add_creature_to_graveyard(P0, "Centaur Courser", 3, 3)
            .id(),
        scenario.add_artifact_to_graveyard(P0, "Rod of Ruin").id(),
    ];
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, name, false, text)
        .id();
    let mut runner = scenario.build();
    runner.cast(spell).commit();
    for _ in 0..12 {
        let action = match &runner.state().waiting_for {
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::OptionalEffectChoice { .. } => {
                GameAction::DecideOptionalEffect { accept: true }
            }
            _ => break,
        };
        runner.act(action).unwrap();
    }
    let WaitingFor::EffectZoneChoice { cards, .. } = &runner.state().waiting_for else {
        panic!("a card is chosen: {:?}", runner.state().waiting_for);
    };
    let offered = cards.to_vec();
    (
        Table {
            runner,
            sacrificed,
            in_graveyard,
        },
        offered,
    )
}

#[test]
fn the_sacrificed_creature_does_not_come_straight_back() {
    let (mut table, offered) = cast("Rise of the Witch-king", RISE_OF_THE_WITCH_KING);
    assert_eq!(
        table.runner.state().objects[&table.sacrificed].zone,
        Zone::Graveyard
    );
    assert_eq!(offered, table.in_graveyard);
    let [returned, _] = table.in_graveyard;
    table
        .runner
        .act(GameAction::SelectCards {
            cards: vec![returned],
        })
        .unwrap();
    assert_eq!(
        table.runner.state().objects[&returned].zone,
        Zone::Battlefield
    );
}

#[test]
fn the_sacrificed_permanent_does_not_return_to_the_hand() {
    let (table, offered) = cast("Deadly Brew", DEADLY_BREW);
    assert_eq!(offered, table.in_graveyard);
}
