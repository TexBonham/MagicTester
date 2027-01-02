//! CR 608.2d + CR 608.2h: "Choose first strike, vigilance, or lifelink. Creatures you control gain
//! that ability until end of turn." The answer is fixed as the effect is applied: the creatures keep
//! the ability when its source has left, also when leaving was the cost.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::phase::Phase;

const SKIRMISHER: &str = "Flying\nAt the beginning of each combat, choose first strike, vigilance, or lifelink. Creatures you control gain that ability until end of turn.";
const LINVALA: &str = "Flying\nAt the beginning of combat on your turn, if you have a full party, choose target nonland permanent an opponent controls. Until your next turn, it can't attack or block, and its activated abilities can't be activated.\nSacrifice Linvala: Choose hexproof or indestructible. Creatures you control gain that ability until end of turn.";
const MURDER: &str = "Destroy target creature.";

/// Passes until somebody chooses an ability, and answers with `ability`.
fn choose(runner: &mut GameRunner, ability: &str) {
    for _ in 0..40 {
        let action = match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::DeclareAttackers { .. } => GameAction::DeclareAttackers {
                attacks: vec![],
                bands: vec![],
            },
            WaitingFor::NamedChoice {
                player, options, ..
            } => {
                assert_eq!(player, P0);
                let choice = options
                    .into_iter()
                    .find(|option| option.eq_ignore_ascii_case(ability))
                    .expect("the ability is offered");
                runner.act(GameAction::ChooseOption { choice }).unwrap();
                return;
            }
            other => panic!("unexpected question: {other:?}"),
        };
        runner.act(action).unwrap();
    }
    panic!("nobody chooses");
}

fn has(runner: &GameRunner, id: ObjectId, keyword: Keyword) -> bool {
    runner.state().objects[&id].has_keyword(&keyword)
}

#[test]
fn linvala_is_the_cost_and_the_others_get_it() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PostCombatMain);
    let bear = scenario.add_creature(P0, "Bear", 2, 2).id();
    let foes = scenario.add_creature(P1, "Elk", 3, 3).id();
    let linvala = scenario
        .add_creature_from_oracle(P0, "Linvala", 3, 3, LINVALA)
        .id();
    let mut runner = scenario.build();
    runner.activate(linvala, 0).resolve();
    choose(&mut runner, "Hexproof");
    assert!(has(&runner, bear, Keyword::Hexproof));
    assert!(!has(&runner, foes, Keyword::Hexproof));
    runner.advance_to_phase(Phase::Upkeep);
    assert!(!has(&runner, bear, Keyword::Hexproof), "until end of turn");
}

#[test]
fn a_dead_skirmisher_still_gives_it() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let bear = scenario.add_creature(P0, "Bear", 2, 2).id();
    let skirmisher = scenario
        .add_creature_from_oracle(P0, "Angelic Skirmisher", 4, 4, SKIRMISHER)
        .id();
    let murder = scenario
        .add_spell_to_hand_from_oracle(P0, "Murder", true, MURDER)
        .id();
    let mut runner = scenario.build();
    for _ in 0..10 {
        if !runner.state().stack.is_empty() {
            break;
        }
        runner.act(GameAction::PassPriority).unwrap();
    }
    assert_eq!(runner.state().phase, Phase::BeginCombat);
    drop(runner.cast(murder).target_object(skirmisher).commit());
    choose(&mut runner, "Lifelink");
    assert!(!runner.state().battlefield.contains(&skirmisher));
    assert!(has(&runner, bear, Keyword::Lifelink));
}

/// "Only creatures you control when the ability resolves will gain the chosen ability", and a new
/// choice doesn't change what an earlier one gave.
#[test]
fn each_combat_has_its_own_answer() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let bear = scenario.add_creature(P0, "Bear", 2, 2).id();
    scenario.add_creature_from_oracle(P0, "Angelic Skirmisher", 4, 4, SKIRMISHER);
    let extra = scenario
        .add_spell_to_hand_from_oracle(
            P0,
            "Extra Combat",
            false,
            "After this main phase, there is an additional combat phase followed by an additional main phase.",
        )
        .id();
    let mut runner = scenario.build();
    runner.cast(extra).resolve();
    choose(&mut runner, "Vigilance");
    assert!(has(&runner, bear, Keyword::Vigilance));
    choose(&mut runner, "Lifelink");
    assert!(has(&runner, bear, Keyword::Vigilance));
    assert!(has(&runner, bear, Keyword::Lifelink));
}
