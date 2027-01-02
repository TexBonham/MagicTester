//! CR 603.10a: "Whenever a goaded attacking or blocking creature dies" (Baeloth Barrityl) and
//! "Whenever a commander an opponent controls dies" (Sauron) look at the creature as it was: goaded
//! before it left, also when Baeloth dies with it, and a commander in every zone (CR 903.3).

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;
use engine::types::PlayerId;

const BAELOTH: &str = "Creatures your opponents control with power less than Baeloth Barrityl's power are goaded. (They attack each combat if able and attack a player other than you if able.)\nWhenever a goaded attacking or blocking creature dies, you create a Treasure token.";
const SAURON: &str = "When you cast this spell, amass Orcs 5, mill five cards, then return a creature card from your graveyard to the battlefield.\nTrample\nWhenever a commander an opponent controls dies, the Ring tempts you.";
const MURDER: &str = "Destroy target creature.";
const DAMNATION: &str = "Destroy all creatures. They can't be regenerated.";

fn spell(scenario: &mut GameScenario, name: &str, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P1, name, true, text)
        .with_mana_cost(ManaCost::generic(0))
        .id()
}

fn treasures(runner: &GameRunner) -> usize {
    let names = runner.battlefield_names();
    names.iter().filter(|name| *name == "Treasure").count()
}

/// P0's creature with this power attacks P1, who has Baeloth; then P1 casts `name`: how many
/// Treasures P1 gets.
fn treasures_after(power: i32, attacks: bool, (name, text): (&str, &str)) -> usize {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_creature_from_oracle(P1, "Baeloth Barrityl, Entertainer", 2, 5, BAELOTH);
    let rats = scenario.add_creature(P0, "Muck Rats", power, 1).id();
    let kill = spell(&mut scenario, name, text);
    let mut runner = scenario.build();
    if attacks {
        runner.advance_to_combat();
        runner
            .declare_attackers(&[(rats, AttackTarget::Player(P1))])
            .expect("P0 attacks");
    }
    runner
        .act(GameAction::PassPriority)
        .expect("P1 gets priority");
    let cast = runner.cast(kill);
    if name == "Murder" {
        cast.target_object(rats).commit();
    } else {
        cast.commit();
    }
    runner.advance_until_stack_empty();
    assert!(!runner.state().battlefield.contains(&rats));
    treasures(&runner)
}

#[test]
fn baeloth_makes_a_treasure_for_a_goaded_attacker_that_dies() {
    assert_eq!(treasures_after(1, true, ("Murder", MURDER)), 1);
}

/// Baeloth goads by a static ability, and goes in the same event.
#[test]
fn baeloth_sees_a_goaded_attacker_die_with_it() {
    assert_eq!(treasures_after(1, true, ("Damnation", DAMNATION)), 1);
}

#[test]
fn baeloth_ignores_creatures_that_are_not_goaded_or_not_in_combat() {
    assert_eq!(treasures_after(3, true, ("Murder", MURDER)), 0);
    assert_eq!(treasures_after(1, false, ("Murder", MURDER)), 0);
}

/// P1 kills a legendary creature of `owner` while P1 has Sauron: whether the Ring tempts P1. Its
/// owner puts a commander `to_command_zone` or leaves it in the graveyard (CR 903.9a).
fn tempted(owner: PlayerId, commander: bool, to_command_zone: bool) -> bool {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_creature_from_oracle(P1, "Sauron, Lord of the Rings", 9, 9, SAURON);
    let mut victim = scenario.add_creature(owner, "Test Legend", 2, 2);
    victim.as_legendary();
    if commander {
        victim.commander();
    }
    let victim = victim.id();
    let kill = spell(&mut scenario, "Murder", MURDER);
    let mut runner = scenario.build();
    runner.state_mut().format_config.command_zone = true;
    runner
        .act(GameAction::PassPriority)
        .expect("P1 gets priority");
    runner.cast(kill).target_object(victim).commit();
    let mut asked = false;
    for _ in 0..20 {
        let action = match &runner.state().waiting_for {
            WaitingFor::ChooseRingBearer { .. } => break,
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => break,
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::CommanderZoneChoice { .. } => {
                asked = true;
                GameAction::DecideOptionalEffect {
                    accept: to_command_zone,
                }
            }
            other => panic!("unexpected question: {other:?}"),
        };
        runner.act(action).expect("the stack resolves");
    }
    assert_eq!(asked, commander, "the owner of a commander is asked");
    let zone = match to_command_zone {
        true => Zone::Command,
        false => Zone::Graveyard,
    };
    assert_eq!(runner.state().objects[&victim].zone, zone);
    matches!(
        runner.state().waiting_for,
        WaitingFor::ChooseRingBearer { .. }
    ) || runner.state().ring_level.get(&P1).copied().unwrap_or(0) > 0
}

#[test]
fn the_ring_tempts_when_an_opponents_commander_dies() {
    assert!(tempted(P0, true, false));
    assert!(tempted(P0, true, true));
}

#[test]
fn the_ring_does_not_tempt_for_other_creatures_or_an_own_commander() {
    assert!(!tempted(P0, false, false));
    assert!(!tempted(P1, true, false));
    assert!(!tempted(P1, true, true));
}
