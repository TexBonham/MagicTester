//! CR 611.3a: "as long as it's attacking / blocking / untapped" on a static that affects another
//! object asks that object, moment by moment (Tahngarth's Rage, Snow Devil, Spectral Cloak,
//! Arcades Sabboth), and "blocking or blocked by a Goblin or Orc" asks for its partners in combat
//! (Sting, the Glinting Dagger).

use engine::game::combat::AttackTarget;
use engine::game::effects::attach::attach_to;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::phase::Phase;
use engine::types::PlayerId;

const STING: &str = "Equipped creature gets +1/+1 and has haste.\nAt the beginning of each combat, untap equipped creature.\nEquipped creature has first strike as long as it's blocking or blocked by a Goblin or Orc.\nEquip {2}";
const SNOW_DEVIL: &str = "Enchant creature\nEnchanted creature has flying.\nEnchanted creature has first strike as long as it's blocking and you control a snow land.";
const TAHNGARTHS_RAGE: &str = "Enchant creature\nEnchanted creature gets +3/+0 as long as it's attacking. Otherwise, it gets -2/-1.";
const SPECTRAL_CLOAK: &str = "Enchant creature\nEnchanted creature has shroud as long as it's untapped. (It can't be the target of spells or abilities.)";
const ARCADES_SABBOTH: &str = "Flying\nAt the beginning of your upkeep, sacrifice Arcades Sabboth unless you pay {G}{W}{U}.\nEach untapped creature you control gets +0/+2 as long as it's not attacking.\n{W}: Arcades Sabboth gets +0/+1 until end of turn.";

fn board() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario
}

fn creature(scenario: &mut GameScenario, player: PlayerId, subtype: &str) -> ObjectId {
    scenario
        .add_creature(player, subtype, 2, 2)
        .with_subtypes(vec![subtype])
        .id()
}

fn aura(scenario: &mut GameScenario, player: PlayerId, name: &str, text: &str) -> ObjectId {
    scenario
        .add_enchantment_from_oracle(player, name, "")
        .with_subtypes(vec!["Aura"])
        .from_oracle_text_with_keywords(&["Enchant"], text)
        .id()
}

fn sting(scenario: &mut GameScenario, player: PlayerId) -> ObjectId {
    scenario
        .add_artifact_from_oracle(player, "Sting, the Glinting Dagger", STING)
        .with_subtypes(vec!["Equipment"])
        .id()
}

fn attack(runner: &mut GameRunner, attackers: &[ObjectId]) {
    runner.advance_to_combat();
    let attacks: Vec<_> = attackers
        .iter()
        .map(|id| (*id, AttackTarget::Player(P1)))
        .collect();
    runner.declare_attackers(&attacks).expect("they attack");
}

/// `blocks` holds (blocker, attacker).
fn block(runner: &mut GameRunner, blocks: &[(ObjectId, ObjectId)]) {
    for _ in 0..10 {
        if matches!(
            runner.state().waiting_for,
            WaitingFor::DeclareBlockers { .. }
        ) {
            break;
        }
        runner.act(GameAction::PassPriority).expect("pass priority");
    }
    runner
        .declare_blockers(blocks)
        .expect("the blocks are legal");
}

fn has(runner: &GameRunner, id: ObjectId, keyword: Keyword) -> bool {
    runner.state().objects[&id].has_keyword(&keyword)
}

fn size(runner: &GameRunner, id: ObjectId) -> (Option<i32>, Option<i32>) {
    let object = &runner.state().objects[&id];
    (
        object.power(Reader::Outside),
        object.toughness(Reader::Outside),
    )
}

/// P0's creature with Sting attacks beside a companion, and P1's creatures block the two.
fn first_strike_when_blocked_by(blocker: &str, companions_blocker: &str) -> bool {
    let mut scenario = board();
    let bearer = creature(&mut scenario, P0, "Halfling");
    let companion = creature(&mut scenario, P0, "Human");
    let blocker = creature(&mut scenario, P1, blocker);
    let other_blocker = creature(&mut scenario, P1, companions_blocker);
    let sting = sting(&mut scenario, P0);
    let mut runner = scenario.build();
    attach_to(runner.state_mut(), sting, bearer);
    attack(&mut runner, &[bearer, companion]);
    assert!(
        !has(&runner, bearer, Keyword::FirstStrike),
        "not blocked yet"
    );
    block(
        &mut runner,
        &[(blocker, bearer), (other_blocker, companion)],
    );
    assert!(!has(&runner, companion, Keyword::FirstStrike));
    has(&runner, bearer, Keyword::FirstStrike)
}

#[test]
fn sting_gives_first_strike_to_a_creature_blocked_by_a_goblin_or_orc() {
    assert!(first_strike_when_blocked_by("Goblin", "Human"));
    assert!(first_strike_when_blocked_by("Orc", "Human"));
    assert!(!first_strike_when_blocked_by("Human", "Human"));
    assert!(
        !first_strike_when_blocked_by("Human", "Goblin"),
        "the Goblin blocks another creature"
    );
}

#[test]
fn sting_gives_first_strike_to_a_creature_blocking_an_orc() {
    for (attacker, expected) in [("Orc", true), ("Human", false)] {
        let mut scenario = board();
        // Big enough that both creatures survive: the state must end with the combat.
        let attacker = scenario
            .add_creature(P0, attacker, 0, 9)
            .with_subtypes(vec![attacker])
            .id();
        let bearer = creature(&mut scenario, P1, "Halfling");
        let sting = sting(&mut scenario, P1);
        let mut runner = scenario.build();
        attach_to(runner.state_mut(), sting, bearer);
        attack(&mut runner, &[attacker]);
        block(&mut runner, &[(bearer, attacker)]);
        assert_eq!(has(&runner, bearer, Keyword::FirstStrike), expected);
        runner.combat_damage();
        runner.advance_to_end_step();
        assert!(
            !has(&runner, bearer, Keyword::FirstStrike),
            "combat is over"
        );
    }
}

#[test]
fn snow_devil_needs_a_block_and_a_snow_land() {
    for snow in [true, false] {
        let mut scenario = board();
        let attacker = creature(&mut scenario, P0, "Human");
        let blocker = creature(&mut scenario, P1, "Halfling");
        let devil = aura(&mut scenario, P1, "Snow Devil", SNOW_DEVIL);
        let mut land = scenario.add_land(P1, "Plain Land");
        if snow {
            land.as_snow();
        }
        let mut runner = scenario.build();
        attach_to(runner.state_mut(), devil, blocker);
        attack(&mut runner, &[attacker]);
        assert!(has(&runner, blocker, Keyword::Flying));
        assert!(!has(&runner, blocker, Keyword::FirstStrike), "no block yet");
        block(&mut runner, &[(blocker, attacker)]);
        assert_eq!(has(&runner, blocker, Keyword::FirstStrike), snow);
    }
}

#[test]
fn tahngarths_rage_helps_an_attacker_and_hurts_a_creature_at_rest() {
    let mut scenario = board();
    let bearer = scenario.add_creature(P0, "Hill Giant", 3, 3).id();
    let companion = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let rage = aura(&mut scenario, P0, "Tahngarth's Rage", TAHNGARTHS_RAGE);
    let mut runner = scenario.build();
    attach_to(runner.state_mut(), rage, bearer);
    runner.advance_to_combat();
    assert_eq!(size(&runner, bearer), (Some(1), Some(2)));
    attack(&mut runner, &[bearer, companion]);
    assert_eq!(size(&runner, bearer), (Some(6), Some(3)));
    assert_eq!(size(&runner, companion), (Some(2), Some(2)));
    runner.combat_damage();
    assert_eq!(runner.life(P1), 12, "6 + 2 damage");
    runner.advance_to_end_step();
    assert_eq!(size(&runner, bearer), (Some(1), Some(2)));
}

#[test]
fn spectral_cloak_hides_only_an_untapped_creature() {
    let mut scenario = board();
    let bearer = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let cloak = aura(&mut scenario, P0, "Spectral Cloak", SPECTRAL_CLOAK);
    let mut runner = scenario.build();
    attach_to(runner.state_mut(), cloak, bearer);
    runner.advance_to_combat();
    assert!(has(&runner, bearer, Keyword::Shroud));
    attack(&mut runner, &[bearer]);
    assert!(runner.state().objects[&bearer].tapped);
    assert!(!has(&runner, bearer, Keyword::Shroud));
}

#[test]
fn arcades_sabboth_shields_the_untapped_creatures_that_stay_home() {
    let mut scenario = board();
    let arcades = scenario
        .add_creature_from_oracle(P0, "Arcades Sabboth", 7, 7, ARCADES_SABBOTH)
        .id();
    let home = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let vigilant = scenario
        .add_creature_from_oracle(P0, "Watchful Bear", 2, 2, "Vigilance")
        .id();
    let mut runner = scenario.build();
    runner.advance_to_combat();
    for id in [home, vigilant] {
        assert_eq!(size(&runner, id), (Some(2), Some(4)));
    }
    attack(&mut runner, &[vigilant]);
    assert!(!runner.state().objects[&vigilant].tapped);
    assert_eq!(size(&runner, vigilant), (Some(2), Some(2)), "it attacks");
    assert_eq!(size(&runner, home), (Some(2), Some(4)));
    assert_eq!(size(&runner, arcades), (Some(7), Some(9)));
}
