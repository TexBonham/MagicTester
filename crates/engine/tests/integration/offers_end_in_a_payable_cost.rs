//! What the game offers can be paid: a card is offered for suspending, and a half of a split
//! card for casting, only when the lands give the colors for it.

use engine::ai_support::legal_actions;
use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::mana::ManaColor::{self, Blue, Green, Red};
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{can_cast, Table};

const INEVITABLE_BETRAYAL: &str = "Suspend 3—{1}{U}{U} (Rather than cast this card from your hand, pay {1}{U}{U} and exile it with three time counters on it. At the beginning of your upkeep, remove a time counter. When the last is removed, you may cast it without paying its mana cost.)\nSearch target opponent's library for a creature card and put that card onto the battlefield under your control. Then that player shuffles.";

fn table(lands: &[(ManaColor, usize)]) -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for &(color, count) in lands {
        for _ in 0..count {
            scenario.add_basic_land(P0, color);
        }
    }
    scenario
}

#[test]
fn a_card_is_suspended_only_with_enough_lands_of_its_color() {
    for (islands, offered) in [(1, false), (2, true)] {
        let mut scenario = table(&[(Blue, islands), (Green, 5), (Red, 5)]);
        let betrayal = scenario
            .add_spell_to_hand(P0, "Inevitable Betrayal", false)
            .from_oracle_text_with_keywords(&["Suspend"], INEVITABLE_BETRAYAL)
            .with_mana_cost(ManaCost::NoCost)
            .id();
        let runner = scenario.build();
        let suspends = legal_actions(runner.state()).iter().any(|action| {
            matches!(action, GameAction::ActivateAbility { source_id, .. } if *source_id == betrayal)
        });
        assert_eq!(suspends, offered, "{islands} Islands");
    }
}

/// The halves that the game offers of a split card in hand.
fn halves(lands: &[(ManaColor, usize)]) -> Vec<bool> {
    let mut table = Table::new(2);
    for &(color, count) in lands {
        for _ in 0..count {
            table.scenario.add_basic_land(P0, color);
        }
    }
    table.scenario.add_creature(P0, "Grizzly Bears", 2, 2);
    let split = table.add(P0, "Assault", Zone::Hand);
    let mut runner = table.start();
    assert!(can_cast(&runner, split));
    runner
        .act(GameAction::CastSpell {
            object_id: split,
            card_id: runner.state().objects[&split].card_id,
            targets: vec![],
            payment_mode: Default::default(),
        })
        .expect("it is cast");
    assert!(matches!(
        runner.state().waiting_for,
        WaitingFor::ModalFaceChoice { .. }
    ));
    let halves = [false, true].map(|back_face| {
        let choice = GameAction::ChooseModalFace { back_face };
        let listed = legal_actions(runner.state()).contains(&choice);
        let accepted = GameRunner::from_state(runner.state().clone())
            .act(choice)
            .is_ok();
        assert_eq!(listed, accepted);
        listed
    });
    halves.to_vec()
}

#[test]
fn only_the_half_that_can_be_paid_is_offered() {
    // Assault costs {R}, Battery {3}{G}.
    assert_eq!(halves(&[(Red, 5)]), [true, false]);
    assert_eq!(halves(&[(Green, 4)]), [false, true]);
    assert_eq!(halves(&[(Red, 1), (Green, 4)]), [true, true]);
}
