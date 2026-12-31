//! CR 608.2c: "Whenever enchanted creature attacks, put a +1/+1 counter on it. Then if it has
//! three or more +1/+1 counters on it, sacrifice this Aura" counts the creature's counters
//! (the Ordeals). Where "it" is the source itself, the source's counters count (Strixhaven
//! Stadium).

use engine::game::combat::AttackTarget;
use engine::game::effects::attach::attach_to;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::counter::CounterType;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const ORDEAL_OF_HELIOD: &str = "Enchant creature\nWhenever enchanted creature attacks, put a +1/+1 counter on it. Then if it has three or more +1/+1 counters on it, sacrifice this Aura.\nWhen you sacrifice this Aura, you gain 10 life.";
const STRIXHAVEN_STADIUM: &str = "{T}: Add {C}. Put a point counter on this artifact.\nWhenever a creature deals combat damage to you, remove a point counter from this artifact.\nWhenever a creature you control deals combat damage to an opponent, put a point counter on this artifact. Then if it has ten or more point counters on it, remove them all and that player loses the game.";

fn plus_counters(runner: &GameRunner, id: ObjectId) -> u32 {
    runner.state().objects[&id]
        .counters(Reader::Outside)
        .get(&CounterType::Plus1Plus1)
        .copied()
        .unwrap_or(0)
}

/// The enchanted 2/2 attacks beside a creature with five counters. Returns where the Ordeal is
/// after its trigger.
fn ordeal_after_an_attack(counters: u32) -> Zone {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let bear = scenario
        .add_creature(P0, "Grizzly Bears", 2, 2)
        .with_plus_counters(counters)
        .id();
    let companion = scenario
        .add_creature(P0, "Hill Giant", 3, 3)
        .with_plus_counters(5)
        .id();
    let ordeal = scenario
        .add_enchantment_from_oracle(P0, "Ordeal of Heliod", "")
        .with_subtypes(vec!["Aura"])
        .from_oracle_text_with_keywords(&["Enchant"], ORDEAL_OF_HELIOD)
        .id();
    let mut runner = scenario.build();
    attach_to(runner.state_mut(), ordeal, bear);
    runner.advance_to_combat();
    runner
        .declare_attackers(&[
            (companion, AttackTarget::Player(P1)),
            (bear, AttackTarget::Player(P1)),
        ])
        .expect("both creatures attack");
    runner.advance_until_stack_empty();
    assert_eq!(plus_counters(&runner, bear), counters + 1);
    assert_eq!(plus_counters(&runner, companion), 5);
    let zone = runner.state().objects[&ordeal].zone;
    let gained = if zone == Zone::Graveyard { 10 } else { 0 };
    assert_eq!(runner.life(P0), 20 + gained, "the reward comes with it");
    zone
}

#[test]
fn an_ordeal_ends_with_the_creatures_third_counter() {
    assert_eq!(ordeal_after_an_attack(0), Zone::Battlefield);
    assert_eq!(ordeal_after_an_attack(1), Zone::Battlefield);
    assert_eq!(ordeal_after_an_attack(2), Zone::Graveyard);
}

/// Here "it" is the Stadium: the counters of the creature that dealt the damage don't count.
#[test]
fn strixhaven_stadium_counts_its_own_points() {
    for (points, creature_counters, wins) in [(9, 0, true), (3, 12, false)] {
        let point = CounterType::Generic("point".to_string());
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        scenario.with_life(P1, 100);
        let stadium = scenario
            .add_artifact_from_oracle(P0, "Strixhaven Stadium", STRIXHAVEN_STADIUM)
            .id();
        scenario.with_counter(stadium, point, points);
        let bear = scenario
            .add_creature(P0, "Grizzly Bears", 2, 2)
            .with_plus_counters(creature_counters)
            .id();
        let mut runner = scenario.build();
        runner.advance_to_combat();
        runner
            .declare_attackers(&[(bear, AttackTarget::Player(P1))])
            .expect("the creature attacks");
        runner.combat_damage();
        runner.advance_until_stack_empty();
        assert_eq!(
            matches!(runner.state().waiting_for, WaitingFor::GameOver { .. }),
            wins,
            "{points} points before"
        );
    }
}
