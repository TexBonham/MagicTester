//! CR 603.4: "At the beginning of your upkeep, if [condition], ..." doesn't trigger while the
//! condition is false, whichever reader knows the condition (rulings of March of the Canonized,
//! Impending Disaster, Obscura Ascendancy). True when it triggers, false when it resolves: nothing
//! happens.

use engine::game::combat::AttackTarget;
use engine::game::keywords::has_keyword;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::{ManaCost, ManaCostShard, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const MARCH: &str = "When this enchantment enters, create X 1/1 white Vampire creature tokens with lifelink.\nAt the beginning of your upkeep, if your devotion to white and black is seven or greater, create a 4/3 white and black Vampire Demon creature token with flying.";
const IMPENDING_DISASTER: &str = "At the beginning of your upkeep, if there are seven or more lands on the battlefield, sacrifice this enchantment and destroy all lands.";
const SKIZZIK: &str = "Kicker {R} (You may pay an additional {R} as you cast this spell.)\nTrample, haste\nAt the beginning of the end step, if this creature wasn't kicked, sacrifice it.";
const KYOSHI: &str = "Whenever this creature attacks, if you control eight or more lands, creatures you control get +2/+2 until end of turn.";
const HUMILIATOR: &str = "Metalcraft \u{2014} Whenever this creature attacks, if you control three or more artifacts, creatures your opponents control lose all abilities and have base power and toughness 1/1 until end of turn.";
const RUMBLER: &str = "Whenever this creature attacks, if it doesn't have first strike, put a first strike counter on it.\nWhenever this creature attacks, if it has first strike, it gains double strike until end of turn.";
const OBSCURA: &str = "Whenever you cast a spell, if its mana value is equal to 1 plus the number of soul counters on this enchantment, put a soul counter on this enchantment, then create a 2/2 white Spirit creature token with flying.\nAs long as there are five or more soul counters on this enchantment, Spirits you control get +3/+3.";
const SCRAPSHOOTER: &str = "Gift a card (You may promise an opponent a gift as you cast this spell. If you do, when it enters, they draw a card.)\nReach\nWhen this creature enters, if the gift was promised, destroy target artifact or enchantment an opponent controls.";
const MURDER: &str = "Destroy target creature.";

fn board(phase: Phase) -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(phase);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Library Card"; 6]);
    }
    scenario
}

fn white(pips: usize) -> ManaCost {
    ManaCost::Cost {
        generic: 0,
        shards: vec![ManaCostShard::White; pips],
    }
}

fn tokens(runner: &GameRunner, name: &str) -> usize {
    let names = runner.battlefield_names();
    names.iter().filter(|found| *found == name).count()
}

/// P0's upkeep with March of the Canonized and a creature with that many white mana symbols.
fn march(devotion: usize) -> (GameRunner, ObjectId, ObjectId) {
    let mut scenario = board(Phase::Untap);
    scenario.add_enchantment_from_oracle(P0, "March of the Canonized", MARCH);
    let devoted = scenario
        .add_creature(P0, "Test Devotee", 2, 2)
        .with_mana_cost(white(devotion))
        .id();
    let murder = scenario
        .add_spell_to_hand_from_oracle(P0, "Murder", true, MURDER)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    runner.advance_to_upkeep();
    (runner, devoted, murder)
}

#[test]
fn march_of_the_canonized_triggers_only_with_devotion_seven() {
    let (runner, ..) = march(6);
    assert!(runner.state().stack.is_empty());

    let (mut runner, ..) = march(7);
    assert_eq!(runner.state().stack.len(), 1);
    runner.advance_until_stack_empty();
    assert_eq!(tokens(&runner, "Vampire Demon"), 1);
}

/// Ruling: "As the triggered ability tries to resolve, if your devotion to white and black is no
/// longer at least seven, the ability won't do anything."
#[test]
fn march_of_the_canonized_asks_again_as_it_resolves() {
    let (mut runner, devoted, murder) = march(7);
    assert_eq!(runner.state().stack.len(), 1);
    runner.cast(murder).target_object(devoted).commit();
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().objects[&devoted].zone, Zone::Graveyard);
    assert_eq!(tokens(&runner, "Vampire Demon"), 0);
}

#[test]
fn impending_disaster_waits_for_the_seventh_land() {
    for (lands, triggered) in [(6, 0), (7, 1)] {
        let mut scenario = board(Phase::Untap);
        scenario.add_enchantment_from_oracle(P0, "Impending Disaster", IMPENDING_DISASTER);
        for _ in 0..lands {
            scenario.add_land(P1, "Test Land");
        }
        let mut runner = scenario.build();
        runner.advance_to_upkeep();
        assert_eq!(runner.state().stack.len(), triggered, "{lands} lands");
        runner.advance_until_stack_empty();
        let left = tokens(&runner, "Test Land") + tokens(&runner, "Impending Disaster");
        assert_eq!(left, if triggered == 0 { lands + 1 } else { 0 });
    }
}

#[test]
fn skizzik_goes_when_it_was_not_kicked() {
    let mut scenario = board(Phase::PostCombatMain);
    let skizzik = scenario
        .add_creature_from_oracle(P0, "Skizzik", 5, 3, SKIZZIK)
        .id();
    let mut runner = scenario.build();
    runner.advance_to_end_step();
    assert_eq!(runner.state().stack.len(), 1);
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().objects[&skizzik].zone, Zone::Graveyard);
}

/// Cast for its kicker it stays: the ability doesn't trigger.
#[test]
fn a_kicked_skizzik_stays() {
    for kicked in [false, true] {
        let mut scenario = board(Phase::PostCombatMain);
        let skizzik = scenario
            .add_creature_to_hand_from_oracle(P0, "Skizzik", 5, 3, SKIZZIK)
            .with_mana_cost(ManaCost::generic(0))
            .id();
        let red = ManaUnit::new(ManaType::Red, ObjectId(0), false, vec![]);
        scenario.with_mana_pool(P0, vec![red]);
        let mut runner = scenario.build();
        let card_id = runner.state().objects[&skizzik].card_id;
        let mut action = GameAction::CastSpell {
            object_id: skizzik,
            card_id,
            targets: vec![],
            payment_mode: CastPaymentMode::Auto,
        };
        for _ in 0..20 {
            runner.act(action).expect("the cast goes on");
            action = match &runner.state().waiting_for {
                WaitingFor::OptionalCostChoice { .. } => GameAction::DecideOptionalCost {
                    index: if kicked { 0 } else { 1 },
                },
                _ if runner.state().stack.is_empty() => break,
                _ => GameAction::PassPriority,
            };
        }
        assert_eq!(runner.state().objects[&skizzik].zone, Zone::Battlefield);
        let left = runner.state().players[P0.0 as usize].mana_pool.total();
        assert_eq!(left, if kicked { 0 } else { 1 }, "the kicker is paid");
        runner.advance_to_end_step();
        assert_eq!(runner.state().stack.len(), usize::from(!kicked));
        runner.advance_until_stack_empty();
        let zone = if kicked {
            Zone::Battlefield
        } else {
            Zone::Graveyard
        };
        assert_eq!(runner.state().objects[&skizzik].zone, zone);
    }
}

/// P0 attacks alone with the creature: how many abilities trigger.
fn attack(scenario: GameScenario, attacker: ObjectId) -> (GameRunner, usize) {
    let mut runner = scenario.build();
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(attacker, AttackTarget::Player(P1))])
        .expect("the attack");
    let triggered = match &runner.state().waiting_for {
        WaitingFor::OrderTriggers { triggers, .. } => triggers.len(),
        _ => runner.state().stack.len(),
    };
    (runner, triggered)
}

#[test]
fn kyoshi_warrior_exemplars_count_the_lands_as_they_attack() {
    for (lands, triggered, power) in [(7, 0, 4), (8, 1, 6)] {
        let mut scenario = board(Phase::PreCombatMain);
        let warriors = scenario
            .add_creature_from_oracle(P0, "Kyoshi Warrior Exemplars", 4, 3, KYOSHI)
            .id();
        for _ in 0..lands {
            scenario.add_land(P0, "Test Land");
        }
        let (mut runner, found) = attack(scenario, warriors);
        assert_eq!(found, triggered, "{lands} lands");
        runner.advance_until_stack_empty();
        assert_eq!(
            runner.state().objects[&warriors].power(Reader::Outside),
            Some(power)
        );
    }
}

/// Ruling: "If you don't control three artifacts as Vedalken Humiliator's ability resolves, it has
/// no effect. If you do, the effect continues to apply even if you lose control of Vedalken
/// Humiliator or your artifacts later in the turn."
#[test]
fn vedalken_humiliator_counts_the_artifacts_no_more_once_it_has_resolved() {
    for (artifacts, triggered, power) in [(2, 0, 4), (3, 1, 1)] {
        let mut scenario = board(Phase::PreCombatMain);
        let humiliator = scenario
            .add_creature_from_oracle(P0, "Vedalken Humiliator", 3, 4, HUMILIATOR)
            .id();
        let humiliated = scenario.add_creature(P1, "Test Bear", 4, 4).flying().id();
        let trinkets: Vec<ObjectId> = (0..artifacts)
            .map(|_| {
                scenario
                    .add_creature(P0, "Test Trinket", 1, 1)
                    .as_artifact_creature()
                    .id()
            })
            .collect();
        let murder = scenario
            .add_spell_to_hand_from_oracle(P0, "Murder", true, MURDER)
            .with_mana_cost(ManaCost::generic(0))
            .id();
        let (mut runner, found) = attack(scenario, humiliator);
        assert_eq!(found, triggered, "{artifacts} artifacts");
        runner.advance_until_stack_empty();
        for lost in [false, true] {
            if lost {
                runner.cast(murder).target_object(trinkets[0]).resolve();
                assert_eq!(runner.state().objects[&trinkets[0]].zone, Zone::Graveyard);
            }
            let object = &runner.state().objects[&humiliated];
            assert_eq!(object.power(Reader::Outside), Some(power), "lost: {lost}");
            assert_eq!(has_keyword(object, &Keyword::Flying), triggered == 0);
        }
    }
}

/// Without first strike only the first ability triggers; it can't see what the counter brings.
#[test]
fn momentum_rumbler_triggers_once_for_each_attack() {
    let mut scenario = board(Phase::PreCombatMain);
    let rumbler = scenario
        .add_creature_from_oracle(P0, "Momentum Rumbler", 3, 3, RUMBLER)
        .id();
    let (mut runner, triggered) = attack(scenario, rumbler);
    assert_eq!(triggered, 1);
    runner.advance_until_stack_empty();
    let object = &runner.state().objects[&rumbler];
    assert!(has_keyword(object, &Keyword::FirstStrike));
    assert!(!has_keyword(object, &Keyword::DoubleStrike));
}

#[test]
fn obscura_ascendancy_asks_for_the_next_mana_value() {
    for (mana_value, spirits) in [(1, 1), (2, 0)] {
        let mut scenario = board(Phase::PreCombatMain);
        let obscura = scenario
            .add_enchantment_from_oracle(P0, "Obscura Ascendancy", OBSCURA)
            .id();
        let bears = scenario
            .add_creature_to_hand(P0, "Grizzly Bears", 2, 2)
            .with_mana_cost(ManaCost::generic(mana_value))
            .id();
        for _ in 0..mana_value {
            scenario.add_basic_land(P0, engine::types::mana::ManaColor::White);
        }
        let mut runner = scenario.build();
        runner.cast(bears).commit();
        assert_eq!(
            runner.state().stack.len(),
            1 + spirits,
            "mana value {mana_value}"
        );
        runner.advance_until_stack_empty();
        assert_eq!(tokens(&runner, "Spirit"), spirits);
        let counters = runner.state().objects[&obscura].counters(Reader::Outside);
        assert_eq!(counters.values().sum::<u32>() as usize, spirits);
    }
}

/// P0 casts Scrapshooter: how many of its abilities trigger, and whether the artifact is destroyed.
fn scrapshooter(promised: bool) -> (usize, bool) {
    let mut scenario = board(Phase::PreCombatMain);
    let artifact = scenario
        .add_artifact_from_oracle(P1, "Test Artifact", "")
        .id();
    let scrapshooter = scenario
        .add_creature_to_hand_from_oracle(P0, "Scrapshooter", 4, 4, SCRAPSHOOTER)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    let card_id = runner.state().objects[&scrapshooter].card_id;
    let mut triggered = 0;
    let mut action = GameAction::CastSpell {
        object_id: scrapshooter,
        card_id,
        targets: vec![],
        payment_mode: CastPaymentMode::Auto,
    };
    for _ in 0..40 {
        runner.act(action).expect("the cast goes on");
        let entered = runner.state().objects[&scrapshooter].zone == Zone::Battlefield;
        if entered {
            triggered = triggered.max(runner.state().stack.len());
        }
        action = match &runner.state().waiting_for {
            WaitingFor::OptionalCostChoice { .. } if promised => {
                GameAction::DecideOptionalCost { index: 0 }
            }
            WaitingFor::OptionalCostChoice { .. } => GameAction::DecideOptionalCost { index: 1 },
            WaitingFor::ChooseGiftRecipient { .. } => {
                GameAction::ChooseGiftRecipient { opponent: P1 }
            }
            WaitingFor::OrderTriggers { triggers, .. } => {
                triggered = triggered.max(triggers.len());
                GameAction::OrderTriggers {
                    order: (0..triggers.len()).collect(),
                }
            }
            WaitingFor::TriggerTargetSelection { .. } => GameAction::ChooseTarget {
                target: Some(engine::types::ability::TargetRef::Object(artifact)),
            },
            _ if entered && runner.state().stack.is_empty() => break,
            _ => GameAction::PassPriority,
        };
    }
    let destroyed = runner.state().objects[&artifact].zone == Zone::Graveyard;
    (triggered, destroyed)
}

#[test]
fn scrapshooter_without_the_gift_does_not_trigger() {
    assert_eq!(scrapshooter(false), (0, false));
    assert_eq!(scrapshooter(true), (2, true));
}
