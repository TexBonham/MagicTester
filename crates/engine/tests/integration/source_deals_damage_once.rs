//! CR 603.2c + CR 510.2: "Whenever equipped creature deals combat damage" triggers once for all
//! the damage the creature deals at once, "even if it deals combat damage to more than one
//! creature, planeswalker, or player" (ruling of Five-Alarm Fire). Umezawa's Jitte, Spirit Link,
//! Tamiyo, Blaze Commando. A trigger that names its recipient ("to a permanent or player",
//! Ghyrson Starn) still counts each one.

use std::collections::BTreeSet;

use engine::game::combat::AttackTarget;
use engine::game::effects::attach::attach_to;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::{CombatDamageAssignmentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;

const JITTE: &str = "Whenever equipped creature deals combat damage, put two charge counters on Umezawa's Jitte.\nRemove a charge counter from Umezawa's Jitte: Choose one —\n• Equipped creature gets +2/+2 until end of turn.\n• Target creature gets -1/-1 until end of turn.\n• You gain 2 life.\nEquip {2}";
const SPIRIT_LINK: &str = "Enchant creature (Target a creature as you cast this. This card enters attached to that creature.)\nWhenever enchanted creature deals damage, you gain that much life.";
const FIVE_ALARM_FIRE: &str = "Whenever a creature you control deals combat damage, put a blaze counter on this enchantment.\nRemove five blaze counters from this enchantment: It deals 5 damage to any target.";
const TAMIYO: &str = "[+1]: Choose up to two target creatures. Until your next turn, whenever either of those creatures deals combat damage, you draw a card.\n[−2]: Tap up to two target nonland permanents. They don't untap during their controller's next untap step.\n[−7]: Draw three cards. You get an emblem with \"You may cast spells from your hand without paying their mana costs.\"";
const BLAZE_COMMANDO: &str = "Whenever an instant or sorcery spell you control deals damage, create two 1/1 red and white Soldier creature tokens with haste.";
const VOLCANIC_FALLOUT: &str = "This spell can't be countered.\nVolcanic Fallout deals 2 damage to each creature and each player.";
const FIERY_CONFLUENCE: &str = "Choose three. You may choose the same mode more than once.\n• Fiery Confluence deals 1 damage to each creature.\n• Fiery Confluence deals 2 damage to each opponent.\n• Destroy target artifact.";
const CHANDRAS_OUTRAGE: &str = "Chandra's Outrage deals 4 damage to target creature and 2 damage to that creature's controller.";
const GHYRSON_STARN: &str = "Ward {2} (Whenever this creature becomes the target of a spell or ability an opponent controls, counter it unless that player pays {2}.)\nThree Autostubs — Whenever another source you control deals exactly 1 damage to a permanent or player, Ghyrson Starn deals 2 damage to that permanent or player.";
const TREMOR: &str = "Tremor deals 1 damage to each creature without flying.";

fn board() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Library Card"; 6]);
    }
    scenario
}

/// A 5/5 trampler of P0 and the two 2/2 of P1 that will block it.
struct Fight {
    trampler: ObjectId,
    blockers: [ObjectId; 2],
}

fn fight(scenario: &mut GameScenario, double_strike: bool) -> Fight {
    let mut creature = scenario.add_creature(P0, "Test Trampler", 5, 5);
    creature.with_keyword(Keyword::Trample);
    if double_strike {
        creature.with_keyword(Keyword::DoubleStrike);
    }
    let trampler = creature.id();
    let blockers = [(); 2].map(|()| scenario.add_creature(P1, "Grizzly Bears", 2, 2).id());
    Fight { trampler, blockers }
}

/// The trampler (and `others`, unblocked) attack; two damage go to each blocker and the rest to
/// P1. Returns how often the ability of `source` came onto the stack.
fn combat(runner: &mut GameRunner, fight: &Fight, others: &[ObjectId], source: ObjectId) -> usize {
    runner.advance_to_combat();
    let attacks: Vec<_> = std::iter::once(&fight.trampler)
        .chain(others)
        .map(|attacker| (*attacker, AttackTarget::Player(P1)))
        .collect();
    runner.declare_attackers(&attacks).expect("the attack");
    let mut triggers = BTreeSet::new();
    for _ in 0..100 {
        let stack = &runner.state().stack;
        let of_source = stack.iter().filter(|entry| entry.source_id == source);
        triggers.extend(of_source.map(|entry| entry.id));
        if matches!(
            runner.state().phase,
            Phase::EndCombat | Phase::PostCombatMain
        ) {
            return triggers.len();
        }
        let action = match runner.state().waiting_for {
            WaitingFor::DeclareBlockers { .. } => GameAction::DeclareBlockers {
                assignments: fight
                    .blockers
                    .iter()
                    .map(|blocker| (*blocker, fight.trampler))
                    .collect(),
            },
            WaitingFor::AssignCombatDamage { .. } => GameAction::AssignCombatDamage {
                mode: CombatDamageAssignmentMode::Normal,
                assignments: fight.blockers.iter().map(|id| (*id, 2)).collect(),
                trample_damage: 1,
                controller_damage: 0,
            },
            WaitingFor::OrderTriggers { ref triggers, .. } => GameAction::OrderTriggers {
                order: (0..triggers.len()).collect(),
            },
            _ => GameAction::PassPriority,
        };
        runner.act(action).expect("combat goes on");
    }
    panic!("no end of combat: {:?}", runner.state().waiting_for);
}

fn counters(runner: &GameRunner, id: ObjectId) -> u32 {
    runner.state().objects[&id]
        .counters(Reader::Outside)
        .values()
        .sum()
}

#[test]
fn umezawas_jitte_gets_two_counters_a_damage_step() {
    for (double_strike, expected) in [(false, 2), (true, 4)] {
        let mut scenario = board();
        let fight = fight(&mut scenario, double_strike);
        let jitte = scenario
            .add_artifact_from_oracle(P0, "Umezawa's Jitte", JITTE)
            .with_subtypes(vec!["Equipment"])
            .id();
        let mut runner = scenario.build();
        attach_to(runner.state_mut(), jitte, fight.trampler);
        combat(&mut runner, &fight, &[], jitte);
        assert_eq!(counters(&runner, jitte), expected);
    }
}

#[test]
fn spirit_link_gives_all_the_life_at_once() {
    let mut scenario = board();
    let fight = fight(&mut scenario, false);
    let link = scenario
        .add_enchantment_from_oracle(P0, "Spirit Link", SPIRIT_LINK)
        .with_subtypes(vec!["Aura"])
        .id();
    let mut runner = scenario.build();
    attach_to(runner.state_mut(), link, fight.trampler);
    assert_eq!(combat(&mut runner, &fight, &[], link), 1);
    assert_eq!(runner.life(P0), 25);
    assert_eq!(runner.life(P1), 19);
}

#[test]
fn five_alarm_fire_counts_each_creature_once() {
    let mut scenario = board();
    let fight = fight(&mut scenario, false);
    let other = scenario.add_creature(P0, "Hill Giant", 3, 3).id();
    let fire = scenario
        .add_enchantment_from_oracle(P0, "Five-Alarm Fire", FIVE_ALARM_FIRE)
        .id();
    let mut runner = scenario.build();
    assert_eq!(combat(&mut runner, &fight, &[other], fire), 2);
    assert_eq!(counters(&runner, fire), 2);
    assert_eq!(runner.life(P1), 16);
}

/// The same for an ability that a loyalty ability set up.
#[test]
fn tamiyo_draws_a_card_for_each_chosen_creature() {
    for both in [false, true] {
        let mut scenario = board();
        let fight = fight(&mut scenario, false);
        let other = scenario.add_creature(P0, "Hill Giant", 3, 3).id();
        let tamiyo = scenario
            .add_planeswalker_from_oracle(P0, "Tamiyo, Field Researcher", "Tamiyo", 4, TAMIYO)
            .id();
        let mut runner = scenario.build();
        let chosen = if both {
            vec![fight.trampler, other]
        } else {
            vec![fight.trampler]
        };
        runner.activate(tamiyo, 0).target_objects(&chosen).resolve();
        combat(&mut runner, &fight, &[other], tamiyo);
        assert_eq!(runner.state().players[0].hand.len(), chosen.len());
    }
}

fn sorcery(scenario: &mut GameScenario, name: &str, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, name, false, text)
        .with_mana_cost(ManaCost::generic(0))
        .id()
}

/// Ruling: "each time an instant or sorcery spell you control deals damage [...], no matter how
/// much damage is dealt or how many players or permanents are dealt damage."
#[test]
fn blaze_commando_makes_two_soldiers_for_a_sweeper() {
    let mut scenario = board();
    scenario.add_creature_from_oracle(P0, "Blaze Commando", 5, 3, BLAZE_COMMANDO);
    scenario.add_creature(P1, "Hill Giant", 3, 3);
    let fallout = sorcery(&mut scenario, "Volcanic Fallout", VOLCANIC_FALLOUT);
    let mut runner = scenario.build();
    runner.cast(fallout).resolve();
    runner.advance_until_stack_empty();
    assert_eq!([runner.life(P0), runner.life(P1)], [18, 18]);
    assert_eq!(named(&runner, "Soldier"), 2);
}

fn named(runner: &GameRunner, name: &str) -> usize {
    let names = runner.battlefield_names();
    names.iter().filter(|found| *found == name).count()
}

/// Ruling: "the number of times the word 'deals' appears in its instructions": each chosen mode of
/// Fiery Confluence is one, Chandra's Outrage is one with two recipients.
#[test]
fn blaze_commando_counts_the_instructions_of_a_spell() {
    for (modes, soldiers) in [([1, 1, 1], 6), ([0, 1, 1], 6), ([0, 0, 0], 6)] {
        let mut scenario = board();
        scenario.add_creature_from_oracle(P0, "Blaze Commando", 5, 5, BLAZE_COMMANDO);
        scenario.add_creature(P1, "Test Giant", 7, 7);
        let confluence = sorcery(&mut scenario, "Fiery Confluence", FIERY_CONFLUENCE);
        let mut runner = scenario.build();
        runner.cast(confluence).modes(&modes).resolve();
        runner.advance_until_stack_empty();
        assert_eq!(named(&runner, "Soldier"), soldiers, "{modes:?}");
    }

    let mut scenario = board();
    scenario.add_creature_from_oracle(P0, "Blaze Commando", 5, 5, BLAZE_COMMANDO);
    let giant = scenario.add_creature(P1, "Test Giant", 7, 7).id();
    let outrage = sorcery(&mut scenario, "Chandra's Outrage", CHANDRAS_OUTRAGE);
    let mut runner = scenario.build();
    runner.cast(outrage).target_object(giant).resolve();
    runner.advance_until_stack_empty();
    assert_eq!(runner.life(P1), 18);
    let hurt = runner.state().objects[&giant].damage_marked(Reader::Outside);
    assert_eq!(hurt, 4);
    assert_eq!(named(&runner, "Soldier"), 2);
}

/// "To a permanent or player": once for each of them.
#[test]
fn ghyrson_starn_still_answers_every_hit() {
    let mut scenario = board();
    scenario.add_creature_from_oracle(P0, "Ghyrson Starn, Kelermorph", 3, 2, GHYRSON_STARN);
    let giants = [(); 2].map(|()| scenario.add_creature(P1, "Hill Giant", 3, 3).id());
    let tremor = sorcery(&mut scenario, "Tremor", TREMOR);
    let mut runner = scenario.build();
    runner.cast(tremor).resolve();
    runner.advance_until_stack_empty();
    for giant in giants {
        let zone = runner.state().objects[&giant].zone;
        assert_eq!(
            zone,
            engine::types::zones::Zone::Graveyard,
            "1 and 2 damage"
        );
    }
}
