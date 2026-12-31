//! CR 106.6 + CR 903.8: "When you spend this mana to cast your commander, scry X, where X is the
//! number of times it's been cast from the command zone this game" (Study Hall).

use engine::game::commander::record_commander_cast;
use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, ManaChoice, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaCostShard, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const STUDY_HALL: &str = "{T}: Add {C}.\n{1}, {T}: Add one mana of any color. When you spend this mana to cast your commander, scry X, where X is the number of times it's been cast from the command zone this game.";

struct Board {
    runner: GameRunner,
    commander: ObjectId,
    other: ObjectId,
}

/// P0's {G} commander has been cast `previous` times. Study Hall makes {G}, and there is as much
/// other mana as the commander costs more.
fn board(previous: usize) -> Board {
    let green = || ManaCost::Cost {
        shards: vec![ManaCostShard::Green],
        generic: 0,
    };
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_library_top(P0, &["Forest", "Island", "Swamp", "Plains", "Mountain"]);
    let hall = scenario
        .add_land_from_oracle(P0, "Study Hall", STUDY_HALL)
        .id();
    let commander = scenario
        .add_creature(P0, "Green Commander", 2, 2)
        .with_mana_cost(green())
        .id();
    scenario.with_commander(commander);
    let other = scenario
        .add_creature_to_hand(P0, "Green Creature", 2, 2)
        .with_mana_cost(green())
        .id();
    let mana = (0..1 + 2 * previous)
        .map(|_| ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]))
        .collect();
    scenario.with_mana_pool(P0, mana);
    let mut runner = scenario.build();
    runner.state_mut().format_config.command_zone = true;
    for _ in 0..previous {
        record_commander_cast(runner.state_mut(), commander);
    }
    runner
        .act(GameAction::ActivateAbility {
            source_id: hall,
            ability_index: 1,
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("Study Hall makes a colored mana");
    runner
        .act(GameAction::ChooseManaColor {
            choice: ManaChoice::SingleColor(ManaType::Green),
            count: 1,
        })
        .expect("green");
    Board {
        runner,
        commander,
        other,
    }
}

#[test]
fn study_hall_scries_once_for_each_time_the_commander_was_cast() {
    for (previous, scried) in [(0, 1), (1, 2), (2, 3)] {
        let Board {
            mut runner,
            commander,
            ..
        } = board(previous);
        runner.cast(commander).commit();
        assert_eq!(
            runner.state().stack.len(),
            2,
            "the commander and the trigger"
        );
        runner.resolve_top();
        let WaitingFor::ScryChoice { player: P0, cards } = &runner.state().waiting_for else {
            panic!("P0 scries: {:?}", runner.state().waiting_for);
        };
        assert_eq!(cards.len(), scried, "cast {previous} times before");
    }
}

#[test]
fn study_hall_ignores_another_spell() {
    let Board {
        mut runner, other, ..
    } = board(0);
    runner.cast(other).commit();
    assert_eq!(runner.state().stack.len(), 1, "only the creature spell");
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().objects[&other].zone, Zone::Battlefield);
}
