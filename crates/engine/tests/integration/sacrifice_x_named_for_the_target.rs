//! "Sacrifice X artifacts: Return target creature card with power X or less": X is chosen first,
//! then the target that it allows, and then exactly X artifacts are sacrificed.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{
    activate, activate_until, power_toughness, settle, tapped, zone, Answers,
};

const RUTHLESS_TECHNOMANCER: &str = "When this creature enters, you may sacrifice another creature you control. If you do, create a number of Treasure tokens equal to that creature's power.\n{2}{B}, Sacrifice X artifacts: Return target creature card with power X or less from your graveyard to the battlefield. X can't be 0.";
const CHAMPION_OF_STRAY_SOULS: &str = "{3}{B}{B}, {T}, Sacrifice X other creatures: Return X target creature cards from your graveyard to the battlefield.\n{5}{B}{B}: Put this card from your graveyard on top of your library.";
const GRIM_HIRELING: &str = "Whenever one or more creatures you control deal combat damage to a player, create two Treasure tokens.\n{B}, Sacrifice X Treasures: Target creature gets -X/-X until end of turn. Activate only as a sorcery.";
const TREASURE: &str = "{T}, Sacrifice this artifact: Add one mana of any color.";

fn table(swamps: usize) -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for _ in 0..swamps {
        scenario.add_basic_land(P0, ManaColor::Black);
    }
    scenario
}

fn treasures(scenario: &mut GameScenario, count: usize) -> Vec<ObjectId> {
    (0..count)
        .map(|_| {
            scenario
                .add_artifact_from_oracle(P0, "Treasure", TREASURE)
                .with_subtypes(vec!["Treasure"])
                .id()
        })
        .collect()
}

/// Two creatures with power 2 and one with power 4.
fn graveyard(scenario: &mut GameScenario) -> [ObjectId; 3] {
    [
        ("Grizzly Bears", 2, 2),
        ("Elite Vanguard", 2, 1),
        ("Alpine Grizzly", 4, 2),
    ]
    .map(|(name, power, toughness)| {
        scenario
            .add_creature_to_graveyard(P0, name, power, toughness)
            .id()
    })
}

fn in_zone(runner: &GameRunner, cards: &[ObjectId], wanted: Zone) -> usize {
    cards
        .iter()
        .filter(|id| zone(runner, **id) == wanted)
        .count()
}

fn object(id: ObjectId) -> TargetRef {
    TargetRef::Object(id)
}

#[test]
fn ruthless_technomancer_names_x_before_the_creature_card() {
    let mut scenario = table(3);
    let technomancer = scenario
        .add_creature_from_oracle(P0, "Ruthless Technomancer", 2, 4, RUTHLESS_TECHNOMANCER)
        .id();
    let artifacts = treasures(&mut scenario, 3);
    let [bears, vanguard, _] = graveyard(&mut scenario);
    let mut runner = scenario.build();

    let mut answers = Answers {
        targets: vec![object(bears)],
        x: 2,
        picks: artifacts.clone(),
        ..Answers::default()
    };
    activate_until(&mut runner, technomancer, 0, "ChooseXValue", &mut answers);
    let WaitingFor::ChooseXValue { min, max, .. } = runner.state().waiting_for else {
        unreachable!("the prompt is open");
    };
    assert_eq!((min, max), (2, 3), "the least power in the graveyard is 2");
    assert!(
        runner.act(GameAction::ChooseX { value: 1 }).is_err(),
        "nothing with power 1 or less"
    );
    settle(&mut runner, &mut answers);

    let asked = |prompt: &str| {
        let mut found = answers.asked.iter().filter(|asked| asked.prompt == prompt);
        found.next().map(|asked| asked.offered.clone())
    };
    assert_eq!(asked("TargetSelection"), Some(vec![bears, vanguard]));
    assert_eq!(zone(&runner, bears), Zone::Battlefield);
    assert_eq!(in_zone(&runner, &artifacts, Zone::Graveyard), 2);
}

#[test]
fn the_mana_doesnt_come_from_artifacts_that_x_needs() {
    let mut scenario = table(2);
    let technomancer = scenario
        .add_creature_from_oracle(P0, "Ruthless Technomancer", 2, 4, RUTHLESS_TECHNOMANCER)
        .id();
    let artifacts = treasures(&mut scenario, 3);
    let [bears, ..] = graveyard(&mut scenario);
    let mut runner = scenario.build();
    // One Treasure helps to pay {2}{B}, the other two are X.
    let mut answers = Answers {
        targets: vec![object(bears)],
        x: 2,
        picks: artifacts.clone(),
        ..Answers::default()
    };
    activate(&mut runner, technomancer, 0, &mut answers);
    assert_eq!(zone(&runner, bears), Zone::Battlefield);
    assert_eq!(in_zone(&runner, &artifacts, Zone::Graveyard), 3);
}

#[test]
fn champion_of_stray_souls_returns_as_many_as_it_sacrificed() {
    for x in [0, 2] {
        let mut scenario = table(5);
        let champion = scenario
            .add_creature_from_oracle(P0, "Champion of Stray Souls", 4, 4, CHAMPION_OF_STRAY_SOULS)
            .id();
        let others: Vec<ObjectId> = (0..3).map(|_| scenario.add_vanilla(P0, 1, 1)).collect();
        let dead = graveyard(&mut scenario);
        let mut runner = scenario.build();
        let mut answers = Answers {
            targets: vec![object(dead[0]), object(dead[2])],
            x,
            picks: others.clone(),
            ..Answers::default()
        };
        activate(&mut runner, champion, 0, &mut answers);
        assert_eq!(answers.count("ChooseXValue"), 1);
        assert!(tapped(&runner, champion));
        let x = x as usize;
        assert_eq!(in_zone(&runner, &others, Zone::Graveyard), x);
        assert_eq!(in_zone(&runner, &dead, Zone::Battlefield), x);
        assert_eq!(zone(&runner, dead[1]), Zone::Graveyard);
    }
}

#[test]
fn a_target_that_doesnt_read_x_leaves_x_to_the_sacrifice() {
    let mut scenario = table(1);
    let hireling = scenario
        .add_creature_from_oracle(P0, "Grim Hireling", 3, 2, GRIM_HIRELING)
        .id();
    let artifacts = treasures(&mut scenario, 3);
    let giant = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let mut runner = scenario.build();
    let mut answers = Answers {
        targets: vec![object(giant)],
        picks: artifacts[..2].to_vec(),
        ..Answers::default()
    };
    activate(&mut runner, hireling, 0, &mut answers);
    assert_eq!(answers.count("ChooseXValue"), 0);
    assert_eq!(in_zone(&runner, &artifacts, Zone::Graveyard), 2);
    assert_eq!(power_toughness(&runner, giant), (1, 1));
}
