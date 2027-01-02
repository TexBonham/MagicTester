//! "You may cast your commander from the command zone without paying its mana cost. (You still pay any
//! additional costs.)": it is cast while the ability resolves, and the commander tax is paid.

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{settle, zone, Answers};

const GEODE_GOLEM: &str = "Trample\nWhenever this creature deals combat damage to a player, you may cast your commander from the command zone without paying its mana cost. (You still pay any additional costs.)";

/// Geode Golem hits P1 while P0's commander, a card for {4}{G}{G} that was cast `casts` times
/// before, waits in the command zone and P0 has `lands` untapped lands.
fn golem_hits(casts: u32, lands: usize, commander_there: bool) -> (GameRunner, ObjectId, Answers) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for _ in 0..lands {
        scenario.add_basic_land(P0, ManaColor::Green);
    }
    let golem = scenario
        .add_creature_from_oracle(P0, "Geode Golem", 5, 3, GEODE_GOLEM)
        .id();
    let commander = scenario
        .add_creature_to_hand(P0, "Baru, Fist of Krosa", 4, 4)
        .as_legendary()
        .with_mana_cost(ManaCost::Cost {
            shards: vec![ManaCostShard::Green; 2],
            generic: 4,
        })
        .id();
    if commander_there {
        scenario.with_commander(commander);
    }
    let mut runner = scenario.build();
    let state = runner.state_mut();
    state.format_config.command_zone = true;
    if casts > 0 {
        state.commander_cast_count.insert(commander, casts);
    }
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(golem, AttackTarget::Player(P1))])
        .expect("the attack");
    let mut answers = Answers {
        accept: true,
        picks: vec![commander],
        ..Answers::default()
    };
    for _ in 0..40 {
        if runner.life(P1) < 20 {
            break;
        }
        let action = match &runner.state().waiting_for {
            WaitingFor::DeclareBlockers { .. } => GameAction::DeclareBlockers {
                assignments: vec![],
            },
            _ => GameAction::PassPriority,
        };
        runner.act(action).expect("combat goes on");
    }
    assert_eq!(runner.life(P1), 15);
    settle(&mut runner, &mut answers);
    (runner, commander, answers)
}

fn untapped_lands(runner: &GameRunner) -> usize {
    let state = runner.state();
    let lands = state.battlefield.iter().map(|id| &state.objects[id]);
    lands
        .filter(|object| object.name == "Forest" && !object.tapped)
        .count()
}

#[test]
fn the_commander_is_cast_for_its_tax_only() {
    for (casts, lands, left) in [(0, 0, 0), (1, 3, 1)] {
        let (runner, commander, _) = golem_hits(casts, lands, true);
        assert_eq!(
            zone(&runner, commander),
            Zone::Battlefield,
            "{casts} casts before"
        );
        assert_eq!(untapped_lands(&runner), left);
        assert_eq!(runner.state().commander_cast_count[&commander], casts + 1);
    }
}

#[test]
fn nothing_is_asked_when_the_tax_is_too_high_or_no_commander_is_there() {
    let (runner, commander, answers) = golem_hits(1, 1, true);
    assert_eq!(zone(&runner, commander), Zone::Command);
    assert!(answers.asked.is_empty(), "{:?}", answers.asked);

    let (runner, commander, answers) = golem_hits(0, 6, false);
    assert_eq!(zone(&runner, commander), Zone::Hand);
    assert!(answers.asked.is_empty(), "{:?}", answers.asked);
}
