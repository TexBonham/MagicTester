//! Sorcerer Class, level 2: "Creatures you control have "{T}: Add {U} or {R}. Spend this mana only
//! to cast an instant or sorcery spell or to gain a Class level."" The mana could pay for anything.

use engine::ai_support::legal_actions;
use engine::game::scenario::{GameRunner, P0};
use engine::types::actions::GameAction;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaCostShard, ManaType};

use crate::support::deck_play::{activate, can_cast, tap_for_mana, Answers, Table};

const SORCERER_CLASS: &str = "(Gain the next level as a sorcery to add its ability.)\nWhen this Class enters, draw two cards, then discard two cards.\n{U}{R}: Level 2\nCreatures you control have \"{T}: Add {U} or {R}. Spend this mana only to cast an instant or sorcery spell or to gain a Class level.\"\n{3}{U}{R}: Level 3\nWhenever you cast an instant or sorcery spell, that spell deals damage to each opponent equal to the number of instant and sorcery spells you've cast this turn.";
const FIREBREATHER: &str = "{R}: This creature gets +1/+0 until end of turn.";

fn can_activate(runner: &GameRunner, source: ObjectId, index: usize) -> bool {
    legal_actions(runner.state()).iter().any(|action| {
        matches!(
            action,
            GameAction::ActivateAbility {
                source_id,
                ability_index,
                ..
            } if *source_id == source && *ability_index == index
        )
    })
}

#[test]
fn the_mana_pays_for_instants_sorceries_and_class_levels() {
    let mut table = Table::new(2);
    let class = table
        .scenario
        .add_creature(P0, "Sorcerer Class", 0, 0)
        .as_enchantment()
        .with_subtypes(vec!["Class"])
        .from_oracle_text(SORCERER_CLASS)
        .id();
    let creatures: Vec<ObjectId> = (0..5)
        .map(|_| {
            table
                .scenario
                .add_creature_from_oracle(P0, "Flamekin Brawler", 0, 2, FIREBREATHER)
                .id()
        })
        .collect();
    let shock = table.hand(P0, "Shock");
    let piker = table
        .scenario
        .add_spell_to_hand(P0, "Goblin Piker", false)
        .as_creature()
        .with_mana_cost(ManaCost::Cost {
            shards: vec![ManaCostShard::Red],
            generic: 0,
        })
        .id();
    table.mana(P0, &[(ManaType::Blue, 1), (ManaType::Red, 1)]);
    let mut runner = table.start();
    runner
        .state_mut()
        .objects
        .get_mut(&class)
        .unwrap()
        .class_level = Some(1);
    activate(&mut runner, class, 0, &mut Answers::default());
    assert_eq!(runner.state().objects[&class].class_level, Some(2));

    let (last, others) = creatures.split_last().unwrap();
    for creature in others {
        tap_for_mana(&mut runner, *creature, Some(ManaType::Red));
    }
    assert!(can_cast(&runner, shock), "an instant");
    assert!(!can_cast(&runner, piker), "a creature spell");
    assert!(
        !can_activate(&runner, *last, 0),
        "an ability that isn't a level ability"
    );
    tap_for_mana(&mut runner, *last, Some(ManaType::Blue));
    assert!(can_activate(&runner, class, 1), "{{3}}{{U}}{{R}}: Level 3");
    activate(&mut runner, class, 1, &mut Answers::default());
    assert_eq!(runner.state().objects[&class].class_level, Some(3));
}
