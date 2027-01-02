//! CR 608.2d + CR 615.5: "If damage would be dealt to Khârn the Betrayer, prevent that damage and an
//! opponent of your choice gains control of it." With two or more opponents Khârn's controller
//! chooses one of them; with one there is nothing to choose.

use engine::game::combat::AttackTarget;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const KHARN: &str = "Berzerker — Khârn the Betrayer attacks or blocks each combat if able.\nSigil of Corruption — When you lose control of Khârn the Betrayer, draw two cards.\nThe Betrayer — If damage would be dealt to Khârn the Betrayer, prevent that damage and an opponent of your choice gains control of it.";
const BOLT: &str = "Lightning Bolt deals 3 damage to any target.";
const TWICE: &str =
    "Twice Bolt deals 1 damage to target creature. Twice Bolt deals 1 damage to that creature.";
const P2: PlayerId = PlayerId(2);

/// `players` players; Khârn is P0's, and P0 holds this instant. Everybody has a library.
fn table(players: u8, spell: (&str, &str)) -> (GameScenario, ObjectId, ObjectId) {
    let mut scenario = GameScenario::new_n_player(players, 5);
    scenario.at_phase(Phase::PreCombatMain);
    for seat in 0..players {
        for _ in 0..6 {
            scenario.add_card_to_library_top(PlayerId(seat), "Deck");
        }
    }
    let kharn = scenario
        .add_creature_from_oracle(P0, "Khârn the Betrayer", 5, 1, KHARN)
        .id();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, spell.0, true, spell.1)
        .id();
    (scenario, kharn, spell)
}

/// Answers `chooser`'s question with `chosen`.
fn choose(runner: &mut GameRunner, chooser: PlayerId, chosen: PlayerId) {
    let WaitingFor::NamedChoice {
        player, options, ..
    } = runner.state().waiting_for.clone()
    else {
        panic!("{chooser:?} chooses: {:?}", runner.state().waiting_for);
    };
    assert_eq!(player, chooser);
    assert_eq!(options.len(), 2, "{options:?}");
    runner
        .act(GameAction::ChooseOption {
            choice: chosen.0.to_string(),
        })
        .unwrap();
}

fn hand(runner: &GameRunner, player: PlayerId) -> usize {
    runner.state().players[usize::from(player.0)].hand.len()
}

#[test]
fn you_choose_who_gets_it() {
    let (scenario, kharn, bolt) = table(3, ("Lightning Bolt", BOLT));
    let mut runner = scenario.build();
    runner.cast(bolt).target_object(kharn).resolve();
    choose(&mut runner, P0, P2);
    let object = &runner.state().objects[&kharn];
    assert_eq!((object.zone, object.controller), (Zone::Battlefield, P2));
    assert_eq!(object.damage_marked(Reader::Outside), 0);
    runner.advance_until_stack_empty();
    assert_eq!(hand(&runner, P0), 2, "you lost control of it");
}

#[test]
fn a_single_opponent_gets_it_without_a_question() {
    let (scenario, kharn, bolt) = table(2, ("Lightning Bolt", BOLT));
    let mut runner = scenario.build();
    runner.cast(bolt).target_object(kharn).resolve();
    runner.advance_until_stack_empty();
    assert!(matches!(
        runner.state().waiting_for,
        WaitingFor::Priority { .. }
    ));
    assert_eq!(runner.state().objects[&kharn].controller, P1);
    assert_eq!(hand(&runner, P0), 2);
}

/// Ruling: "a new player gains control of it each time", and each of them then chooses among the
/// opponents they have.
#[test]
fn damage_twice_changes_hands_twice() {
    let (scenario, kharn, spell) = table(3, ("Twice Bolt", TWICE));
    let mut runner = scenario.build();
    runner.cast(spell).target_object(kharn).resolve();
    choose(&mut runner, P0, P1);
    assert_eq!(runner.state().objects[&kharn].controller, P1);
    choose(&mut runner, P1, P2);
    assert_eq!(runner.state().objects[&kharn].controller, P2);
    runner.advance_until_stack_empty();
    assert_eq!((hand(&runner, P0), hand(&runner, P1)), (2, 2));
}

#[test]
fn combat_goes_on_behind_the_choice() {
    let (mut scenario, kharn, _) = table(3, ("Lightning Bolt", BOLT));
    let blocker = scenario.add_creature(P1, "Elk", 3, 3).id();
    let other = scenario.add_creature(P0, "Bear", 2, 2).id();
    let mut runner = scenario.build();
    runner.advance_to_combat();
    runner
        .declare_attackers(&[
            (kharn, AttackTarget::Player(P1)),
            (other, AttackTarget::Player(P2)),
        ])
        .unwrap();
    for _ in 0..30 {
        match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } => runner.act(GameAction::PassPriority).unwrap(),
            WaitingFor::DeclareBlockers { player, .. } => runner
                .act(GameAction::DeclareBlockers {
                    assignments: if player == P1 {
                        vec![(blocker, kharn)]
                    } else {
                        vec![]
                    },
                })
                .unwrap(),
            _ => break,
        };
    }
    choose(&mut runner, P0, P2);
    let state = runner.state();
    assert_eq!(state.objects[&kharn].controller, P2);
    assert_eq!(state.objects[&blocker].zone, Zone::Graveyard);
    assert_eq!(state.players[2].life, 18, "the bear's damage is dealt, too");
}
