//! CR 701.20a: "Draw a card and reveal it" shows the card that was drawn, not the next one of the
//! library, and "that card" goes on naming it.

use engine::game::combat::AttackTarget;
use engine::game::effects::attach::attach_to;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::events::GameEvent;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const SINDBAD: &str = "{T}: Draw a card and reveal it. If it isn't a land card, discard it.";
const PACT_WEAPON: &str = "As long as this Equipment is attached to a creature, you don't lose the game for having 0 or less life.\nWhenever equipped creature attacks, draw a card and reveal it. The creature gets +X/+X until end of turn and you lose X life, where X is that card's mana value.\nEquip\u{2014}Discard a card.";
const JACE: &str = "Kicker {2}\nWhen Jace enters, if Jace was kicked, create a token that's a copy of Jace, except it's not legendary and its starting loyalty is 1.\n[+1]: Scry 2.\n[0]: Draw a card and reveal it. Remove a number of loyalty counters equal to that card's mana value from Jace.";

/// P0's library from the top: a land or a spell of mana value 4, then a spell of mana value 7.
fn library(scenario: &mut GameScenario, land_on_top: bool) -> [ObjectId; 2] {
    let below = scenario
        .add_creature_to_library_top(P0, "Wurm", 7, 7)
        .with_mana_cost(ManaCost::generic(7))
        .id();
    let top = if land_on_top {
        scenario.add_land_to_library_top(P0, "Reef").id()
    } else {
        scenario
            .add_creature_to_library_top(P0, "Ogre", 4, 4)
            .with_mana_cost(ManaCost::generic(4))
            .id()
    };
    [top, below]
}

/// Lets everything resolve; every card revealed on the way.
fn settle(runner: &mut GameRunner) -> Vec<ObjectId> {
    let mut revealed = Vec::new();
    for _ in 0..40 {
        if runner.state().stack.is_empty() {
            return revealed;
        }
        let result = runner.act(GameAction::PassPriority).unwrap();
        for event in &result.events {
            if let GameEvent::CardsRevealed { card_ids, .. } = event {
                revealed.extend(card_ids.iter().copied());
            }
        }
    }
    panic!("the stack never emptied");
}

fn activate(runner: &mut GameRunner, source: ObjectId, index: usize) -> Vec<ObjectId> {
    runner
        .act(GameAction::ActivateAbility {
            source_id: source,
            ability_index: index,
            payment_mode: Default::default(),
        })
        .unwrap();
    settle(runner)
}

#[test]
fn sindbad_keeps_a_land_and_discards_the_rest() {
    for land in [true, false] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let sindbad = scenario
            .add_creature_from_oracle(P0, "Sindbad", 1, 1, SINDBAD)
            .id();
        let [top, below] = library(&mut scenario, land);
        let mut runner = scenario.build();
        assert_eq!(activate(&mut runner, sindbad, 0), [top]);
        assert_eq!(
            runner.state().objects[&top].zone,
            if land { Zone::Hand } else { Zone::Graveyard }
        );
        assert_eq!(runner.state().objects[&below].zone, Zone::Library);
    }
}

#[test]
fn nothing_is_revealed_when_nothing_is_drawn() {
    let mut scenario = GameScenario::new();
    scenario
        .at_phase(Phase::PreCombatMain)
        .with_cards_in_hand(P0, &["Held"]);
    let sindbad = scenario
        .add_creature_from_oracle(P0, "Sindbad", 1, 1, SINDBAD)
        .id();
    let mut runner = scenario.build();
    runner
        .act(GameAction::ActivateAbility {
            source_id: sindbad,
            ability_index: 0,
            payment_mode: Default::default(),
        })
        .unwrap();
    runner.state_mut().players[0].library.clear();
    assert_eq!(settle(&mut runner), []);
    assert_eq!(
        runner.state().players[0].hand.len(),
        1,
        "nothing to discard"
    );
}

#[test]
fn pact_weapon_counts_the_card_now_in_hand() {
    for (land, x) in [(false, 4), (true, 0)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let knight = scenario.add_creature(P0, "Knight", 2, 2).id();
        let weapon = scenario
            .add_artifact_from_oracle(P0, "Pact Weapon", PACT_WEAPON)
            .with_subtypes(vec!["Equipment"])
            .id();
        let [top, _] = library(&mut scenario, land);
        let mut runner = scenario.build();
        attach_to(runner.state_mut(), weapon, knight);
        runner.advance_to_combat();
        runner
            .declare_attackers(&[(knight, AttackTarget::Player(P1))])
            .unwrap();
        assert_eq!(settle(&mut runner), [top]);
        assert_eq!(runner.state().objects[&top].zone, Zone::Hand);
        assert_eq!(runner.life(P0), 20 - x);
        let attacker = &runner.state().objects[&knight];
        assert_eq!(
            (
                attacker.power(Reader::Outside),
                attacker.toughness(Reader::Outside)
            ),
            (Some(2 + x), Some(2 + x))
        );
    }
}

#[test]
fn jace_loses_loyalty_equal_to_the_card_s_mana_value() {
    for (land, loyalty) in [(false, 1), (true, 5)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let jace = scenario
            .add_planeswalker_from_oracle(P0, "Jace, Mirror Mage", "Jace", 5, JACE)
            .id();
        let [top, _] = library(&mut scenario, land);
        let mut runner = scenario.build();
        assert_eq!(activate(&mut runner, jace, 1), [top]);
        assert_eq!(
            runner.state().objects[&jace].loyalty(Reader::Outside),
            Some(loyalty)
        );
    }
}
