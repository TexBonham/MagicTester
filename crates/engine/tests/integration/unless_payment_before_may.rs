//! CR 118.12a + CR 608.2d: "you may draw a card unless that player pays {1}". The payer decides
//! first; the player who may draw is asked only once the payment was refused (Rhystic Study's
//! ruling: "You don't have to decide whether or not to draw a card until after the player decides
//! whether or not to pay.").

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::AbilityCost;
use engine::types::actions::GameAction;
use engine::types::game_state::{AutoMayChoice, MayTriggerAutoChoiceScope, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;

const RHYSTIC_STUDY: &str =
    "Whenever an opponent casts a spell, you may draw a card unless that player pays {1}.";
const MYSTIC_REMORA: &str = "Cumulative upkeep {1} (At the beginning of your upkeep, put an age counter on this permanent, then sacrifice it unless you pay its upkeep cost for each age counter on it.)\nWhenever an opponent casts a noncreature spell, you may draw a card unless that player pays {4}.";

/// P1 has `name` on the battlefield; P0 holds two free artifacts and `mana` colorless mana.
fn table(name: &str, text: &str, mana: usize) -> (GameRunner, [ObjectId; 2]) {
    let mut scenario = GameScenario::new();
    scenario
        .at_phase(Phase::PreCombatMain)
        .with_library_top(P0, &["Forest", "Forest"])
        .with_library_top(P1, &["Island", "Island", "Island"])
        .with_mana_pool(
            P0,
            vec![ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]); mana],
        );
    scenario.add_enchantment_from_oracle(P1, name, text);
    let spells = [(); 2].map(|()| {
        scenario
            .add_artifact_to_hand_from_oracle(P0, "Ornithopter of Paradise", "Flying")
            .with_mana_cost(ManaCost::zero())
            .id()
    });
    (scenario.build(), spells)
}

/// Casts `spell` and lets the draw trigger above it resolve up to its first question.
fn cast_into_the_tax(runner: &mut GameRunner, spell: ObjectId) {
    runner.cast(spell).commit();
    assert_eq!(
        runner.state().stack.len(),
        2,
        "the trigger is above the spell"
    );
    runner.pass_both_players();
}

fn assert_payer_is_asked(runner: &GameRunner, amount: u32) {
    assert!(
        matches!(
            &runner.state().waiting_for,
            WaitingFor::UnlessPayment { player: P0, cost: AbilityCost::Mana { cost }, .. }
                if *cost == ManaCost::generic(amount)
        ),
        "the payer is asked first: {:?}",
        runner.state().waiting_for
    );
}

fn hand(runner: &GameRunner) -> usize {
    runner.state().players[1].hand.len()
}

#[test]
fn the_payer_decides_before_the_draw_is_offered() {
    for (name, text, amount) in [
        ("Rhystic Study", RHYSTIC_STUDY, 1),
        ("Mystic Remora", MYSTIC_REMORA, 4),
    ] {
        for draws in [true, false] {
            let (mut runner, [spell, _]) = table(name, text, amount);
            cast_into_the_tax(&mut runner, spell);
            assert_payer_is_asked(&runner, amount as u32);
            runner
                .act(GameAction::PayUnlessCost { pay: false })
                .unwrap();
            assert!(
                matches!(
                    runner.state().waiting_for,
                    WaitingFor::OptionalEffectChoice { player: P1, .. }
                ),
                "{name}: the refusal opens the draw: {:?}",
                runner.state().waiting_for
            );
            assert_eq!(hand(&runner), 0, "{name}: nothing is drawn yet");
            runner
                .act(GameAction::DecideOptionalEffect { accept: draws })
                .unwrap();
            assert_eq!(hand(&runner), usize::from(draws), "{name}");
            assert_eq!(runner.state().stack.len(), 1, "{name}: the spell is left");
            assert!(matches!(
                runner.state().waiting_for,
                WaitingFor::Priority { .. }
            ));
        }
    }
}

#[test]
fn a_made_payment_leaves_nothing_to_decide() {
    for (name, text, amount) in [
        ("Rhystic Study", RHYSTIC_STUDY, 1),
        ("Mystic Remora", MYSTIC_REMORA, 4),
    ] {
        let (mut runner, [spell, _]) = table(name, text, amount);
        cast_into_the_tax(&mut runner, spell);
        assert_payer_is_asked(&runner, amount as u32);
        runner.act(GameAction::PayUnlessCost { pay: true }).unwrap();
        assert!(
            matches!(runner.state().waiting_for, WaitingFor::Priority { .. }),
            "{name}: no question after the payment: {:?}",
            runner.state().waiting_for
        );
        assert_eq!(runner.state().stack.len(), 1, "{name}: the spell is left");
        assert_eq!(hand(&runner), 0, "{name}");
        assert_eq!(runner.state().players[0].mana_pool.total(), 0, "{name}");
    }
}

/// A remembered "always yes" answers the draw, and never the payment.
#[test]
fn a_remembered_yes_waits_for_the_payer_too() {
    let (mut runner, [first, second]) = table("Rhystic Study", RHYSTIC_STUDY, 0);
    cast_into_the_tax(&mut runner, first);
    assert_payer_is_asked(&runner, 1);
    runner
        .act(GameAction::PayUnlessCost { pay: false })
        .unwrap();
    runner
        .act(GameAction::DecideOptionalEffectAndRemember {
            choice: AutoMayChoice::Accept,
            scope: MayTriggerAutoChoiceScope::default(),
        })
        .unwrap();
    assert_eq!(hand(&runner), 1);
    runner.advance_until_stack_empty();

    cast_into_the_tax(&mut runner, second);
    assert_payer_is_asked(&runner, 1);
    assert_eq!(
        hand(&runner),
        1,
        "nothing is drawn before the payer answers"
    );
    runner
        .act(GameAction::PayUnlessCost { pay: false })
        .unwrap();
    assert_eq!(hand(&runner), 2);
    assert!(matches!(
        runner.state().waiting_for,
        WaitingFor::Priority { .. }
    ));
}
