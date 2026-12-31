//! CR 603.2d + CR 608.2h: "If a triggered ability of a creature you control with power 2 or less
//! triggers, that ability triggers an additional time" judges the creature as it was on the
//! battlefield, also when the ability triggers because it died (Delney, Roaming Throne,
//! Wizard's Staff). A creature card in the graveyard is no creature you control.

use engine::game::effects::attach::attach_to;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::ChosenAttribute;
use engine::types::actions::GameAction;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;
use engine::types::PlayerId;

const DELNEY: &str = "Creatures you control with power 2 or less can't be blocked by creatures with power 3 or greater.\nIf a triggered ability of a creature you control with power 2 or less triggers, that ability triggers an additional time.";
const ROAMING_THRONE: &str = "Ward {2}\nAs this creature enters, choose a creature type.\nThis creature is the chosen type in addition to its other types.\nIf a triggered ability of another creature you control of the chosen type triggers, it triggers an additional time.";
const WIZARDS_STAFF: &str = "Equipped creature has prowess. (Whenever its controller casts a noncreature spell, that creature gets +1/+1 until end of turn.)\nIf a triggered ability of equipped creature triggers, that ability triggers an additional time.\nEquip Wizard {1}\nEquip {3}";
const TEYSA: &str = "If a creature dying causes a triggered ability of a permanent you control to trigger, that ability triggers an additional time.\nCreature tokens you control have vigilance and lifelink.";
const FERAL_PROWLER: &str = "When this creature dies, draw a card.";
const BLOODGHAST: &str = "This creature can't block.\nThis creature has haste as long as an opponent has 10 or less life.\nLandfall — Whenever a land you control enters, you may return this card from your graveyard to the battlefield.";
const ACT_OF_TREASON: &str = "Gain control of target creature until end of turn. Untap that creature. It gains haste until end of turn. (It can attack and {T} this turn.)";
const MURDER: &str = "Destroy target creature.";

fn board() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Library Card"; 6]);
    }
    scenario
}

fn spell(scenario: &mut GameScenario, name: &str, instant: bool, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, name, instant, text)
        .with_mana_cost(ManaCost::generic(0))
        .id()
}

fn prowler(scenario: &mut GameScenario, player: PlayerId, counters: u32) -> ObjectId {
    scenario
        .add_creature_from_oracle(player, "Feral Prowler", 1, 3, FERAL_PROWLER)
        .with_subtypes(vec!["Cat"])
        .with_plus_counters(counters)
        .id()
}

fn throne_naming(scenario: &mut GameScenario, chosen: &str) -> (ObjectId, ChosenAttribute) {
    let throne = scenario
        .add_creature_from_oracle(P0, "Roaming Throne", 4, 4, ROAMING_THRONE)
        .id();
    (throne, ChosenAttribute::CreatureType(chosen.to_string()))
}

fn choose(runner: &mut GameRunner, (throne, chosen): (ObjectId, ChosenAttribute)) {
    runner
        .state_mut()
        .objects
        .get_mut(&throne)
        .expect("the Throne")
        .chosen_attributes
        .push(chosen);
}

/// P0 casts Murder on `creature` and resolves everything. Returns the cards P0 drew.
fn cards_for_its_death(runner: &mut GameRunner, murder: ObjectId, creature: ObjectId) -> usize {
    runner.cast(murder).target_object(creature).commit();
    let before = runner.state().players[0].hand.len();
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().objects[&creature].zone, Zone::Graveyard);
    runner.state().players[0].hand.len() - before
}

#[test]
fn delney_judges_the_power_the_creature_died_with() {
    for (counters, cards) in [(0, 2), (1, 2), (2, 1)] {
        let mut scenario = board();
        scenario.add_creature_from_oracle(P0, "Delney, Streetwise Lookout", 2, 2, DELNEY);
        let creature = prowler(&mut scenario, P0, counters);
        let murder = spell(&mut scenario, "Murder", true, MURDER);
        let mut runner = scenario.build();
        assert_eq!(
            cards_for_its_death(&mut runner, murder, creature),
            cards,
            "a 1/3 with {counters} +1/+1 counters"
        );
    }
}

/// The dying creature is P0's, though the card goes to P1's graveyard.
#[test]
fn roaming_throne_counts_a_stolen_creature() {
    for (chosen, cards) in [("Cat", 2), ("Goblin", 1)] {
        let mut scenario = board();
        let throne = throne_naming(&mut scenario, chosen);
        let creature = prowler(&mut scenario, P1, 0);
        let treason = spell(&mut scenario, "Act of Treason", false, ACT_OF_TREASON);
        let murder = spell(&mut scenario, "Murder", true, MURDER);
        let mut runner = scenario.build();
        choose(&mut runner, throne);
        runner.cast(treason).target_object(creature).resolve();
        assert_eq!(runner.state().objects[&creature].controller, P0);
        assert_eq!(
            cards_for_its_death(&mut runner, murder, creature),
            cards,
            "Roaming Throne on {chosen}"
        );
    }
}

#[test]
fn roaming_throne_ignores_a_card_in_the_graveyard() {
    let mut scenario = board();
    let throne = throne_naming(&mut scenario, "Vampire");
    let bloodghast = scenario
        .add_creature_to_graveyard(P0, "Bloodghast", 2, 1)
        .from_oracle_text(BLOODGHAST)
        .with_subtypes(vec!["Vampire", "Spirit"])
        .id();
    let land = scenario.add_land_to_hand(P0, "Swamp").id();
    let mut runner = scenario.build();
    choose(&mut runner, throne);
    let card_id = runner.state().objects[&land].card_id;
    runner
        .act(GameAction::PlayLand {
            object_id: land,
            card_id,
        })
        .expect("P0 plays the land");
    let triggers = runner
        .state()
        .stack
        .iter()
        .filter(|entry| entry.source_id == bloodghast)
        .count();
    assert_eq!(triggers, 1);
}

#[test]
fn wizards_staff_counts_the_creature_it_was_attached_to() {
    for equipped in [true, false] {
        let mut scenario = board();
        let staff = scenario
            .add_artifact_from_oracle(P0, "Wizard's Staff", WIZARDS_STAFF)
            .with_subtypes(vec!["Equipment"])
            .id();
        let creature = prowler(&mut scenario, P0, 0);
        let murder = spell(&mut scenario, "Murder", true, MURDER);
        let mut runner = scenario.build();
        if equipped {
            attach_to(runner.state_mut(), staff, creature);
        }
        assert_eq!(
            cards_for_its_death(&mut runner, murder, creature),
            if equipped { 2 } else { 1 },
            "equipped: {equipped}"
        );
    }
}

/// "A permanent you control", which was right before: the dead creature counts.
#[test]
fn teysa_still_counts_the_dead_creature_itself() {
    let mut scenario = board();
    scenario.add_creature_from_oracle(P0, "Teysa Karlov", 2, 4, TEYSA);
    let creature = prowler(&mut scenario, P0, 2);
    let murder = spell(&mut scenario, "Murder", true, MURDER);
    let mut runner = scenario.build();
    assert_eq!(cards_for_its_death(&mut runner, murder, creature), 2);
}
