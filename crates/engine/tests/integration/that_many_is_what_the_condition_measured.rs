//! "If you control five or more Deserts, create that many ...": where the event has no number of
//! its own (a step begins, a spell is cast), "that many" is the number that the condition measured.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const TELLAH: &str = "Whenever you cast a noncreature spell, create a 1/1 colorless Hero creature token. If four or more mana was spent to cast that spell, draw two cards. If eight or more mana was spent to cast that spell, sacrifice Tellah and it deals that much damage to each opponent.";
const DOOM: &str = "This enchantment enters with a doom counter on it.\nWhenever you cast a spell with mana value equal to the number of doom counters on this enchantment, this enchantment deals that much damage to any target. Then put a doom counter on this enchantment.";
const SKINRIPPER: &str = "Menace\n{2}, Sacrifice another creature or enchantment: Put a +1/+1 counter on this creature.\nAt the beginning of your end step, if you sacrificed one or more permanents this turn, this creature deals that much damage to any target.";
const DESERT_WARFARE: &str = "Whenever you sacrifice a Desert and whenever a Desert card is put into your graveyard from your hand or library, put that card onto the battlefield under your control at the beginning of your next end step.\nAt the beginning of combat on your turn, if you control five or more Deserts, create that many 1/1 red, green, and white Sand Warrior creature tokens. They gain haste.";
const WEDDING_RING: &str = "Whenever an opponent who controls an artifact named Wedding Ring gains life during their turn, you gain that much life.";

fn mana(count: usize) -> Vec<ManaUnit> {
    vec![ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]); count]
}

fn libraries(scenario: &mut GameScenario) {
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Plains"; 8]);
    }
}

/// Passes priority until `stop`, aiming each trigger at P1.
fn run_until(runner: &mut GameRunner, stop: impl Fn(&GameRunner) -> bool) {
    for _ in 0..80 {
        if stop(runner) {
            return;
        }
        let action = match runner.state().waiting_for {
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::TriggerTargetSelection { .. } => GameAction::ChooseTarget {
                target: Some(TargetRef::Player(P1)),
            },
            WaitingFor::DeclareAttackers { .. } => {
                runner.declare_attackers(&[]).unwrap();
                continue;
            }
            ref other => panic!("an unexpected question: {other:?}"),
        };
        runner.act(action).unwrap();
    }
    panic!("never reached: {:?}", runner.state().waiting_for);
}

fn settled(runner: &GameRunner) -> bool {
    runner.state().stack.is_empty()
        && matches!(runner.state().waiting_for, WaitingFor::Priority { .. })
}

#[test]
fn tellah_deals_the_mana_that_was_spent() {
    for (spent, life, drawn, gone) in [(9, 11, 2, true), (7, 20, 2, false), (3, 20, 0, false)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        libraries(&mut scenario);
        let tellah = scenario
            .add_creature_from_oracle(P0, "Tellah, Great Sage", 3, 3, TELLAH)
            .id();
        let spell = scenario
            .add_spell_to_hand_from_oracle(P0, "Peace", true, "You gain 1 life.")
            .with_mana_cost(ManaCost::generic(spent))
            .id();
        scenario.with_mana_pool(P0, mana(spent as usize));
        let mut runner = scenario.build();
        drop(runner.cast(spell).commit());
        run_until(&mut runner, settled);
        assert_eq!(runner.life(P1), life, "{spent} mana");
        assert_eq!(runner.state().players[0].hand.len(), drawn, "{spent} mana");
        assert_eq!(
            runner.state().objects[&tellah].zone == Zone::Graveyard,
            gone,
            "{spent} mana"
        );
    }
}

/// Imminent Doom with three counters; P0 casts a spell of mana value 3 and, in response to the
/// trigger if `answered`, another one.
fn imminent_doom(answered: bool) -> GameRunner {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    libraries(&mut scenario);
    let doom = scenario
        .add_enchantment_from_oracle(P0, "Imminent Doom", DOOM)
        .id();
    let spells = [(); 2].map(|()| {
        scenario
            .add_spell_to_hand_from_oracle(P0, "Peace", true, "You gain 1 life.")
            .with_mana_cost(ManaCost::generic(3))
            .id()
    });
    scenario.with_mana_pool(P0, mana(6));
    let mut runner = scenario.build();
    let doom_counter = CounterType::Generic("doom".to_string());
    runner
        .state_mut()
        .objects
        .get_mut(&doom)
        .unwrap()
        .counters_mut(Reader::Outside)
        .insert(doom_counter.clone(), 3);
    drop(runner.cast(spells[0]).target_players(&[P1]).commit());
    if answered {
        run_until(&mut runner, |runner| {
            runner.state().stack.len() == 2
                && matches!(
                    runner.state().waiting_for,
                    WaitingFor::Priority { player: P0 }
                )
        });
        drop(runner.cast(spells[1]).target_players(&[P1]).commit());
    }
    run_until(&mut runner, settled);
    let counters = runner.state().objects[&doom].counters(Reader::Outside);
    assert_eq!(
        counters.get(&doom_counter).copied(),
        Some(if answered { 5 } else { 4 })
    );
    runner
}

#[test]
fn imminent_doom_deals_what_it_counted_as_it_triggered() {
    assert_eq!(imminent_doom(false).life(P1), 17);
    assert_eq!(
        imminent_doom(true).life(P1),
        14,
        "both abilities deal 3, though the second one adds a counter first"
    );
}

#[test]
fn sawblade_skinripper_deals_one_for_each_sacrificed_permanent() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PostCombatMain);
    libraries(&mut scenario);
    let ripper = scenario
        .add_creature_from_oracle(P0, "Sawblade Skinripper", 3, 2, SKINRIPPER)
        .id();
    let fodder = [(); 2].map(|()| scenario.add_creature(P0, "Squire", 1, 2).id());
    scenario.with_mana_pool(P0, mana(4));
    let mut runner = scenario.build();
    for victim in fodder {
        runner.activate(ripper, 0).pay_with(&[victim]).resolve();
    }
    run_until(&mut runner, |runner| runner.state().active_player == P1);
    assert_eq!(runner.life(P1), 18);
}

#[test]
fn desert_warfare_makes_as_many_as_there_are_deserts() {
    for (deserts, warriors) in [(6, 6), (4, 0)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        libraries(&mut scenario);
        scenario.add_enchantment_from_oracle(P0, "Desert Warfare", DESERT_WARFARE);
        for _ in 0..deserts {
            scenario
                .add_land(P0, "Desert")
                .with_subtypes(vec!["Desert"]);
        }
        let mut runner = scenario.build();
        run_until(&mut runner, |runner| {
            runner.state().phase == Phase::BeginCombat && settled(runner)
        });
        let names = runner.battlefield_names();
        assert_eq!(
            names.iter().filter(|name| *name == "Sand Warrior").count(),
            warriors,
            "{deserts} Deserts"
        );
    }
}

/// The event's own number stays: the condition measures the Rings, "that much" is the life.
#[test]
fn wedding_ring_still_reads_the_life_that_was_gained() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    libraries(&mut scenario);
    scenario.add_artifact_from_oracle(P1, "Wedding Ring", WEDDING_RING);
    scenario.add_artifact_from_oracle(P0, "Wedding Ring", WEDDING_RING);
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Angel's Mercy", true, "You gain 7 life.")
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    runner.cast(spell).resolve();
    run_until(&mut runner, settled);
    assert_eq!(runner.life(P0), 27);
    assert_eq!(runner.life(P1), 27);
}
