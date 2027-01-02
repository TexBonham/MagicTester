//! "Hexproof from each of its colors" (Tam, Mindful First-Year) and "protection from each of its
//! colors" (Earnest Fellowship): the colors are those that the creature with the ability has now.

use engine::game::combat::AttackTarget;
use engine::game::layers::flush_layers;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

use crate::support::deck_play::{activate, cast_until, Answers};

const TAM: &str = "Each other creature you control has hexproof from each of its colors.\n{T}: Target creature you control becomes all colors until end of turn.";
const EARNEST_FELLOWSHIP: &str = "Each creature has protection from each of its colors.";

fn one(shard: ManaCostShard) -> ManaCost {
    ManaCost::Cost {
        shards: vec![shard],
        generic: 0,
    }
}

fn creature(
    scenario: &mut GameScenario,
    owner: PlayerId,
    name: &str,
    colors: &[ManaColor],
) -> ObjectId {
    scenario
        .add_creature(owner, name, 2, 2)
        .with_color(colors.to_vec())
        .id()
}

/// What P1's spell can target.
fn targets(runner: &GameRunner, spell: ObjectId) -> Vec<ObjectId> {
    let mut trial = GameRunner::from_state(runner.state().clone());
    trial
        .act(GameAction::PassPriority)
        .expect("P1's turn to act");
    cast_until(
        &mut trial,
        spell,
        "TargetSelection",
        &mut Answers::default(),
    );
    let WaitingFor::TargetSelection { target_slots, .. } = &trial.state().waiting_for else {
        unreachable!("the prompt is open");
    };
    let mut found: Vec<_> = target_slots[0]
        .legal_targets
        .iter()
        .filter_map(|target| match target {
            TargetRef::Object(id) => Some(*id),
            TargetRef::Player(_) => None,
        })
        .collect();
    found.sort();
    found
}

#[test]
fn tam_guards_the_others_from_their_own_colors() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_library_top(P0, &["Plains"; 2]);
    let tam = scenario
        .add_creature_from_oracle(P0, "Tam, Mindful First-Year", 2, 2, TAM)
        .with_color(vec![ManaColor::Green, ManaColor::Blue])
        .id();
    let bears = creature(&mut scenario, P0, "Grizzly Bears", &[ManaColor::Green]);
    let sliver = creature(&mut scenario, P0, "Metallic Sliver", &[]);
    let theirs = creature(&mut scenario, P1, "Centaur Courser", &[ManaColor::Green]);
    let mut spell = |name: &str, shard, text: &str| {
        scenario
            .add_spell_to_hand_from_oracle(P1, name, true, text)
            .with_mana_cost(one(shard))
            .id()
    };
    let growth = spell(
        "Giant Growth",
        ManaCostShard::Green,
        "Target creature gets +3/+3 until end of turn.",
    );
    let shock = spell(
        "Shock",
        ManaCostShard::Red,
        "Shock deals 2 damage to any target.",
    );
    scenario.add_basic_land(P1, ManaColor::Green);
    scenario.add_basic_land(P1, ManaColor::Red);
    let mut runner = scenario.build();
    flush_layers(runner.state_mut());

    // Not Tam itself, not the colorless one, and nothing of the opponent.
    assert_eq!(targets(&runner, growth), [tam, sliver, theirs]);
    assert_eq!(targets(&runner, shock), [tam, bears, sliver, theirs]);

    // The colors that it gets now count.
    activate(&mut runner, tam, 0, &mut Answers::targeting(&[bears]));
    assert_eq!(targets(&runner, shock), [tam, sliver, theirs]);
}

#[test]
fn earnest_fellowship_stops_a_blocker_of_the_same_color() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_enchantment_from_oracle(P0, "Earnest Fellowship", EARNEST_FELLOWSHIP);
    let red = creature(&mut scenario, P0, "Hill Giant", &[ManaColor::Red]);
    let red_blocker = creature(&mut scenario, P1, "Goblin Piker", &[ManaColor::Red]);
    let green_blocker = creature(&mut scenario, P1, "Grizzly Bears", &[ManaColor::Green]);
    let mut runner = scenario.build();
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(red, AttackTarget::Player(P1))])
        .expect("the red creature attacks");
    while !matches!(
        runner.state().waiting_for,
        WaitingFor::DeclareBlockers { .. }
    ) {
        runner
            .act(GameAction::PassPriority)
            .expect("priority passes");
    }
    let block = |blocker| {
        let mut trial = GameRunner::from_state(runner.state().clone());
        trial.declare_blockers(&[(blocker, red)]).is_ok()
    };
    assert!(!block(red_blocker));
    assert!(block(green_blocker));
}
