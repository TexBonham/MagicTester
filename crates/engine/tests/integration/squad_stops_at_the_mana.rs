//! Squad is offered as often as the mana allows, and no more: the last question isn't one that
//! can only be answered with "no", and a cast without mana to spare asks nothing.

use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCostShard::{self, Black, Green};
use engine::types::mana::{ManaColor, ManaCost};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{cast, Answers};

const GALADHRIM_BRIGADE: &str = "Squad {1}{G} (As an additional cost to cast this spell, you may pay {1}{G} any number of times. When this creature enters, create that many tokens that are copies of it.)\nOther Elves you control get +1/+1.";
const ARCO_FLAGELLANT: &str = "Squad {2} (As an additional cost to cast this spell, you may pay {2} any number of times. When this creature enters, create that many tokens that are copies of it.)\nThis creature can't block.\nEndurant — Pay 3 life: This creature gains indestructible until end of turn.";

fn table(
    name: &str,
    text: &str,
    symbol: ManaCostShard,
    lands: (ManaColor, usize),
) -> (GameRunner, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for _ in 0..lands.1 {
        scenario.add_basic_land(P0, lands.0);
    }
    let mut card = scenario.add_creature_to_hand(P0, name, 3, 3);
    let creature = card
        .from_oracle_text_with_keywords(&["Squad"], text)
        .with_mana_cost(ManaCost::Cost {
            shards: vec![symbol],
            generic: 2,
        })
        .id();
    (scenario.build(), creature)
}

/// Casts it and pays squad whenever it is asked: how often, and how many tokens come of it.
fn pay_always(mut runner: GameRunner, creature: ObjectId) -> (usize, usize) {
    let mut answers = Answers::yes();
    cast(&mut runner, creature, &mut answers);
    let state = runner.state();
    assert_eq!(state.objects[&creature].zone, Zone::Battlefield);
    let tokens = state
        .battlefield
        .iter()
        .filter(|id| state.objects[id].is_token)
        .count();
    (answers.count("OptionalCostChoice"), tokens)
}

#[test]
fn galadhrim_brigade_with_mana_for_one_squad_payment() {
    let green = |lands| {
        table(
            "Galadhrim Brigade",
            GALADHRIM_BRIGADE,
            Green,
            (ManaColor::Green, lands),
        )
    };
    let (runner, brigade) = green(3);
    assert_eq!(pay_always(runner, brigade), (0, 0), "nothing to spare");
    let (runner, brigade) = green(4);
    assert_eq!(pay_always(runner, brigade), (0, 0), "one land to spare");
    let (runner, brigade) = green(5);
    assert_eq!(pay_always(runner, brigade), (1, 1));
}

#[test]
fn arco_flagellant_with_nine_lands_makes_three_tokens() {
    let black = |lands| {
        table(
            "Arco-Flagellant",
            ARCO_FLAGELLANT,
            Black,
            (ManaColor::Black, lands),
        )
    };
    let (runner, flagellant) = black(9);
    assert_eq!(pay_always(runner, flagellant), (3, 3));

    // Declining is still possible.
    let (mut runner, flagellant) = black(9);
    let mut answers = Answers::default();
    cast(&mut runner, flagellant, &mut answers);
    assert_eq!(answers.count("OptionalCostChoice"), 1);
    assert!(matches!(
        runner.state().waiting_for,
        WaitingFor::Priority { .. }
    ));
}
