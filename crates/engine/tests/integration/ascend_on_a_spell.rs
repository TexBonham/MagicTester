//! Ascend on an instant or sorcery is a spell ability: it is followed first, as the spell resolves,
//! so the "if you have the city's blessing" behind it already counts it. A spell that doesn't
//! resolve gives nothing (rulings on Secrets of the Golden City and Vona's Hunger).

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{activate, cast, cast_until, power_toughness, zone, Answers};

const SECRETS: &str = "Ascend (If you control ten or more permanents, you get the city's blessing for the rest of the game.)\nDraw two cards. If you have the city's blessing, draw three cards instead.";
const VONAS_HUNGER: &str = "Ascend (If you control ten or more permanents, you get the city's blessing for the rest of the game.)\nEach opponent sacrifices a creature of their choice. If you have the city's blessing, instead each opponent sacrifices half the creatures they control of their choice, rounded up.";
const GOLDEN_DEMISE: &str = "Ascend (If you control ten or more permanents, you get the city's blessing for the rest of the game.)\nAll creatures get -2/-2 until end of turn. If you have the city's blessing, instead only creatures your opponents control get -2/-2 until end of turn.";
const EXPEL: &str = "Ascend (If you control ten or more permanents, you get the city's blessing for the rest of the game.)\nReturn target nonland permanent to its owner's hand. If you have the city's blessing, you may put that permanent on top of its owner's library instead.";

fn table(lands: usize) -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Plains"; 10]);
    }
    for _ in 0..lands {
        scenario.add_basic_land(P0, ManaColor::Blue);
    }
    scenario
}

fn ascend_spell(scenario: &mut GameScenario, name: &str, instant: bool, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand(P0, name, instant)
        .from_oracle_text_with_keywords(&["Ascend"], text)
        .with_mana_cost(ManaCost::zero())
        .id()
}

fn blessed(runner: &GameRunner) -> bool {
    runner.state().city_blessing.contains(&P0)
}

fn hand(runner: &GameRunner) -> usize {
    runner.state().players[0].hand.len()
}

#[test]
fn secrets_of_the_golden_city_draws_three_with_ten_permanents() {
    for (lands, drawn) in [(9, 2), (10, 3)] {
        let mut scenario = table(lands);
        let first = ascend_spell(&mut scenario, "Secrets of the Golden City", false, SECRETS);
        let second = ascend_spell(&mut scenario, "Secrets of the Golden City", false, SECRETS);
        let ruin = scenario
            .add_spell_to_hand_from_oracle(P0, "Demolish", false, "Destroy target land.")
            .with_mana_cost(ManaCost::zero())
            .id();
        let mut runner = scenario.build();
        cast(&mut runner, first, &mut Answers::default());
        assert_eq!(hand(&runner), 2 + drawn, "{lands} permanents");
        assert_eq!(blessed(&runner), drawn == 3);

        // The blessing stays, whatever leaves the battlefield.
        let land = runner.state().battlefield[0];
        cast(&mut runner, ruin, &mut Answers::targeting(&[land]));
        assert_eq!(zone(&runner, land), Zone::Graveyard);
        cast(&mut runner, second, &mut Answers::default());
        assert_eq!(hand(&runner), 2 * drawn);
    }
}

#[test]
fn vonas_hunger_takes_half_the_creatures_with_ten_permanents() {
    for (lands, sacrificed) in [(9, 1), (10, 2)] {
        let mut scenario = table(lands);
        let creatures: Vec<ObjectId> = (0..3).map(|_| scenario.add_vanilla(P1, 2, 2)).collect();
        let hunger = ascend_spell(&mut scenario, "Vona's Hunger", true, VONAS_HUNGER);
        let mut runner = scenario.build();
        cast(&mut runner, hunger, &mut Answers::picking(&creatures));
        let gone = creatures
            .iter()
            .filter(|&&id| zone(&runner, id) == Zone::Graveyard)
            .count();
        assert_eq!(gone, sacrificed, "{lands} permanents");
    }
}

#[test]
fn golden_demise_spares_its_casters_creatures_with_ten_permanents() {
    for (lands, own) in [(8, (1, 1)), (9, (3, 3))] {
        let mut scenario = table(lands);
        let mine = scenario.add_vanilla(P0, 3, 3);
        let theirs = scenario.add_vanilla(P1, 3, 3);
        let demise = ascend_spell(&mut scenario, "Golden Demise", false, GOLDEN_DEMISE);
        let mut runner = scenario.build();
        cast(&mut runner, demise, &mut Answers::default());
        assert_eq!(power_toughness(&runner, mine), own);
        assert_eq!(power_toughness(&runner, theirs), (1, 1));
    }
}

/// "If you cast a spell with ascend, you don't get the city's blessing until it resolves."
#[test]
fn a_spell_whose_target_is_gone_gives_no_blessing() {
    for answered in [false, true] {
        let mut scenario = table(10);
        let victim = scenario
            .add_creature_from_oracle(
                P1,
                "Bottle Gnomes",
                1,
                3,
                "Sacrifice this creature: You gain 3 life.",
            )
            .id();
        let expel = ascend_spell(&mut scenario, "Expel from Orazca", true, EXPEL);
        let mut runner = scenario.build();
        cast_until(
            &mut runner,
            expel,
            "Priority",
            &mut Answers::targeting(&[victim]),
        );
        assert!(!blessed(&runner), "not before it resolves");
        runner
            .act(GameAction::PassPriority)
            .expect("the opponent gets priority");
        if answered {
            activate(&mut runner, victim, 0, &mut Answers::default());
        } else {
            crate::support::deck_play::settle(&mut runner, &mut Answers::default());
        }
        assert_eq!(blessed(&runner), !answered);
    }
}
