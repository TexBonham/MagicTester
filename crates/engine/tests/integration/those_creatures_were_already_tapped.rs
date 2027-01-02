//! "Tap X target creatures. Put a stun counter on each of those creatures": those creatures are
//! the targets, also the ones that were tapped before.

use engine::game::combat::AttackTarget;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaCostShard, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const LOST_IN_THE_MAZE: &str = "Flash\nWhen this enchantment enters, tap X target creatures. Put a stun counter on each of those creatures you don't control. (If a permanent with a stun counter would become untapped, remove one from it instead.)\nTapped creatures you control have hexproof.";
const WINTER_BLAST: &str =
    "Tap X target creatures. Winter Blast deals 2 damage to each of those creatures with flying.";
const CHOKING_VINES: &str = "Cast this spell only during the declare blockers step.\nX target attacking creatures become blocked. Choking Vines deals 1 damage to each of those creatures. (This spell works on creatures that can't be blocked.)";
const ENERGY_ARC: &str = "Untap any number of target creatures. Prevent all combat damage that would be dealt to and dealt by those creatures this turn.";
const URGE_TO_FEED: &str = "Target creature gets -3/-3 until end of turn. You may tap any number of untapped Vampire creatures you control. If you do, put a +1/+1 counter on each of those Vampires.";

fn tap(runner: &mut GameRunner, id: ObjectId) {
    runner.state_mut().objects.get_mut(&id).unwrap().tapped = true;
}

fn counters(runner: &GameRunner, id: ObjectId, kind: &CounterType) -> u32 {
    let object = &runner.state().objects[&id];
    object
        .counters(Reader::Outside)
        .get(kind)
        .copied()
        .unwrap_or(0)
}

fn x_and(shard: ManaCostShard) -> ManaCost {
    ManaCost::Cost {
        shards: vec![ManaCostShard::X, shard],
        generic: 0,
    }
}

fn mana(kind: ManaType, count: usize) -> Vec<ManaUnit> {
    vec![ManaUnit::new(kind, ObjectId(0), false, vec![]); count]
}

/// Passes priority until the stack is empty, giving each question for targets these.
fn settle(runner: &mut GameRunner, targets: &[ObjectId]) {
    for _ in 0..40 {
        match &runner.state().waiting_for {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return,
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            WaitingFor::TriggerTargetSelection { selection, .. } => {
                let target = targets.get(selection.current_slot).copied();
                runner
                    .act(GameAction::ChooseTarget {
                        target: target.map(engine::types::ability::TargetRef::Object),
                    })
                    .unwrap();
            }
            other => panic!("an unexpected question: {other:?}"),
        }
    }
    panic!("the stack never emptied");
}

#[test]
fn lost_in_the_maze_stuns_the_creature_that_was_already_tapped() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let tapped = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
    let untapped = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let mine = scenario.add_creature(P0, "Runeclaw Bear", 2, 2).id();
    let bystander = scenario.add_creature(P1, "Gray Ogre", 2, 2).id();
    let maze = scenario
        .add_enchantment_to_hand_from_oracle(P0, "Lost in the Maze", LOST_IN_THE_MAZE)
        .with_mana_cost(x_and(ManaCostShard::Blue))
        .id();
    scenario.with_mana_pool(P0, mana(ManaType::Blue, 4));
    let mut runner = scenario.build();
    tap(&mut runner, tapped);
    tap(&mut runner, bystander);
    drop(runner.cast(maze).x(3).commit());
    settle(&mut runner, &[tapped, untapped, mine]);
    assert_eq!(counters(&runner, tapped, &CounterType::Stun), 1);
    assert_eq!(counters(&runner, untapped, &CounterType::Stun), 1);
    assert!(runner.state().objects[&untapped].tapped);
    assert!(runner.state().objects[&mine].tapped);
    assert_eq!(
        counters(&runner, mine, &CounterType::Stun),
        0,
        "only those I don't control"
    );
    assert_eq!(
        counters(&runner, bystander, &CounterType::Stun),
        0,
        "no target"
    );
}

#[test]
fn winter_blast_damages_the_flyer_that_was_already_tapped() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let tapped = scenario.add_creature(P1, "Wind Drake", 2, 2).flying().id();
    let untapped = scenario
        .add_creature(P1, "Snapping Drake", 3, 2)
        .flying()
        .id();
    let ground = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
    let blast = scenario
        .add_spell_to_hand_from_oracle(P0, "Winter Blast", false, WINTER_BLAST)
        .with_mana_cost(x_and(ManaCostShard::Green))
        .id();
    scenario.with_mana_pool(P0, mana(ManaType::Green, 4));
    let mut runner = scenario.build();
    tap(&mut runner, tapped);
    runner
        .cast(blast)
        .x(3)
        .target_objects(&[tapped, untapped, ground])
        .resolve();
    for id in [untapped, tapped] {
        let object = &runner.state().objects[&id];
        assert_eq!(
            object.zone,
            Zone::Graveyard,
            "{}: tapped {}, damage {}, waiting for {:?}, stack {:?}",
            object.name,
            object.tapped,
            object.damage_marked(Reader::Outside),
            runner.state().waiting_for,
            runner.state().stack
        );
    }
    assert_eq!(runner.state().objects[&ground].zone, Zone::Battlefield);
}

#[test]
fn choking_vines_damages_the_creatures_it_blocked() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Plains"; 4]);
    }
    let caught = scenario.add_creature(P0, "Eager Cadet", 1, 1).id();
    let free = scenario
        .add_creature(P0, "Mons's Goblin Raiders", 1, 1)
        .id();
    let vines = scenario
        .add_spell_to_hand_from_oracle(P1, "Choking Vines", true, CHOKING_VINES)
        .with_mana_cost(x_and(ManaCostShard::Green))
        .id();
    let mut runner = scenario.build();
    runner.advance_to_combat();
    runner
        .declare_attackers(&[caught, free].map(|id| (id, AttackTarget::Player(P1))))
        .unwrap();
    for _ in 0..10 {
        let action = match runner.state().waiting_for {
            WaitingFor::Priority { player: P1 }
                if runner.state().phase == Phase::DeclareBlockers =>
            {
                break
            }
            WaitingFor::DeclareBlockers { .. } => GameAction::DeclareBlockers {
                assignments: vec![],
            },
            _ => GameAction::PassPriority,
        };
        runner.act(action).unwrap();
    }
    for unit in mana(ManaType::Green, 2) {
        let _ = runner.state_mut().add_mana_to_pool(P1, unit);
    }
    runner.cast(vines).x(1).target_object(caught).resolve();
    assert_eq!(runner.state().objects[&caught].zone, Zone::Graveyard);
    assert_eq!(runner.state().objects[&free].zone, Zone::Battlefield);
}

#[test]
fn energy_arc_covers_the_attacker_that_was_untapped_anyway() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Plains"; 4]);
    }
    let vigilant = scenario
        .add_creature(P0, "Serra Angel", 4, 4)
        .vigilance()
        .id();
    let bears = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let giant = scenario.add_creature(P0, "Hill Giant", 3, 3).id();
    let arc = scenario
        .add_spell_to_hand_from_oracle(P0, "Energy Arc", true, ENERGY_ARC)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    runner.advance_to_combat();
    runner
        .declare_attackers(&[vigilant, bears, giant].map(|id| (id, AttackTarget::Player(P1))))
        .unwrap();
    runner
        .cast(arc)
        .target_objects(&[vigilant, bears])
        .resolve();
    runner.combat_damage();
    assert_eq!(runner.life(P1), 17, "only the Giant's damage is dealt");
}

#[test]
fn urge_to_feed_still_counts_the_vampires_that_were_tapped() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let victim = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let [chosen, idle] = [(); 2].map(|()| {
        scenario
            .add_creature(P0, "Vampire Lacerator", 2, 2)
            .with_subtypes(vec!["Vampire"])
            .id()
    });
    let urge = scenario
        .add_spell_to_hand_from_oracle(P0, "Urge to Feed", true, URGE_TO_FEED)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    runner
        .cast(urge)
        .target_object(victim)
        .accept_optional()
        .effect_zone(&[chosen])
        .resolve();
    let plus = CounterType::Plus1Plus1;
    assert_eq!(runner.state().objects[&victim].zone, Zone::Graveyard);
    assert_eq!(counters(&runner, chosen, &plus), 1);
    assert_eq!(counters(&runner, idle, &plus), 0);
}
