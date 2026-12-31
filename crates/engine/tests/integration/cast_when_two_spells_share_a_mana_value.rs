//! Powerbalance: "you may cast that card without paying its mana cost if the two spells have
//! the same mana value" offers the revealed card only when it costs as much as the opponent's
//! spell.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const POWERBALANCE: &str = "Whenever an opponent casts a spell, you may reveal the top card of your library. If you do, you may cast that card without paying its mana cost if the two spells have the same mana value.";

/// P1 casts a creature with one mana value, P0 reveals a creature with another. The runner
/// stops behind the reveal.
fn after_the_reveal(cast: u32, revealed: u32) -> (GameRunner, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_enchantment_from_oracle(P0, "Powerbalance", POWERBALANCE);
    scenario.with_library_top(P0, &["Next Card"]);
    let top = scenario
        .add_creature_to_library_top(P0, "Top Card", 2, 2)
        .with_mana_cost(ManaCost::generic(revealed))
        .id();
    let spell = scenario
        .add_creature_to_hand(P1, "Opposing Spell", 1, 1)
        .with_mana_cost(ManaCost::generic(cast))
        .id();
    scenario.with_mana_pool(
        P1,
        (0..cast)
            .map(|_| ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]))
            .collect(),
    );
    let mut runner = scenario.build();
    let state = runner.state_mut();
    state.active_player = P1;
    state.priority_player = P1;
    state.waiting_for = WaitingFor::Priority { player: P1 };

    runner.cast(spell).commit();
    assert_eq!(runner.state().stack.len(), 2, "Powerbalance triggers");
    runner.pass_both_players();
    assert!(
        matches!(
            runner.state().waiting_for,
            WaitingFor::OptionalEffectChoice { player: P0, .. }
        ),
        "P0 may reveal: {:?}",
        runner.state().waiting_for
    );
    runner
        .act(GameAction::DecideOptionalEffect { accept: true })
        .expect("reveal the top card");
    (runner, top)
}

#[test]
fn powerbalance_offers_a_card_with_the_same_mana_value() {
    for mana_value in [1, 3] {
        let (mut runner, top) = after_the_reveal(mana_value, mana_value);
        assert!(
            matches!(
                runner.state().waiting_for,
                WaitingFor::OptionalEffectChoice { player: P0, .. }
            ),
            "P0 may cast it: {:?}",
            runner.state().waiting_for
        );
        runner
            .act(GameAction::DecideOptionalEffect { accept: true })
            .expect("cast it without paying");
        runner.advance_until_stack_empty();
        assert_eq!(runner.state().objects[&top].zone, Zone::Battlefield);
    }
}

#[test]
fn powerbalance_offers_nothing_with_another_mana_value() {
    for (cast, revealed) in [(1, 2), (2, 1), (3, 0)] {
        let (mut runner, top) = after_the_reveal(cast, revealed);
        assert!(
            matches!(runner.state().waiting_for, WaitingFor::Priority { .. }),
            "cast {cast}, revealed {revealed}: {:?}",
            runner.state().waiting_for
        );
        runner.advance_until_stack_empty();
        assert_eq!(runner.state().objects[&top].zone, Zone::Library);
    }
}
