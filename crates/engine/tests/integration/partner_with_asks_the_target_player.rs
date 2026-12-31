//! CR 702.124j + CR 608.2d: "Partner with Alphinaud Leveilleur (When this creature enters, target
//! player may put Alphinaud Leveilleur into their hand from their library, then shuffle.)" The
//! targeted player decides, not the creature's controller.

use engine::game::scenario::{GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const ALISAIE: &str = "Partner with Alphinaud Leveilleur (When this creature enters, target player may put Alphinaud Leveilleur into their hand from their library, then shuffle.)\nFirst strike\nDualcast — The second spell you cast each turn costs {2} less to cast.";

/// Alisaie enters under P0 and `target` is targeted. Returns who was asked, in order, when
/// everybody says yes, and where the two Alphinauds are.
fn enter(target: PlayerId, accept: bool) -> (Vec<(PlayerId, &'static str)>, [Zone; 2]) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let partners = [P0, P1].map(|player| {
        scenario.with_library_top(player, &["Forest", "Forest"]);
        scenario
            .add_creature_to_library_top(player, "Alphinaud Leveilleur", 3, 2)
            .id()
    });
    let alisaie = scenario
        .add_creature_to_hand(P0, "Alisaie Leveilleur", 3, 2)
        .from_oracle_text_with_keywords(&["Partner:Alphinaud Leveilleur", "First strike"], ALISAIE)
        .id();
    let mut runner = scenario.build();
    runner.cast(alisaie).commit();
    let mut asked = Vec::new();
    for _ in 0..20 {
        match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => {
                let state = runner.state();
                return (asked, partners.map(|id| state.objects[&id].zone));
            }
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            WaitingFor::TriggerTargetSelection { player, .. } => {
                assert_eq!(player, P0, "the controller targets");
                runner
                    .act(GameAction::SelectTargets {
                        targets: vec![TargetRef::Player(target)],
                    })
                    .unwrap();
            }
            WaitingFor::OptionalEffectChoice { player, .. } => {
                asked.push((player, "may"));
                runner
                    .act(GameAction::DecideOptionalEffect { accept })
                    .unwrap();
            }
            WaitingFor::SearchChoice { player, cards, .. } => {
                asked.push((player, "search"));
                runner.act(GameAction::SelectCards { cards }).unwrap();
            }
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    panic!("the trigger never resolved");
}

#[test]
fn the_targeted_opponent_decides_and_searches() {
    let (asked, zones) = enter(P1, true);
    assert_eq!(asked, [(P1, "may"), (P1, "search")]);
    assert_eq!(zones, [Zone::Library, Zone::Hand]);
}

#[test]
fn a_refusal_of_the_targeted_opponent_stands() {
    let (asked, zones) = enter(P1, false);
    assert_eq!(asked, [(P1, "may")]);
    assert_eq!(zones, [Zone::Library, Zone::Library]);
}

#[test]
fn targeting_yourself_asks_you() {
    let (asked, zones) = enter(P0, true);
    assert_eq!(asked, [(P0, "may"), (P0, "search")]);
    assert_eq!(zones, [Zone::Hand, Zone::Library]);
}
