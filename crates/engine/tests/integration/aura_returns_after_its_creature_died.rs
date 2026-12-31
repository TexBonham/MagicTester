//! CR 400.7f + CR 704.5m: "When enchanted creature dies, return this card to ..." finds the Aura
//! in the graveyard it went to because its creature died (Journey to Eternity, Angelic Destiny,
//! Nurgle's Rot, Endless Evil, Radiant Grace). An Aura that has moved on is a new object and
//! stays where it is.

use engine::database::CardDatabase;
use engine::game::effects::attach::attach_to;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;
use engine::types::PlayerId;

use crate::support::shared_card_db;

const ANGELIC_DESTINY: &str = "Enchant creature\nEnchanted creature gets +4/+4, has flying and first strike, and is an Angel in addition to its other types.\nWhen enchanted creature dies, return this card to its owner's hand.";
const NURGLES_ROT: &str = "Enchant creature an opponent controls\nWhen enchanted creature dies, return this card to its owner's hand and you create a 1/3 black Demon creature token named Plaguebearer of Nurgle.";
const ENDLESS_EVIL: &str = "Enchant creature you control\nAt the beginning of your upkeep, create a token that's a copy of enchanted creature, except the token is 1/1.\nWhen enchanted creature dies, if that creature was a Horror, return this card to its owner's hand.";
const MURDER: &str = "Destroy target creature.";
const DISENCHANT: &str = "Destroy target artifact or enchantment.";
const PURIFY_THE_GRAVE: &str = "Exile target card from a graveyard.\nFlashback {W} (You may cast this card from your graveyard for its flashback cost. Then exile it.)";

fn db() -> &'static CardDatabase {
    shared_card_db().expect("the printed card data is required")
}

fn board() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario
}

fn instant(scenario: &mut GameScenario, name: &str, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, name, true, text)
        .with_mana_cost(ManaCost::generic(0))
        .id()
}

/// P0's Aura on a creature of `host`; both are on the battlefield.
fn aura_on(
    scenario: &mut GameScenario,
    host: PlayerId,
    name: &str,
    text: &str,
    subtype: &str,
) -> (ObjectId, ObjectId) {
    let creature = scenario
        .add_creature(host, "Test Creature", 2, 2)
        .with_subtypes(vec![subtype])
        .id();
    let aura = scenario
        .add_enchantment_from_oracle(P0, name, text)
        .with_subtypes(vec!["Aura"])
        .id();
    (aura, creature)
}

fn zone(runner: &GameRunner, id: ObjectId) -> Zone {
    runner.state().objects[&id].zone
}

/// P0 kills the creature and everything resolves.
fn kill(runner: &mut GameRunner, murder: ObjectId, creature: ObjectId) {
    runner.cast(murder).target_object(creature).resolve();
    runner.advance_until_stack_empty();
    assert!(runner.state().stack.is_empty());
}

#[test]
fn an_aura_returns_to_the_hand_after_its_creature_died() {
    for (name, text, host, subtype, expected) in [
        (
            "Angelic Destiny",
            ANGELIC_DESTINY,
            P0,
            "Soldier",
            Zone::Hand,
        ),
        ("Nurgle's Rot", NURGLES_ROT, P1, "Soldier", Zone::Hand),
        ("Endless Evil", ENDLESS_EVIL, P0, "Horror", Zone::Hand),
        ("Endless Evil", ENDLESS_EVIL, P0, "Soldier", Zone::Graveyard),
    ] {
        let mut scenario = board();
        let (aura, creature) = aura_on(&mut scenario, host, name, text, subtype);
        let murder = instant(&mut scenario, "Murder", MURDER);
        let mut runner = scenario.build();
        attach_to(runner.state_mut(), aura, creature);
        kill(&mut runner, murder, creature);
        assert_eq!(zone(&runner, creature), Zone::Graveyard, "{name}");
        assert_eq!(zone(&runner, aura), expected, "{name} on a {subtype}");
    }
}

/// Ruling: "If Angelic Destiny is no longer in a graveyard when its triggered ability resolves,
/// it won't be returned to its owner's hand."
#[test]
fn an_aura_exiled_in_response_stays_in_exile() {
    let mut scenario = board();
    let (aura, creature) = aura_on(
        &mut scenario,
        P0,
        "Angelic Destiny",
        ANGELIC_DESTINY,
        "Soldier",
    );
    let murder = instant(&mut scenario, "Murder", MURDER);
    let purify = instant(&mut scenario, "Purify the Grave", PURIFY_THE_GRAVE);
    let mut runner = scenario.build();
    attach_to(runner.state_mut(), aura, creature);
    runner.cast(murder).target_object(creature).commit();
    runner.pass_both_players();
    assert_eq!(zone(&runner, aura), Zone::Graveyard);
    assert_eq!(runner.state().stack.len(), 1, "Angelic Destiny triggered");
    runner.cast(purify).target_object(aura).commit();
    runner.resolve_top();
    assert_eq!(zone(&runner, aura), Zone::Exile);
    runner.advance_until_stack_empty();
    assert_eq!(zone(&runner, aura), Zone::Exile);
}

/// The Aura goes alone, its creature lives: nothing triggers.
#[test]
fn a_destroyed_aura_stays_in_the_graveyard() {
    let mut scenario = board();
    let (aura, creature) = aura_on(
        &mut scenario,
        P0,
        "Angelic Destiny",
        ANGELIC_DESTINY,
        "Soldier",
    );
    let disenchant = instant(&mut scenario, "Disenchant", DISENCHANT);
    let mut runner = scenario.build();
    attach_to(runner.state_mut(), aura, creature);
    kill(&mut runner, disenchant, aura);
    assert_eq!(zone(&runner, aura), Zone::Graveyard);
    assert_eq!(zone(&runner, creature), Zone::Battlefield);
}

#[test]
fn journey_to_eternity_brings_back_the_creature_and_becomes_atzal() {
    let mut scenario = board();
    let cadet = scenario.add_real_card(P0, "Eager Cadet", Zone::Battlefield, db());
    let journey = scenario.add_real_card(P0, "Journey to Eternity", Zone::Battlefield, db());
    let murder = instant(&mut scenario, "Murder", MURDER);
    let mut runner = scenario.build();
    attach_to(runner.state_mut(), journey, cadet);
    kill(&mut runner, murder, cadet);
    assert_eq!(zone(&runner, cadet), Zone::Battlefield);
    assert_eq!(zone(&runner, journey), Zone::Battlefield);
    assert_eq!(
        runner.state().objects[&journey].name,
        "Atzal, Cave of Eternity"
    );
}

/// "... transformed under your control attached to target opponent."
#[test]
fn radiant_grace_comes_back_on_the_opponent() {
    let mut scenario = board();
    let cadet = scenario.add_real_card(P0, "Eager Cadet", Zone::Battlefield, db());
    let grace = scenario.add_real_card(P0, "Radiant Grace", Zone::Battlefield, db());
    let murder = instant(&mut scenario, "Murder", MURDER);
    let mut runner = scenario.build();
    attach_to(runner.state_mut(), grace, cadet);
    kill(&mut runner, murder, cadet);
    let object = &runner.state().objects[&grace];
    assert_eq!(object.zone, Zone::Battlefield);
    assert_eq!(object.name, "Radiant Restraints");
    assert_eq!(
        object.attached_to.and_then(|host| host.as_player()),
        Some(P1)
    );
}
