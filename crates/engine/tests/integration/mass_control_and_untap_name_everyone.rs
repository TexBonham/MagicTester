//! CR 608.2c: "Untap all creatures and gain control of them", "Gain control of all creatures with
//! power 3 or less until end of turn. Untap those creatures." The second instruction is about every
//! creature of the first one, also about those that were untapped or yours already ("Mob Rule can
//! affect creatures you already control or ones that are already untapped. It will untap them if
//! applicable and give them haste").

use engine::game::combat::AttackTarget;
use engine::game::keywords::has_keyword;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const INSURRECTION: &str = "Untap all creatures and gain control of them until end of turn. They gain haste until end of turn.";
const MOB_RULE: &str = "Choose one —\n• Gain control of all creatures with power 4 or greater until end of turn. Untap those creatures. They gain haste until end of turn.\n• Gain control of all creatures with power 3 or less until end of turn. Untap those creatures. They gain haste until end of turn.";
const BROADCAST_TAKEOVER: &str = "Gain control of all artifacts your opponents control until end of turn. Untap them. They gain haste until end of turn.";
const TIBALT: &str = "[−6]: Gain control of all creatures until end of turn. Untap them. They gain haste until end of turn.";
const TAKE_THE_BAIT: &str = "Cast this spell only during combat on an opponent's turn.\nPrevent all combat damage that would be dealt to you and planeswalkers you control this turn. Untap all attacking creatures and goad them. After this phase, there is an additional combat phase.";
const OUT_OF_TIME: &str = "When this enchantment enters, untap all creatures, then those creatures phase out until this enchantment leaves the battlefield. Put a time counter on this enchantment for each creature that phased out this way.\nVanishing (At the beginning of your upkeep, remove a time counter from this enchantment. When the last is removed, sacrifice it.)";

fn tap(runner: &mut GameRunner, ids: &[ObjectId]) {
    for id in ids {
        runner.state_mut().objects.get_mut(id).unwrap().tapped = true;
    }
}

/// Who controls it, whether it is tapped, whether it has haste.
fn standing(runner: &GameRunner, id: ObjectId) -> (PlayerId, bool, bool) {
    let object = &runner.state().objects[&id];
    (
        object.controller,
        object.tapped,
        has_keyword(object, &Keyword::Haste),
    )
}

#[test]
fn insurrection_takes_every_creature_and_they_attack() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let mine = scenario.add_creature(P0, "Bear", 2, 2).id();
    let tapped = scenario.add_creature(P1, "Elk", 3, 3).id();
    let untapped = scenario
        .add_creature(P1, "Ox", 2, 4)
        .with_summoning_sickness()
        .id();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Insurrection", false, INSURRECTION)
        .id();
    scenario.with_library_top(P1, &["Island", "Island"]);
    let mut runner = scenario.build();
    tap(&mut runner, &[mine, tapped]);
    runner.cast(spell).commit();
    runner.advance_until_stack_empty();
    for id in [mine, tapped, untapped] {
        assert_eq!(standing(&runner, id), (P0, false, true));
    }

    runner.advance_to_combat();
    let life = runner.life(P1);
    runner
        .declare_attackers(&[
            (tapped, AttackTarget::Player(P1)),
            (untapped, AttackTarget::Player(P1)),
        ])
        .unwrap();
    runner.combat_damage();
    assert_eq!(runner.life(P1), life - 5);
    runner.advance_to_upkeep();
    for (id, owner) in [(mine, P0), (tapped, P1), (untapped, P1)] {
        let object = &runner.state().objects[&id];
        assert_eq!((object.controller, object.zone), (owner, Zone::Battlefield));
    }
}

#[test]
fn mob_rule_readies_your_own_creatures_too() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let mine = scenario.add_creature(P0, "Bear", 2, 2).id();
    let theirs = scenario.add_creature(P1, "Elk", 3, 3).id();
    let large = scenario.add_creature(P1, "Wurm", 4, 4).id();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Mob Rule", false, MOB_RULE)
        .id();
    let mut runner = scenario.build();
    tap(&mut runner, &[mine, theirs, large]);
    runner.cast(spell).modes(&[1]).commit();
    runner.advance_until_stack_empty();
    assert_eq!(standing(&runner, mine), (P0, false, true));
    assert_eq!(standing(&runner, theirs), (P0, false, true));
    assert_eq!(standing(&runner, large), (P1, true, false));
}

/// "Untap them" instead of "untap those creatures".
#[test]
fn untap_them_names_what_was_taken() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let trinket = scenario
        .add_artifact_from_oracle(P1, "Trinket", "Indestructible")
        .id();
    let creature = scenario.add_creature(P1, "Elk", 3, 3).id();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Broadcast Takeover", false, BROADCAST_TAKEOVER)
        .id();
    let mut runner = scenario.build();
    tap(&mut runner, &[trinket, creature]);
    runner.cast(spell).commit();
    runner.advance_until_stack_empty();
    assert_eq!(standing(&runner, trinket), (P0, false, true));
    assert_eq!(standing(&runner, creature), (P1, true, false));

    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let mine = scenario.add_creature(P0, "Bear", 2, 2).id();
    let theirs = scenario.add_creature(P1, "Elk", 3, 3).id();
    let tibalt = scenario
        .add_planeswalker_from_oracle(P0, "Tibalt, the Fiend-Blooded", "Tibalt", 7, TIBALT)
        .id();
    let mut runner = scenario.build();
    tap(&mut runner, &[mine, theirs]);
    runner
        .act(GameAction::ActivateAbility {
            source_id: tibalt,
            ability_index: 0,
            payment_mode: Default::default(),
        })
        .unwrap();
    runner.advance_until_stack_empty();
    for id in [mine, theirs] {
        assert_eq!(standing(&runner, id), (P0, false, true));
    }
}

#[test]
fn take_the_bait_goads_every_attacker() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let attackers = ["Bear", "Elk"].map(|name| scenario.add_creature(P0, name, 2, 2).id());
    let home = scenario.add_creature(P0, "Ox", 2, 4).id();
    let bait = scenario
        .add_spell_to_hand_from_oracle(P1, "Take the Bait", true, TAKE_THE_BAIT)
        .id();
    let mut runner = scenario.build();
    runner.advance_to_combat();
    runner
        .declare_attackers(&attackers.map(|id| (id, AttackTarget::Player(P1))))
        .unwrap();
    runner.act(GameAction::PassPriority).unwrap();
    runner.cast(bait).commit();
    runner.pass_both_players();
    for id in attackers {
        let object = &runner.state().objects[&id];
        assert!(!object.tapped);
        assert!(object.goaded_by.contains(&P1), "{}", object.name);
    }
    assert!(runner.state().objects[&home].goaded_by.is_empty());
}

#[test]
fn out_of_time_phases_every_creature_out() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let mine = scenario.add_creature(P0, "Bear", 2, 2).id();
    let theirs = scenario.add_creature(P1, "Elk", 3, 3).id();
    let trinket = scenario
        .add_artifact_from_oracle(P1, "Trinket", "Indestructible")
        .id();
    let time = scenario
        .add_enchantment_to_hand_from_oracle(P0, "Out of Time", OUT_OF_TIME)
        .id();
    let mut runner = scenario.build();
    tap(&mut runner, &[mine]);
    runner.cast(time).commit();
    runner.advance_until_stack_empty();
    for id in [mine, theirs] {
        assert!(runner.state().objects[&id].is_phased_out());
    }
    for id in [trinket, time] {
        assert!(!runner.state().objects[&id].is_phased_out());
    }
    assert_eq!(
        runner.state().objects[&time]
            .counters(Reader::Outside)
            .get(&CounterType::Time),
        Some(&2)
    );
}
