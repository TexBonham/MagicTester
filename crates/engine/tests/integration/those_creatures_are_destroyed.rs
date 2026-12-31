//! CR 608.2c + CR 701.8a: "Each creature with mana value X or less loses all abilities until end of
//! turn. Destroy those creatures." and "When this creature blocks a creature, destroy both
//! creatures.": the creatures named before are destroyed, at once.

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaCostShard, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const DAY_OF_BLACK_SUN: &str = "Each creature with mana value X or less loses all abilities until end of turn. Destroy those creatures.";
const ALABORN_ZEALOT: &str = "When this creature blocks a creature, destroy both creatures.";
const DEAD_IRON_SLEDGE: &str = "Whenever equipped creature blocks or becomes blocked by a creature, destroy both creatures.\nEquip {2} ({2}: Attach to target creature you control. Equip only as a sorcery.)";
const WOODEN_STAKE: &str = "Equipped creature gets +1/+0.\nWhenever equipped creature blocks or becomes blocked by a Vampire, destroy that creature. It can't be regenerated.\nEquip {1} ({1}: Attach to target creature you control. Equip only as a sorcery.)";
const TWINSTRIKE: &str = "Twinstrike deals 2 damage to each of two target creatures.\nHellbent — Destroy those creatures instead if you have no cards in hand.";
const WHEN_IT_DIES: &str = "When this creature dies, you gain 5 life.";

fn zones<const N: usize>(runner: &GameRunner, ids: [ObjectId; N]) -> [Zone; N] {
    ids.map(|id| runner.state().objects[&id].zone)
}

#[test]
fn day_of_black_sun_destroys_what_lost_its_abilities() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let mourned = scenario
        .add_creature_from_oracle(P0, "Bear", 2, 2, WHEN_IT_DIES)
        .with_mana_cost(ManaCost::generic(2))
        .id();
    let hard = scenario
        .add_creature(P1, "Myr", 2, 2)
        .indestructible()
        .with_mana_cost(ManaCost::generic(3))
        .id();
    let large = scenario
        .add_creature(P1, "Wurm", 4, 4)
        .with_mana_cost(ManaCost::generic(4))
        .id();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Day of Black Sun", false, DAY_OF_BLACK_SUN)
        .with_mana_cost(ManaCost::Cost {
            shards: vec![ManaCostShard::X, ManaCostShard::Black, ManaCostShard::Black],
            generic: 0,
        })
        .id();
    scenario.with_mana_pool(
        P0,
        vec![ManaUnit::new(ManaType::Black, ObjectId(0), false, vec![]); 5],
    );
    let mut runner = scenario.build();
    runner.cast(spell).x(3).commit();
    runner.advance_until_stack_empty();
    assert_eq!(
        zones(&runner, [mourned, hard, large]),
        [Zone::Graveyard, Zone::Graveyard, Zone::Battlefield]
    );
    assert_eq!(runner.life(P0), 20, "it died without its ability");
}

/// P0 attacks with a 5/5, `blocker` blocks; stops when the block's trigger has resolved.
fn block(runner: &mut GameRunner, attacker: ObjectId, blocker: ObjectId) {
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(attacker, AttackTarget::Player(P1))])
        .unwrap();
    for _ in 0..10 {
        if matches!(
            runner.state().waiting_for,
            WaitingFor::DeclareBlockers { .. }
        ) {
            break;
        }
        runner.act(GameAction::PassPriority).unwrap();
    }
    runner.declare_blockers(&[(blocker, attacker)]).unwrap();
    assert_eq!(runner.state().stack.len(), 1, "the block triggers");
    runner.pass_both_players();
    assert_eq!(runner.state().phase, Phase::DeclareBlockers);
}

#[test]
fn a_blocker_that_destroys_both_does_so_before_damage() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let attacker = scenario.add_creature(P0, "Wurm", 5, 5).id();
    let other = scenario.add_creature(P0, "Bear", 2, 2).id();
    let zealot = scenario
        .add_creature_from_oracle(P1, "Alaborn Zealot", 1, 1, ALABORN_ZEALOT)
        .id();
    let mut runner = scenario.build();
    block(&mut runner, attacker, zealot);
    assert_eq!(
        zones(&runner, [attacker, zealot, other]),
        [Zone::Graveyard, Zone::Graveyard, Zone::Battlefield]
    );
}

#[test]
fn the_equipped_creature_goes_with_the_other_one_either_way() {
    for equipped_blocks in [true, false] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let attacker = scenario.add_creature(P0, "Wurm", 5, 5).id();
        let blocker = scenario.add_creature(P1, "Elk", 3, 3).id();
        let (bearer, owner) = if equipped_blocks {
            (blocker, P1)
        } else {
            (attacker, P0)
        };
        let sledge = scenario
            .add_artifact_from_oracle(owner, "Dead-Iron Sledge", DEAD_IRON_SLEDGE)
            .with_subtypes(vec!["Equipment"])
            .id();
        let mut runner = scenario.build();
        engine::game::effects::attach::attach_to(runner.state_mut(), sledge, bearer);
        engine::game::layers::evaluate_layers(runner.state_mut());
        block(&mut runner, attacker, blocker);
        assert_eq!(
            zones(&runner, [attacker, blocker, sledge]),
            [Zone::Graveyard, Zone::Graveyard, Zone::Battlefield],
            "the equipped creature blocks: {equipped_blocks}"
        );
    }
}

/// "That creature" is the Vampire, not the creature with the Stake.
#[test]
fn only_the_vampire_dies_of_the_stake() {
    for equipped_blocks in [true, false] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let [attacker, blocker] =
            [(P0, !equipped_blocks), (P1, equipped_blocks)].map(|(player, equipped)| {
                let subtype = if equipped { "Human" } else { "Vampire" };
                scenario
                    .add_creature(player, subtype, 1, 9)
                    .with_subtypes(vec![subtype])
                    .id()
            });
        let (bearer, vampire, owner) = if equipped_blocks {
            (blocker, attacker, P1)
        } else {
            (attacker, blocker, P0)
        };
        let stake = scenario
            .add_artifact_from_oracle(owner, "Wooden Stake", WOODEN_STAKE)
            .with_subtypes(vec!["Equipment"])
            .id();
        let mut runner = scenario.build();
        engine::game::effects::attach::attach_to(runner.state_mut(), stake, bearer);
        engine::game::layers::evaluate_layers(runner.state_mut());
        block(&mut runner, attacker, blocker);
        assert_eq!(
            zones(&runner, [vampire, bearer]),
            [Zone::Graveyard, Zone::Battlefield],
            "the equipped creature blocks: {equipped_blocks}"
        );
    }
}

#[test]
fn twinstrike_with_an_empty_hand_destroys_both() {
    for cards in [0, 1] {
        let mut scenario = GameScenario::new();
        scenario
            .at_phase(Phase::PreCombatMain)
            .with_cards_in_hand(P0, &vec!["Held"; cards]);
        let small = scenario.add_creature(P1, "Bear", 2, 2).id();
        let large = scenario.add_creature(P1, "Wurm", 5, 5).id();
        let spell = scenario
            .add_spell_to_hand_from_oracle(P0, "Twinstrike", true, TWINSTRIKE)
            .id();
        let mut runner = scenario.build();
        runner.cast(spell).target_objects(&[small, large]).commit();
        runner.advance_until_stack_empty();
        let expected = if cards == 0 {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        };
        assert_eq!(zones(&runner, [small, large]), [Zone::Graveyard, expected]);
    }
}
