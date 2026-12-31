//! "Has all activated abilities of all creatures your opponents control. You may spend mana as
//! though it were mana of any color to activate those abilities." (Drana and Linvala)

use engine::ai_support::legal_actions;
use engine::game::layers::flush_layers;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::CastPaymentMode;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaType, ManaUnit};
use engine::types::phase::Phase;

use crate::support::deck_play::{activate, Answers};

const DRANA_AND_LINVALA: &str = "Flying, vigilance\nActivated abilities of creatures your opponents control can't be activated.\nDrana and Linvala has all activated abilities of all creatures your opponents control. You may spend mana as though it were mana of any color to activate those abilities.";
const PRODIGAL_SORCERER: &str = "{T}: This creature deals 1 damage to any target.";
const SHIVAN_HELLKITE: &str = "Flying\n{1}{R}: This creature deals 1 damage to any target.";

fn activation(source: ObjectId, index: usize) -> GameAction {
    GameAction::ActivateAbility {
        source_id: source,
        ability_index: index,
        payment_mode: CastPaymentMode::Auto,
    }
}

fn accepts(runner: &GameRunner, action: GameAction) -> bool {
    GameRunner::from_state(runner.state().clone())
        .act(action)
        .is_ok()
}

struct Board {
    runner: GameRunner,
    host: ObjectId,
    mine: ObjectId,
    foes: [ObjectId; 2],
}

/// Player 0 has blue mana only, a Hellkite and `host`; player 1 has a Sorcerer and a Hellkite.
fn board(host: &str, text: &str) -> Board {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let host = scenario.add_creature_from_oracle(P0, host, 3, 4, text).id();
    let mine = scenario
        .add_creature_from_oracle(P0, "Shivan Hellkite", 5, 5, SHIVAN_HELLKITE)
        .id();
    let foes = [
        scenario
            .add_creature_from_oracle(P1, "Prodigal Sorcerer", 1, 1, PRODIGAL_SORCERER)
            .id(),
        scenario
            .add_creature_from_oracle(P1, "Shivan Hellkite", 5, 5, SHIVAN_HELLKITE)
            .id(),
    ];
    let blue = ManaUnit::new(ManaType::Blue, ObjectId(0), false, vec![]);
    scenario.with_mana_pool(P0, vec![blue; 4]);
    let mut runner = scenario.build();
    flush_layers(runner.state_mut());
    Board {
        runner,
        host,
        mine,
        foes,
    }
}

/// CR 609.4b: red is paid with blue for the borrowed ability alone.
#[test]
fn drana_and_linvala_uses_the_opponents_abilities_with_any_mana() {
    let Board {
        mut runner,
        host,
        mine,
        ..
    } = board("Drana and Linvala", DRANA_AND_LINVALA);
    assert_eq!(runner.state().objects[&host].abilities.len(), 2);
    let offered = legal_actions(runner.state());
    assert!(offered.contains(&activation(host, 1)));
    assert!(!offered.contains(&activation(mine, 0)));
    // The Hellkite's ability twice, then the Sorcerer's, which taps her.
    for (index, life) in [(1, 19), (1, 18), (0, 17)] {
        let mut answers = Answers {
            targets: vec![TargetRef::Player(P1)],
            ..Answers::default()
        };
        activate(&mut runner, host, index, &mut answers);
        assert_eq!(runner.life(P1), life);
    }
    assert!(runner.state().objects[&host].tapped);
    assert_eq!(runner.state().players[0].mana_pool.total(), 0);
}

/// CR 602.5: the opponent can't use what she took.
#[test]
fn the_opponent_cant_use_them() {
    for (host, text, usable) in [
        ("Drana and Linvala", DRANA_AND_LINVALA, false),
        ("Hill Giant", "", true),
    ] {
        let Board {
            mut runner, foes, ..
        } = board(host, text);
        runner
            .act(GameAction::PassPriority)
            .expect("player 1 may act");
        assert_eq!(runner.state().waiting_for.acting_player(), Some(P1));
        assert_eq!(accepts(&runner, activation(foes[0], 0)), usable, "{host}");
    }
}
