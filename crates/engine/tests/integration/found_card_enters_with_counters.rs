//! CR 701.23a + CR 122.6: "Search your library for a creature card …, put that card onto the
//! battlefield with an additional +1/+1 counter on it, then shuffle." The found card enters with
//! the counters the sentence names.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const NEOFORM: &str = "As an additional cost to cast this spell, sacrifice a creature.\nSearch your library for a creature card with mana value equal to 1 plus the sacrificed creature's mana value, put that card onto the battlefield with an additional +1/+1 counter on it, then shuffle.";
/// Captain Jean-Luc Picard's last ability at a price a small table can pay.
const PICARD: &str = "{0}: Search your library for a Spacecraft card, put it onto the battlefield with seven charge counters on it, then shuffle.";
/// The counters of a later sentence belong to that sentence.
const TWO_SENTENCES: &str = "Search your library for a creature card, put it onto the battlefield, then shuffle. Put two +1/+1 counters on target creature.";

fn counters(runner: &GameRunner, id: ObjectId, kind: &CounterType) -> u32 {
    runner.state().objects[&id]
        .counters(Reader::Outside)
        .get(kind)
        .copied()
        .unwrap_or(0)
}

/// Passes priority until the search asks, and takes `card`.
fn find(runner: &mut GameRunner, card: ObjectId) {
    for _ in 0..12 {
        match runner.state().waiting_for.clone() {
            WaitingFor::SearchChoice { .. } => {
                runner
                    .act(GameAction::SelectCards { cards: vec![card] })
                    .unwrap();
                runner.advance_until_stack_empty();
                assert_eq!(runner.state().objects[&card].zone, Zone::Battlefield);
                return;
            }
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    panic!("the search asked nothing");
}

#[test]
fn neoform_adds_a_counter_to_the_found_creature() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let warrior = scenario
        .add_creature_to_library_top(P0, "Elvish Warrior", 2, 3)
        .with_mana_cost(ManaCost::generic(2))
        .id();
    let elf = scenario
        .add_creature(P0, "Fyndhorn Elves", 1, 1)
        .with_mana_cost(ManaCost::generic(1))
        .id();
    let neoform = scenario
        .add_spell_to_hand_from_oracle(P0, "Neoform", false, NEOFORM)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.cast(neoform).sacrifice_with(&[elf]).commit();
    find(&mut runner, warrior);
    assert_eq!(counters(&runner, warrior, &CounterType::Plus1Plus1), 1);
    let found = &runner.state().objects[&warrior];
    assert_eq!(
        (
            found.power(Reader::Outside),
            found.toughness(Reader::Outside)
        ),
        (Some(3), Some(4))
    );
}

#[test]
fn picards_spacecraft_arrives_charged() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let picard = scenario
        .add_creature_from_oracle(P0, "Captain Jean-Luc Picard", 4, 4, PICARD)
        .id();
    let ship = scenario
        .add_creature_to_library_top(P0, "Pinnacle Emissary", 3, 3)
        .as_artifact()
        .with_subtypes(vec!["Spacecraft"])
        .id();
    let mut runner = scenario.build();
    runner
        .act(GameAction::ActivateAbility {
            source_id: picard,
            ability_index: 0,
            payment_mode: Default::default(),
        })
        .unwrap();
    find(&mut runner, ship);
    assert_eq!(
        counters(&runner, ship, &CounterType::Generic("charge".to_string())),
        7
    );
}

#[test]
fn a_later_sentences_counters_are_not_the_found_cards() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let warrior = scenario
        .add_creature_to_library_top(P0, "Elvish Warrior", 2, 3)
        .id();
    let elf = scenario.add_creature(P0, "Fyndhorn Elves", 1, 1).id();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Two Sentences", false, TWO_SENTENCES)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.cast(spell).target_object(elf).commit();
    find(&mut runner, warrior);
    assert_eq!(counters(&runner, warrior, &CounterType::Plus1Plus1), 0);
    assert_eq!(counters(&runner, elf, &CounterType::Plus1Plus1), 2);
}
