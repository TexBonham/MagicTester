//! Offering lets the spell be cast as though it had flash by sacrificing: in the opponent's turn
//! the sacrifice belongs to the cast, and can't be declined. When the spell may be cast anyway it
//! stays a choice.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{can_cast, cast, tapped, zone, Answers};

const BLAST_FURNACE_HELLKITE: &str = "Artifact offering (You may cast this spell as though it had flash by sacrificing an artifact and paying the difference in mana costs between this and the sacrificed artifact. Mana cost includes color.)\nFlying, double strike\nCreatures attacking your opponents have double strike.";
const LEYLINE_OF_ANTICIPATION: &str = "If this card is in your opening hand, you may begin the game with it on the battlefield.\nYou may cast spells as though they had flash.";
const ICY_MANIPULATOR: &str = "{1}, {T}: Tap target artifact, creature, or land.";

struct Table {
    scenario: GameScenario,
    lands: Vec<ObjectId>,
    hellkite: ObjectId,
}

fn table() -> Table {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let lands = (0..9)
        .map(|_| scenario.add_basic_land(P0, ManaColor::Red))
        .collect();
    let mut card = scenario.add_creature_to_hand(P0, "Blast-Furnace Hellkite", 5, 5);
    let hellkite = card
        .from_oracle_text_with_keywords(
            &["Offering", "Flying", "Double strike"],
            BLAST_FURNACE_HELLKITE,
        )
        .with_mana_cost(ManaCost::Cost {
            shards: vec![ManaCostShard::Red; 2],
            generic: 7,
        })
        .id();
    Table {
        scenario,
        lands,
        hellkite,
    }
}

fn manipulator(scenario: &mut GameScenario) -> ObjectId {
    let mut card = scenario.add_artifact_from_oracle(P0, "Icy Manipulator", ICY_MANIPULATOR);
    card.with_mana_cost(ManaCost::Cost {
        shards: vec![],
        generic: 4,
    });
    card.id()
}

/// The opponent's main phase, with priority for player 0.
fn in_the_turn_of_the_opponent(scenario: GameScenario) -> GameRunner {
    let mut runner = scenario.build();
    let state = runner.state_mut();
    state.active_player = P1;
    state.priority_player = P1;
    state.waiting_for = engine::types::game_state::WaitingFor::Priority { player: P1 };
    runner
        .act(GameAction::PassPriority)
        .expect("the opponent does nothing");
    assert_eq!(runner.state().waiting_for.acting_player(), Some(P0));
    runner
}

fn lands_tapped(runner: &GameRunner, lands: &[ObjectId]) -> usize {
    lands.iter().filter(|id| tapped(runner, **id)).count()
}

#[test]
fn in_the_opponents_turn_the_artifact_has_to_go() {
    let mut t = table();
    let artifact = manipulator(&mut t.scenario);
    let mut runner = in_the_turn_of_the_opponent(t.scenario);
    assert!(can_cast(&runner, t.hellkite));
    let mut answers = Answers::picking(&[artifact]);
    cast(&mut runner, t.hellkite, &mut answers);
    assert_eq!(answers.count("OptionalCostChoice"), 0, "no choice");
    assert_eq!(zone(&runner, artifact), Zone::Graveyard);
    assert_eq!(zone(&runner, t.hellkite), Zone::Battlefield);
    assert_eq!(lands_tapped(&runner, &t.lands), 5, "nine less four");

    let t = table();
    let runner = in_the_turn_of_the_opponent(t.scenario);
    assert!(!can_cast(&runner, t.hellkite), "nothing to sacrifice");
}

#[test]
fn in_my_main_phase_or_with_flash_it_is_a_choice() {
    let mut mine = table();
    let artifact = manipulator(&mut mine.scenario);
    let runner = mine.scenario.build();

    let mut with_flash = table();
    let other_artifact = manipulator(&mut with_flash.scenario);
    with_flash.scenario.add_enchantment_from_oracle(
        P0,
        "Leyline of Anticipation",
        LEYLINE_OF_ANTICIPATION,
    );
    let flash_runner = in_the_turn_of_the_opponent(with_flash.scenario);

    for (mut runner, hellkite, lands, artifact) in [
        (runner, mine.hellkite, mine.lands, artifact),
        (
            flash_runner,
            with_flash.hellkite,
            with_flash.lands,
            other_artifact,
        ),
    ] {
        let mut answers = Answers::default();
        cast(&mut runner, hellkite, &mut answers);
        assert_eq!(answers.count("OptionalCostChoice"), 1);
        assert_eq!(zone(&runner, artifact), Zone::Battlefield, "declined");
        assert_eq!(zone(&runner, hellkite), Zone::Battlefield);
        assert_eq!(lands_tapped(&runner, &lands), 9);
    }
}
