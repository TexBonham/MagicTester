//! CR 601.2d + CR 608.2c: "deals X damage divided as you choose among up to two target creatures.
//! If X is 6 or more, [it] deals twice X damage divided as you choose among them instead." Twice X
//! is what the caster divides, and each target gets its share of it.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaCostShard, ManaType, ManaUnit};
use engine::types::phase::Phase;

const SMASHING: &str = "Rolling Rubble deals X damage divided as you choose among up to two target creatures and/or planeswalkers. If X is 6 or more, Rolling Rubble deals twice X damage divided as you choose among them instead.";

/// Casts the spell for `x` at two creatures and divides as given. Returns the damage on each.
fn cast(x: u32, total: u32, shares: [u32; 2], one_leaves: bool) -> [u32; 2] {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain).with_mana_pool(
        P0,
        vec![ManaUnit::new(ManaType::Red, ObjectId(0), false, vec![]); x as usize + 1],
    );
    let targets = ["Wall", "Rampart"].map(|name| scenario.add_creature(P1, name, 0, 30).id());
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Rolling Rubble", false, SMASHING)
        .with_mana_cost(ManaCost::Cost {
            shards: vec![ManaCostShard::X, ManaCostShard::Red],
            generic: 0,
        })
        .id();
    let mut runner: GameRunner = scenario.build();
    let split: Vec<(TargetRef, u32)> = targets
        .iter()
        .map(|id| TargetRef::Object(*id))
        .zip(shares)
        .collect();
    let card_id = runner.state().objects[&spell].card_id;
    runner
        .act(GameAction::CastSpell {
            object_id: spell,
            card_id,
            targets: vec![],
            payment_mode: Default::default(),
        })
        .unwrap();
    for _ in 0..8 {
        let action = match runner.state().waiting_for.clone() {
            WaitingFor::ChooseXValue { .. } => GameAction::ChooseX { value: x },
            WaitingFor::TargetSelection { .. } => GameAction::SelectTargets {
                targets: targets.map(TargetRef::Object).to_vec(),
            },
            WaitingFor::ManaPayment { .. } => GameAction::PassPriority,
            WaitingFor::DistributeAmong { total: asked, .. } => {
                assert_eq!(asked, total, "X = {x}");
                GameAction::DistributeAmong {
                    distribution: split.clone(),
                }
            }
            WaitingFor::Priority { .. } => break,
            other => panic!("unexpected prompt {other:?}"),
        };
        runner.act(action).unwrap();
    }
    assert_eq!(runner.state().stack.len(), 1, "the spell is cast");
    if one_leaves {
        let gone = runner.state_mut().objects.get_mut(&targets[0]).unwrap();
        gone.keywords.push(engine::types::keywords::Keyword::Shroud);
        gone.base_keywords
            .push(engine::types::keywords::Keyword::Shroud);
    }
    runner.advance_until_stack_empty();
    targets.map(|id| runner.state().objects[&id].damage_marked(Reader::Outside))
}

#[test]
fn twice_x_is_divided_for_a_large_x() {
    assert_eq!(cast(6, 12, [5, 7], false), [5, 7]);
}

#[test]
fn x_is_divided_for_a_small_x() {
    assert_eq!(cast(5, 5, [2, 3], false), [2, 3]);
}

/// The share of a target that has become illegal isn't dealt to the other one.
#[test]
fn an_illegal_targets_share_is_lost() {
    assert_eq!(cast(6, 12, [5, 7], true), [0, 7]);
}
