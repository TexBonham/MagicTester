//! "Sacrifice an artifact or creature with mana value X" as a cost: X is chosen among the mana
//! values that can be sacrificed, and only a permanent with that mana value pays for it.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCostShard::{Black, Red};
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{
    activate_until, can_cast, cast_until, settle, settle_until, zone, Answers,
};

const NAHIRIS_SACRIFICE: &str = "As an additional cost to cast this spell, sacrifice an artifact or creature with mana value X.\nNahiri's Sacrifice deals X damage divided as you choose among any number of target creatures.";
const SIDISI: &str = "{T}, Sacrifice a creature you control with mana value X other than Sidisi: Return target creature card with mana value X plus 1 from your graveyard to the battlefield. Activate only as a sorcery.";
const SCRAP_WELDER: &str = "{T}, Sacrifice an artifact with mana value X: Return target artifact card with mana value less than X from your graveyard to the battlefield. It gains haste until end of turn.";

fn cost(shards: &[ManaCostShard], generic: u32) -> ManaCost {
    ManaCost::Cost {
        shards: shards.to_vec(),
        generic,
    }
}

fn generic(amount: u32) -> ManaCost {
    cost(&[], amount)
}

fn table() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario
}

fn range(runner: &GameRunner) -> (u32, u32) {
    let WaitingFor::ChooseXValue { min, max, .. } = runner.state().waiting_for else {
        panic!("X is chosen now: {:?}", runner.waiting_for_kind());
    };
    (min, max)
}

fn refused(runner: &mut GameRunner, x: u32) -> bool {
    runner.act(GameAction::ChooseX { value: x }).is_err()
}

fn offered(answers: &Answers, prompt: &str) -> Vec<ObjectId> {
    let asked = answers.asked.iter().find(|asked| asked.prompt == prompt);
    asked.map(|asked| asked.offered.clone()).unwrap_or_default()
}

fn nahiris_sacrifice(scenario: &mut GameScenario) -> ObjectId {
    for _ in 0..2 {
        scenario.add_basic_land(P0, ManaColor::Red);
    }
    scenario
        .add_spell_to_hand_from_oracle(P0, "Nahiri's Sacrifice", false, NAHIRIS_SACRIFICE)
        .with_mana_cost(cost(&[Red], 1))
        .id()
}

#[test]
fn nahiris_sacrifice_divides_the_mana_value_of_what_went() {
    let mut scenario = table();
    let spell = nahiris_sacrifice(&mut scenario);
    let mine = |scenario: &mut GameScenario, name, size, value| {
        let mut card = scenario.add_creature(P0, name, size, size);
        card.with_mana_cost(generic(value)).id()
    };
    let courser = mine(&mut scenario, "Centaur Courser", 3, 3);
    let drake = mine(&mut scenario, "Wind Drake", 2, 3);
    let memnite = mine(&mut scenario, "Memnite", 1, 0);
    let bears = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
    let vanguard = scenario.add_creature(P1, "Elite Vanguard", 2, 1).id();
    let mut runner = scenario.build();
    assert!(can_cast(&runner, spell));

    let mut answers = Answers {
        targets: vec![TargetRef::Object(bears), TargetRef::Object(vanguard)],
        x: 3,
        picks: vec![courser],
        ..Answers::default()
    };
    cast_until(&mut runner, spell, "ChooseXValue", &mut answers);
    assert_eq!(range(&runner), (0, 3));
    assert!(refused(&mut runner, 1), "nothing with mana value 1");
    settle_until(&mut runner, "DistributeAmong", &mut answers);
    runner
        .act(GameAction::DistributeAmong {
            distribution: vec![
                (TargetRef::Object(bears), 2),
                (TargetRef::Object(vanguard), 1),
            ],
        })
        .expect("three damage divided");
    settle(&mut runner, &mut answers);

    assert_eq!(offered(&answers, "PayCost"), vec![courser, drake]);
    assert_eq!(zone(&runner, courser), Zone::Graveyard);
    assert_eq!(zone(&runner, memnite), Zone::Battlefield);
    assert_eq!(zone(&runner, bears), Zone::Graveyard);
    assert_eq!(zone(&runner, vanguard), Zone::Graveyard);
}

#[test]
fn nahiris_sacrifice_needs_something_to_sacrifice() {
    let mut scenario = table();
    let spell = nahiris_sacrifice(&mut scenario);
    scenario.add_creature(P1, "Grizzly Bears", 2, 2);
    let runner = scenario.build();
    assert!(!can_cast(&runner, spell));
}

#[test]
fn sidisi_returns_a_creature_that_costs_one_more() {
    let mut scenario = table();
    let sidisi = scenario
        .add_creature_from_oracle(P0, "Sidisi, Regent of the Mire", 1, 3, SIDISI)
        .with_mana_cost(cost(&[Black], 1))
        .id();
    let drake = scenario
        .add_creature(P0, "Wind Drake", 2, 2)
        .with_mana_cost(generic(3))
        .id();
    let memnite = scenario
        .add_creature(P0, "Memnite", 1, 1)
        .with_mana_cost(generic(0))
        .id();
    let mut dead = |name, value| {
        let mut card = scenario.add_creature_to_graveyard(P0, name, 3, 3);
        card.with_mana_cost(generic(value)).id()
    };
    let courser = dead("Centaur Courser", 3);
    let giant = dead("Hill Giant", 4);
    let mut runner = scenario.build();

    let mut answers = Answers {
        targets: vec![TargetRef::Object(giant)],
        x: 3,
        picks: vec![drake],
        ..Answers::default()
    };
    activate_until(&mut runner, sidisi, 0, "ChooseXValue", &mut answers);
    assert_eq!(range(&runner), (3, 3), "a card with mana value X plus 1");
    assert!(refused(&mut runner, 2), "Sidisi can't go for its own cost");
    assert!(refused(&mut runner, 0), "no card with mana value 1");
    settle(&mut runner, &mut answers);
    assert_eq!(zone(&runner, drake), Zone::Graveyard);
    assert_eq!(zone(&runner, memnite), Zone::Battlefield);
    assert_eq!(zone(&runner, giant), Zone::Battlefield);
    assert_eq!(zone(&runner, courser), Zone::Graveyard);
}

#[test]
fn scrap_welder_returns_a_cheaper_artifact() {
    let mut scenario = table();
    let welder = scenario
        .add_creature_from_oracle(P0, "Scrap Welder", 3, 3, SCRAP_WELDER)
        .id();
    let juggernaut = scenario
        .add_creature(P0, "Juggernaut", 5, 3)
        .as_artifact_creature()
        .with_mana_cost(generic(4))
        .id();
    let mut dead = |name, value| {
        let mut card = scenario.add_artifact_to_graveyard(P0, name);
        card.with_mana_cost(generic(value)).id()
    };
    let same = dead("Icy Manipulator", 4);
    let jar = dead("Welding Jar", 0);
    let gnomes = dead("Bottle Gnomes", 3);
    let mut runner = scenario.build();

    let mut answers = Answers {
        targets: vec![TargetRef::Object(gnomes)],
        x: 4,
        picks: vec![juggernaut],
        ..Answers::default()
    };
    activate_until(&mut runner, welder, 0, "ChooseXValue", &mut answers);
    settle(&mut runner, &mut answers);
    assert_eq!(offered(&answers, "TargetSelection"), vec![jar, gnomes]);
    assert_eq!(zone(&runner, juggernaut), Zone::Graveyard);
    assert_eq!(zone(&runner, gnomes), Zone::Battlefield);
    assert_eq!(zone(&runner, same), Zone::Graveyard);
}
