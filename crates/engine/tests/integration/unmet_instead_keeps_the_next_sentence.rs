//! CR 608.2c: "Draw X cards. If X is 10 or more, instead shuffle your graveyard into your library,
//! draw X cards, untap up to five lands, and you have no maximum hand size for the rest of the
//! game. / Exile Finale of Revelation." The "instead" replaces the drawing; the last sentence is
//! followed either way.

use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaCostShard, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const FINALE_OF_REVELATION: &str = "Draw X cards. If X is 10 or more, instead shuffle your graveyard into your library, draw X cards, untap up to five lands, and you have no maximum hand size for the rest of the game.\nExile Finale of Revelation.";
const SPIRIT_WATER_REVIVAL: &str = "As an additional cost to cast this spell, you may waterbend {6}. (While paying a waterbend cost, you can tap your artifacts and creatures to help. Each one pays for {1}.)\nDraw two cards. If this spell's additional cost was paid, instead shuffle your graveyard into your library, draw seven cards, and you have no maximum hand size for the rest of the game.\nExile Spirit Water Revival.";

/// Follows every offer with the least it can take, up to an empty stack.
fn settle(runner: &mut GameRunner) {
    for _ in 0..30 {
        let action = match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return,
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::EffectZoneChoice { .. } => GameAction::SelectCards { cards: vec![] },
            WaitingFor::OptionalCostChoice { .. } => GameAction::DecideOptionalCost { index: 1 },
            other => panic!("unexpected prompt {other:?}"),
        };
        runner.act(action).unwrap();
    }
    panic!("the stack never emptied");
}

fn table() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario
        .at_phase(Phase::PreCombatMain)
        .with_library_top(P0, &["Island"; 20])
        .with_graveyard(P0, &["Old"; 3]);
    scenario
}

fn left(runner: &GameRunner, spell: ObjectId) -> (usize, usize, Zone) {
    let state = runner.state();
    (
        state.players[0].hand.len(),
        state.players[0].graveyard.len(),
        state.objects[&spell].zone,
    )
}

#[test]
fn finale_of_revelation_is_exiled_for_every_x() {
    for (x, drawn, graveyard) in [(3, 3, 3), (10, 10, 0)] {
        let mut scenario = table();
        let finale = scenario
            .add_spell_to_hand_from_oracle(P0, "Finale of Revelation", false, FINALE_OF_REVELATION)
            .with_mana_cost(ManaCost::Cost {
                shards: vec![ManaCostShard::X, ManaCostShard::Blue, ManaCostShard::Blue],
                generic: 0,
            })
            .id();
        scenario.with_mana_pool(
            P0,
            vec![ManaUnit::new(ManaType::Blue, ObjectId(0), false, vec![]); x as usize + 2],
        );
        let mut runner = scenario.build();
        runner.cast(finale).x(x).commit();
        settle(&mut runner);
        assert_eq!(
            left(&runner, finale),
            (drawn, graveyard, Zone::Exile),
            "X = {x}"
        );
    }
}

#[test]
fn spirit_water_revival_without_the_waterbending_is_exiled_too() {
    let mut scenario = table();
    let revival = scenario
        .add_spell_to_hand_from_oracle(P0, "Spirit Water Revival", false, SPIRIT_WATER_REVIVAL)
        .id();
    let mut runner = scenario.build();
    runner.cast(revival).decline_optional().commit();
    settle(&mut runner);
    assert_eq!(left(&runner, revival), (2, 3, Zone::Exile));
}
