//! CR 603.10a: "whenever an enchanted creature dies" and "whenever an equipped creature you control
//! dies" look back at what was attached to the creature, whoever controls it. It is an adjective of
//! the creature, not a relation to the permanent with the ability.

use engine::game::combat::AttackTarget;
use engine::game::effects::attach;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const EIDOLON: &str = "Lifelink\nWhenever an enchanted creature dies, draw a card for each Aura you controlled that was attached to it.";
const OUTFITTER: &str = "Equipped creatures you control get +1/+1.\nWhenever an equipped creature you control dies, draw a card.";
const KESTIA: &str = "Bestow {3}{G}{W}{U} (If you cast this card for its bestow cost, it's an Aura spell with enchant creature. It becomes a creature again if it's not attached.)\nEnchanted creature gets +4/+4.\nWhenever an enchanted creature or enchantment creature you control attacks, draw a card.";
const HOLY_STRENGTH: &str = "Enchant creature\nEnchanted creature gets +1/+2.";
const BONESPLITTER: &str = "Equipped creature gets +2/+0.\nEquip {1}";
const MURDER: &str = "Destroy target creature.";
const VENGEANCE: &str = "Destroy all artifacts, creatures, and enchantments.\nCycling {3} ({3}, Discard this card: Draw a card.)";

fn board() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Library Card"; 8]);
    }
    scenario
}

fn aura(scenario: &mut GameScenario, player: PlayerId) -> ObjectId {
    scenario
        .add_enchantment_from_oracle(player, "Holy Strength", HOLY_STRENGTH)
        .with_subtypes(vec!["Aura"])
        .id()
}

fn spell(scenario: &mut GameScenario, name: &str, instant: bool, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, name, instant, text)
        .with_mana_cost(ManaCost::generic(0))
        .id()
}

fn hand(runner: &GameRunner) -> usize {
    runner.state().players[0].hand.len()
}

/// Murder on the creature: how many abilities triggered, and how many cards P0 then drew.
fn murder(mut runner: GameRunner, murder: ObjectId, victim: ObjectId) -> (usize, usize) {
    runner.cast(murder).target_object(victim).commit();
    let before = hand(&runner);
    runner.pass_both_players();
    assert_eq!(runner.state().objects[&victim].zone, Zone::Graveyard);
    let triggered = runner.state().stack.len();
    runner.advance_until_stack_empty();
    (triggered, hand(&runner) - before)
}

#[test]
fn hateful_eidolon_counts_my_auras_on_the_dead_creature() {
    for (mine, theirs, expected) in [(2, 1, (1, 2)), (0, 1, (1, 0)), (0, 0, (0, 0))] {
        let mut scenario = board();
        scenario.add_creature_from_oracle(P0, "Hateful Eidolon", 1, 2, EIDOLON);
        let victim = scenario.add_creature(P1, "Test Victim", 2, 2).id();
        let mut auras = Vec::new();
        for (player, count) in [(P0, mine), (P1, theirs)] {
            for _ in 0..count {
                auras.push(aura(&mut scenario, player));
            }
        }
        let kill = spell(&mut scenario, "Murder", true, MURDER);
        let mut runner = scenario.build();
        for aura in auras {
            attach::attach_to(runner.state_mut(), aura, victim);
        }
        assert_eq!(
            murder(runner, kill, victim),
            expected,
            "{mine} Auras of mine, {theirs} of theirs"
        );
    }
}

/// Rulings: it triggers for each enchanted creature that dies at the same time, itself included, and
/// counts the Auras that are destroyed together with them.
#[test]
fn hateful_eidolon_sees_everything_that_is_destroyed_with_it() {
    let mut scenario = board();
    let eidolon = scenario
        .add_creature_from_oracle(P0, "Hateful Eidolon", 1, 2, EIDOLON)
        .id();
    let victim = scenario.add_creature(P1, "Test Victim", 2, 2).id();
    scenario.add_creature(P1, "Test Bystander", 2, 2);
    let auras = [
        (aura(&mut scenario, P0), eidolon),
        (aura(&mut scenario, P0), victim),
        (aura(&mut scenario, P0), victim),
    ];
    let vengeance = spell(&mut scenario, "Akroma's Vengeance", false, VENGEANCE);
    let mut runner = scenario.build();
    for (aura, host) in auras {
        attach::attach_to(runner.state_mut(), aura, host);
    }
    runner.cast(vengeance).commit();
    let before = hand(&runner);
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().objects[&eidolon].zone, Zone::Graveyard);
    assert_eq!(runner.state().objects[&victim].zone, Zone::Graveyard);
    assert_eq!(hand(&runner) - before, 3);
}

/// Ruling: "the last ability will trigger just once per equipped creature."
#[test]
fn stone_haven_outfitter_draws_for_my_equipped_creature() {
    for (owner, equipment, expected) in [(P0, 2, (1, 1)), (P0, 0, (0, 0)), (P1, 1, (0, 0))] {
        let mut scenario = board();
        scenario.add_creature_from_oracle(P0, "Stone Haven Outfitter", 2, 2, OUTFITTER);
        let victim = scenario.add_creature(owner, "Test Victim", 2, 2).id();
        let equipment: Vec<_> = (0..equipment)
            .map(|_| {
                scenario
                    .add_artifact_from_oracle(owner, "Bonesplitter", BONESPLITTER)
                    .with_subtypes(vec!["Equipment"])
                    .id()
            })
            .collect();
        let kill = spell(&mut scenario, "Murder", true, MURDER);
        let mut runner = scenario.build();
        for piece in equipment {
            attach::attach_to(runner.state_mut(), piece, victim);
        }
        assert_eq!(murder(runner, kill, victim), expected, "{owner:?}");
    }
}

/// Kestia bestowed on one creature still sees another enchanted creature attack.
#[test]
fn kestia_as_an_aura_sees_every_enchanted_creature() {
    for (enchanted, drawn) in [(true, 1), (false, 0)] {
        let mut scenario = board();
        let kestia = scenario
            .add_creature_from_oracle(P0, "Kestia, the Cultivator", 4, 4, KESTIA)
            .as_enchantment()
            .id();
        let host = scenario.add_creature(P0, "Test Host", 2, 2).id();
        let attacker = scenario.add_creature(P0, "Test Attacker", 2, 2).id();
        let strength = aura(&mut scenario, P0);
        let mut runner = scenario.build();
        runner.attach_as_bestowed_aura(kestia, host);
        let on = if enchanted { attacker } else { host };
        attach::attach_to(runner.state_mut(), strength, on);
        runner.advance_to_combat();
        let before = hand(&runner);
        runner
            .declare_attackers(&[(attacker, AttackTarget::Player(P1))])
            .expect("the attack");
        runner.advance_until_stack_empty();
        assert_eq!(hand(&runner) - before, drawn);
    }
}
