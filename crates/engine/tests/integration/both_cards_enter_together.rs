//! CR 608.2c: "Exile up to one target creature you own, then search your library for a basic land
//! card. Put both cards onto the battlefield under your control, then shuffle." The last sentence
//! is one instruction: the land and the creature enter at the same time, so the creature sees the
//! land enter.

use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const BOTH: &str = "Exile up to one target creature you own, then search your library for a basic land card. Put both cards onto the battlefield under your control, then shuffle.";
const LANDFALL: &str = "Landfall — Whenever a land you control enters, you gain 1 life.";

struct Table {
    runner: GameRunner,
    guest: ObjectId,
    forest: Option<ObjectId>,
}

/// P0 casts the spell at its creature with landfall, or at nothing.
fn cast(blink: bool, forest: bool, token: bool) -> Table {
    let mut scenario = GameScenario::new();
    scenario
        .at_phase(Phase::PreCombatMain)
        .with_library_top(P0, &["Rest", "Rest"]);
    let forest = forest.then(|| {
        scenario
            .add_land_to_library_top(P0, "Forest")
            .as_basic()
            .with_subtypes(vec!["Forest"])
            .id()
    });
    let guest = scenario
        .add_creature_from_oracle(P0, "Guest", 1, 1, LANDFALL)
        .id();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Homeward March", false, BOTH)
        .id();
    let mut runner = scenario.build();
    runner.state_mut().objects.get_mut(&guest).unwrap().is_token = token;
    let targets: Vec<ObjectId> = blink.then_some(guest).into_iter().collect();
    runner.cast(spell).target_objects(&targets).commit();
    for _ in 0..20 {
        let action = match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => {
                return Table {
                    runner,
                    guest,
                    forest,
                };
            }
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::SearchChoice { cards, .. } => GameAction::SelectCards { cards },
            other => panic!("unexpected prompt {other:?}"),
        };
        runner.act(action).unwrap();
    }
    panic!("the spell never resolved");
}

fn zone(runner: &GameRunner, id: ObjectId) -> Zone {
    runner.state().objects[&id].zone
}

#[test]
fn the_creature_comes_back_with_the_land_and_sees_it() {
    let table = cast(true, true, false);
    assert_eq!(zone(&table.runner, table.guest), Zone::Battlefield);
    assert_eq!(
        zone(&table.runner, table.forest.unwrap()),
        Zone::Battlefield
    );
    assert_eq!(table.runner.life(P0), 21, "landfall once");
    assert_eq!(table.runner.state().players[0].library.len(), 2);
}

#[test]
fn without_a_target_only_the_land_comes() {
    let table = cast(false, true, false);
    assert_eq!(zone(&table.runner, table.guest), Zone::Battlefield);
    assert_eq!(
        zone(&table.runner, table.forest.unwrap()),
        Zone::Battlefield
    );
    assert_eq!(table.runner.life(P0), 21);
}

#[test]
fn without_a_land_to_find_the_creature_comes_back() {
    let table = cast(true, false, false);
    assert_eq!(zone(&table.runner, table.guest), Zone::Battlefield);
    assert_eq!(table.runner.life(P0), 20);
}

#[test]
fn a_token_stays_away() {
    let table = cast(true, true, true);
    assert!(!table.runner.state().battlefield.contains(&table.guest));
    assert_eq!(
        zone(&table.runner, table.forest.unwrap()),
        Zone::Battlefield
    );
}
