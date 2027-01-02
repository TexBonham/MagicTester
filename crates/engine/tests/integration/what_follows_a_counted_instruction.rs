//! CR 608.2c: "Manifest dread X times, then put X +1/+1 counters on each of those creatures." The
//! count belongs to the first instruction. The second one is followed once, after the last
//! repetition, and "those creatures" are all of them.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::events::GameEvent;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaCostShard, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const ONSLAUGHT: &str = "Manifest dread X times, then put X +1/+1 counters on each of those creatures. (To manifest dread, look at the top two cards of your library, then put one onto the battlefield face down as a 2/2 creature and the other into your graveyard. Turn it face up any time for its mana cost if it's a creature card.)";
const ARGENT_ETCHINGS: &str = "(As this Saga enters and after your draw step, add a lore counter.)\nI — Incubate 2 five times, then transform all Incubator tokens you control.\nII — Creatures you control get +1/+1 and gain double strike until end of turn.\nIII — Destroy all other permanents except for artifacts, lands, and Phyrexians. Exile this Saga, then return it to the battlefield (front face up).";

fn counters(runner: &GameRunner, id: ObjectId) -> u32 {
    runner.state().objects[&id]
        .counters(Reader::Outside)
        .get(&CounterType::Plus1Plus1)
        .copied()
        .unwrap_or(0)
}

#[test]
fn the_counters_come_after_the_last_manifest() {
    for x in [0u32, 1, 3] {
        let mut scenario = GameScenario::new();
        scenario
            .at_phase(Phase::PreCombatMain)
            .with_library_top(P0, &["Deck"; 9])
            .with_mana_pool(
                P0,
                (0..x)
                    .map(|_| ManaUnit::new(ManaType::Green, ObjectId(0), false, vec![]))
                    .collect(),
            );
        let spell = scenario
            .add_spell_to_hand_from_oracle(P0, "Valgavoth's Onslaught", false, ONSLAUGHT)
            .with_mana_cost(ManaCost::Cost {
                shards: vec![ManaCostShard::X],
                generic: 0,
            })
            .id();
        let mut runner = scenario.build();
        runner.cast(spell).x(x).resolve();
        let mut manifested = Vec::new();
        for round in 0..x {
            let WaitingFor::ManifestDreadChoice { cards, .. } = runner.state().waiting_for.clone()
            else {
                panic!("choice {round} of {x}: {:?}", runner.state().waiting_for);
            };
            for &earlier in &manifested {
                assert_eq!(counters(&runner, earlier), 0, "not before the last one");
            }
            runner
                .act(GameAction::SelectCards {
                    cards: vec![cards[0]],
                })
                .unwrap();
            manifested.push(cards[0]);
        }
        assert!(matches!(
            runner.state().waiting_for,
            WaitingFor::Priority { .. }
        ));
        assert_eq!(runner.state().battlefield.len(), x as usize);
        for creature in manifested {
            assert_eq!(counters(&runner, creature), x);
        }
    }
}

#[test]
fn five_incubators_are_made_before_they_all_transform() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let saga = scenario
        .add_enchantment_to_hand_from_oracle(P0, "The Argent Etchings", ARGENT_ETCHINGS)
        .with_subtypes(vec!["Saga"])
        .from_oracle_text(ARGENT_ETCHINGS)
        .id();
    let mut runner = scenario.build();
    drop(runner.cast(saga).commit());
    let mut steps = Vec::new();
    for _ in 0..20 {
        if runner.state().stack.is_empty() {
            break;
        }
        let result = runner.act(GameAction::PassPriority).unwrap();
        steps.extend(result.events.into_iter().filter_map(|event| match event {
            GameEvent::ZoneChanged { object_id, to, .. }
                if object_id != saga && to == Zone::Battlefield =>
            {
                Some("token")
            }
            GameEvent::Transformed { .. } => Some("transformed"),
            _ => None,
        }));
    }
    let expected: Vec<&str> = [["token"; 5], ["transformed"; 5]].concat();
    assert_eq!(steps, expected);
    let phyrexians = runner
        .state()
        .battlefield
        .iter()
        .map(|id| &runner.state().objects[id])
        .filter(|object| object.is_token && object.power(Reader::Outside) == Some(2))
        .count();
    assert_eq!(phyrexians, 5);
}
