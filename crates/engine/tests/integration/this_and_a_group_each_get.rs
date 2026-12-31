//! CR 115.10a: "Alandra and Drakes you control each get +X/+X": the Drakes are described, not
//! targeted. Every one of them gets the bonus, and Alandra gets it without any Drake, too.

use engine::game::keywords::has_keyword;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::phase::Phase;

const ALANDRA: &str = "Whenever you draw your fifth card each turn, Alandra and Drakes you control each get +X/+X until end of turn, where X is the number of cards in your hand.";
const HAUNTED_ONE: &str = "Commander creatures you own have \"Whenever this creature becomes tapped, it and other creatures you control that share a creature type with it each get +2/+0 and gain undying until end of turn.\"";
const DRAW_FIVE: &str = "Draw five cards.";

fn stats(runner: &GameRunner, id: ObjectId) -> (i32, i32) {
    let object = &runner.state().objects[&id];
    (
        object.power(Reader::Outside).unwrap(),
        object.toughness(Reader::Outside).unwrap(),
    )
}

/// Everything on the stack resolves without a question.
fn settle(runner: &mut GameRunner) {
    for _ in 0..12 {
        match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return,
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            other => panic!("nothing is asked or targeted: {other:?}"),
        }
    }
    panic!("the stack never emptied");
}

#[test]
fn alandra_and_every_drake_grow() {
    for drakes in [0, 2] {
        let mut scenario = GameScenario::new();
        scenario
            .at_phase(Phase::PreCombatMain)
            .with_library_top(P0, &["Island"; 8]);
        let alandra = scenario
            .add_creature_from_oracle(P0, "Alandra, Sky Dreamer", 2, 4, ALANDRA)
            .id();
        let mine: Vec<ObjectId> = (0..drakes)
            .map(|_| {
                scenario
                    .add_creature(P0, "Drake", 2, 2)
                    .with_subtypes(vec!["Drake"])
                    .id()
            })
            .collect();
        let bear = scenario
            .add_creature(P0, "Bear", 2, 2)
            .with_subtypes(vec!["Bear"])
            .id();
        let theirs = scenario
            .add_creature(P1, "Drake", 2, 2)
            .with_subtypes(vec!["Drake"])
            .id();
        let spell = scenario
            .add_spell_to_hand_from_oracle(P0, "Long Study", false, DRAW_FIVE)
            .id();
        let mut runner = scenario.build();
        runner.cast(spell).commit();
        settle(&mut runner);
        assert_eq!(stats(&runner, alandra), (7, 9), "{drakes} Drakes");
        for drake in mine {
            assert_eq!(stats(&runner, drake), (7, 7));
        }
        for other in [bear, theirs] {
            assert_eq!(stats(&runner, other), (2, 2));
        }
    }
}

#[test]
fn haunted_one_reaches_every_creature_of_the_type() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_enchantment_from_oracle(P0, "Haunted One", HAUNTED_ONE);
    let mut wizard = |name| {
        scenario
            .add_creature(P0, name, 2, 2)
            .with_subtypes(vec!["Wizard"])
            .id()
    };
    let [commander, second, third] = ["Leader", "Pupil", "Adept"].map(&mut wizard);
    let bear = scenario
        .add_creature(P0, "Bear", 2, 2)
        .with_subtypes(vec!["Bear"])
        .id();
    let mut runner = scenario.build();
    runner
        .state_mut()
        .objects
        .get_mut(&commander)
        .unwrap()
        .is_commander = true;
    // The scenario knows no list of creature types, which "share a creature type" reads.
    runner.state_mut().all_creature_types = ["Wizard", "Bear"].map(String::from).to_vec();
    engine::game::layers::mark_layers_full(runner.state_mut());
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(commander, engine::game::combat::AttackTarget::Player(P1))])
        .unwrap();
    assert_eq!(runner.state().stack.len(), 1, "the commander became tapped");
    settle(&mut runner);
    for id in [commander, second, third] {
        assert_eq!(stats(&runner, id), (4, 2), "{id:?}");
        assert!(has_keyword(&runner.state().objects[&id], &Keyword::Undying));
    }
    assert_eq!(stats(&runner, bear), (2, 2));
}
