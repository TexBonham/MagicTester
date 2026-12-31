//! "Creatures without flying can't block this turn", "creatures can't attack this turn", "each
//! creature attacks this turn if able" from a spell or ability: which creatures fit the words is
//! asked when attackers or blockers are declared, so a creature that enters later is bound, and
//! one that has changed since is judged as it is then (rulings on Magmatic Chasm, Temur Charm,
//! Goblin Diplomats, Droning Bureaucrats).

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

use crate::support::deck_play::{activate, cast, Answers};

const MAGMATIC_CHASM: &str = "Creatures without flying can't block this turn.";
const TEMUR_CHARM: &str = "Choose one —\n• Target creature you control gets +1/+1 until end of turn. It fights target creature you don't control.\n• Counter target spell unless its controller pays {3}.\n• Creatures with power 3 or less can't block this turn.";
const ORIMS_CHANT: &str = "Kicker {W} (You may pay an additional {W} as you cast this spell.)\nTarget player can't cast spells this turn. If this spell was kicked, creatures can't attack this turn.";
const MARK_FOR_DEATH: &str = "Target creature an opponent controls blocks this turn if able. Untap that creature. Other creatures that player controls can't block this turn.";
const GOBLIN_DIPLOMATS: &str = "{T}: Each creature attacks this turn if able.";
const DRONING_BUREAUCRATS: &str =
    "{X}, {T}: Each creature with mana value X can't attack or block this turn.";
const WINGS_OF_HUBRIS: &str = "Equipped creature has flying.\nSacrifice this Equipment: Equipped creature can't be blocked this turn. Sacrifice it at the beginning of the next end step.\nEquip {1} ({1}: Attach to target creature you control. Equip only as a sorcery.)";

fn table() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Plains"; 5]);
    }
    scenario
}

fn spell(scenario: &mut GameScenario, player: PlayerId, name: &str, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(player, name, true, text)
        .with_mana_cost(ManaCost::zero())
        .id()
}

/// A creature in hand that can be cast at any time, for nothing.
fn flash(scenario: &mut GameScenario, player: PlayerId, name: &str, text: &str) -> ObjectId {
    scenario
        .add_creature_to_hand_from_oracle(player, name, 2, 2, text)
        .with_mana_cost(ManaCost::zero())
        .id()
}

/// Casts a spell of the opponent in player 0's turn.
fn opponent_casts(runner: &mut GameRunner, spell: ObjectId, answers: &mut Answers) {
    runner
        .act(GameAction::PassPriority)
        .expect("the opponent gets priority");
    assert_eq!(runner.state().waiting_for.acting_player(), Some(P1));
    cast(runner, spell, answers);
}

/// The creatures that player 0 may attack with this turn.
fn may_attack(runner: &GameRunner) -> Vec<ObjectId> {
    let mut trial = GameRunner::from_state(runner.state().clone());
    trial.advance_to_combat();
    match &trial.state().waiting_for {
        // Without a creature that can attack, the next combat is one of a later turn.
        WaitingFor::DeclareAttackers {
            valid_attacker_ids, ..
        } if trial.state().turn_number == runner.state().turn_number => valid_attacker_ids.clone(),
        _ => vec![],
    }
}

/// Player 0 attacks with one creature; the creatures that may block it.
fn may_block(runner: &GameRunner, attacker: ObjectId) -> Vec<ObjectId> {
    let mut trial = GameRunner::from_state(runner.state().clone());
    trial.advance_to_combat();
    trial
        .declare_attackers(&[(attacker, AttackTarget::Player(P1))])
        .expect("it can attack");
    for _ in 0..4 {
        match &trial.state().waiting_for {
            WaitingFor::DeclareBlockers {
                valid_block_targets,
                ..
            } => {
                let mut blockers: Vec<ObjectId> = valid_block_targets
                    .iter()
                    .filter(|(_, attackers)| attackers.contains(&attacker))
                    .map(|(blocker, _)| *blocker)
                    .collect();
                blockers.sort_unstable();
                return blockers;
            }
            WaitingFor::Priority { .. } if trial.state().phase == Phase::DeclareAttackers => {
                trial.act(GameAction::PassPriority).expect("no response");
            }
            _ => break,
        }
    }
    vec![]
}

#[test]
fn creatures_that_enter_or_lose_flying_after_magmatic_chasm_cant_block() {
    let mut scenario = table();
    let attacker = scenario.add_creature(P0, "Hill Giant", 3, 3).id();
    let bear = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
    let drake = scenario
        .add_creature_from_oracle(P1, "Wind Drake", 2, 2, "Flying")
        .id();
    let other_drake = scenario
        .add_creature_from_oracle(P1, "Snapping Drake", 3, 2, "Flying")
        .id();
    let viper = flash(&mut scenario, P1, "Ambush Viper", "Flash\nDeathtouch");
    let flyer = flash(&mut scenario, P1, "Pestermite", "Flash\nFlying");
    let chasm = spell(&mut scenario, P0, "Magmatic Chasm", MAGMATIC_CHASM);
    let claws = spell(
        &mut scenario,
        P0,
        "Canopy Claws",
        "Target creature loses flying until end of turn.",
    );
    let mut runner = scenario.build();
    assert_eq!(may_block(&runner, attacker), [bear, drake, other_drake]);

    cast(&mut runner, chasm, &mut Answers::default());
    assert_eq!(may_block(&runner, attacker), [drake, other_drake]);
    opponent_casts(&mut runner, viper, &mut Answers::default());
    opponent_casts(&mut runner, flyer, &mut Answers::default());
    assert_eq!(may_block(&runner, attacker), [drake, other_drake, flyer]);
    cast(&mut runner, claws, &mut Answers::targeting(&[drake]));
    assert_eq!(may_block(&runner, attacker), [other_drake, flyer]);
}

#[test]
fn temur_charm_reads_the_power_when_blockers_are_declared() {
    let mut scenario = table();
    let attacker = scenario.add_creature(P0, "Hill Giant", 3, 3).id();
    let bear = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
    let ogre = scenario.add_creature(P1, "Gnarled Mass", 4, 4).id();
    let charm = spell(&mut scenario, P0, "Temur Charm", TEMUR_CHARM);
    let growth = spell(
        &mut scenario,
        P1,
        "Giant Growth",
        "Target creature gets +3/+3 until end of turn.",
    );
    let disfigure = spell(
        &mut scenario,
        P0,
        "Disfigure",
        "Target creature gets -2/-2 until end of turn.",
    );
    let mut runner = scenario.build();
    let mut answers = Answers {
        modes: vec![2],
        ..Answers::default()
    };
    cast(&mut runner, charm, &mut answers);
    assert_eq!(may_block(&runner, attacker), [ogre]);
    opponent_casts(&mut runner, growth, &mut Answers::targeting(&[bear]));
    assert_eq!(may_block(&runner, attacker), [bear, ogre], "a 5/5 now");
    cast(&mut runner, disfigure, &mut Answers::targeting(&[ogre]));
    assert_eq!(may_block(&runner, attacker), [bear], "the other is a 2/2");
}

#[test]
fn a_haste_creature_cant_attack_after_a_kicked_orims_chant() {
    for kicked in [true, false] {
        let mut scenario = table();
        let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
        let goblin = flash(&mut scenario, P0, "Raging Goblin", "Haste");
        let chant = scenario
            .add_spell_to_hand(P0, "Orim's Chant", true)
            .from_oracle_text_with_keywords(&["Kicker"], ORIMS_CHANT)
            .with_mana_cost(ManaCost::zero())
            .id();
        scenario.with_mana_pool(
            P0,
            vec![ManaUnit::new(ManaType::White, ObjectId(0), false, vec![])],
        );
        let mut runner = scenario.build();
        let mut answers = Answers {
            targets: vec![TargetRef::Player(P1)],
            accept: kicked,
            ..Answers::default()
        };
        cast(&mut runner, chant, &mut answers);
        assert_eq!(answers.count("OptionalCostChoice"), 1);
        cast(&mut runner, goblin, &mut Answers::default());
        let expected = if kicked { vec![] } else { vec![bear, goblin] };
        assert_eq!(may_attack(&runner), expected);
    }
}

#[test]
fn a_later_creature_must_attack_after_goblin_diplomats() {
    let mut scenario = table();
    let diplomats = scenario
        .add_creature_from_oracle(P0, "Goblin Diplomats", 2, 1, GOBLIN_DIPLOMATS)
        .id();
    let goblin = flash(&mut scenario, P0, "Raging Goblin", "Haste");
    let mut runner = scenario.build();
    activate(&mut runner, diplomats, 0, &mut Answers::default());
    cast(&mut runner, goblin, &mut Answers::default());
    runner.advance_to_combat();
    runner
        .declare_attackers(&[])
        .expect_err("the goblin has to attack");
    runner
        .declare_attackers(&[(goblin, AttackTarget::Player(P1))])
        .expect("it attacks");
}

/// The value of X and the target are those of the ability, whatever happens later.
#[test]
fn x_and_the_target_are_fixed_when_the_ability_resolves() {
    let mut scenario = table();
    let attacker = scenario.add_creature(P0, "Hill Giant", 3, 3).id();
    let bureaucrats = scenario
        .add_creature_from_oracle(P0, "Droning Bureaucrats", 1, 4, DRONING_BUREAUCRATS)
        .id();
    let mut cast_for = |name: &str, generic: u32| {
        scenario
            .add_creature_to_hand_from_oracle(P1, name, 2, 2, "Flash")
            .with_mana_cost(ManaCost::Cost {
                shards: vec![],
                generic,
            })
            .id()
    };
    let two = cast_for("Ambush Viper", 2);
    let three = cast_for("Briarpack Alpha", 3);
    let mana = |count| vec![ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]); count];
    scenario.with_mana_pool(P0, mana(2));
    scenario.with_mana_pool(P1, mana(5));
    let mut runner = scenario.build();
    let mut answers = Answers {
        x: 2,
        ..Answers::default()
    };
    activate(&mut runner, bureaucrats, 0, &mut answers);
    opponent_casts(&mut runner, two, &mut Answers::default());
    opponent_casts(&mut runner, three, &mut Answers::default());
    assert_eq!(may_block(&runner, attacker), [three]);

    let mut scenario = table();
    let attacker = scenario.add_creature(P0, "Hill Giant", 3, 3).id();
    let bear = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
    let elf = scenario.add_creature(P1, "Elvish Warrior", 2, 3).id();
    let viper = flash(&mut scenario, P1, "Ambush Viper", "Flash\nDeathtouch");
    let mark = spell(&mut scenario, P0, "Mark for Death", MARK_FOR_DEATH);
    let mut runner = scenario.build();
    assert_eq!(may_block(&runner, attacker), [bear, elf]);
    cast(&mut runner, mark, &mut Answers::targeting(&[bear]));
    opponent_casts(&mut runner, viper, &mut Answers::default());
    assert_eq!(may_block(&runner, attacker), [bear]);
}

/// "Equipped creature" is the one that wore the Wings when they were sacrificed.
#[test]
fn wings_of_hubris_stay_with_the_creature_that_wore_them() {
    let mut scenario = table();
    let icarus = scenario.add_creature(P0, "Hill Giant", 3, 3).id();
    let other = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let blocker = scenario
        .add_creature_from_oracle(P1, "Wind Drake", 2, 2, "Flying")
        .id();
    let wings = scenario
        .add_artifact_from_oracle(P0, "Wings of Hubris", WINGS_OF_HUBRIS)
        .with_subtypes(vec!["Equipment"])
        .from_oracle_text(WINGS_OF_HUBRIS)
        .id();
    scenario.with_mana_pool(
        P0,
        vec![ManaUnit::new(
            ManaType::Colorless,
            ObjectId(0),
            false,
            vec![],
        )],
    );
    let mut runner = scenario.build();
    activate(&mut runner, wings, 1, &mut Answers::targeting(&[icarus]));
    assert_eq!(may_block(&runner, icarus), [blocker]);
    activate(&mut runner, wings, 0, &mut Answers::default());
    assert_eq!(may_block(&runner, icarus), []);
    assert_eq!(may_block(&runner, other), [blocker]);
}
