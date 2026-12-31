//! Powerbalance: "you may cast that card without paying its mana cost if the two spells have
//! the same mana value" offers the revealed card only when it costs as much as the opponent's
//! spell. The spell is asked, not the card: of a split card, the half that would be cast.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{settle, zone, Answers};
use crate::support::shared_card_db;

const POWERBALANCE: &str = "Whenever an opponent casts a spell, you may reveal the top card of your library. If you do, you may cast that card without paying its mana cost if the two spells have the same mana value.";

/// P1 casts a creature with one mana value, P0 reveals a creature with another. The runner
/// stops behind the reveal.
fn after_the_reveal(cast: u32, revealed: u32) -> (GameRunner, ObjectId) {
    reveal_against(cast, |scenario| {
        scenario.with_library_top(P0, &["Next Card"]);
        scenario
            .add_creature_to_library_top(P0, "Top Card", 2, 2)
            .with_mana_cost(ManaCost::generic(revealed))
            .id()
    })
}

/// The same with the card that `on_top` puts on P0's library.
fn reveal_against(
    cast: u32,
    on_top: impl FnOnce(&mut GameScenario) -> ObjectId,
) -> (GameRunner, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_enchantment_from_oracle(P0, "Powerbalance", POWERBALANCE);
    let top = on_top(&mut scenario);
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

/// Assault ({R}) // Battery ({3}{G}) has mana value 5 in the library. As a spell it has 1 or 4.
#[test]
fn powerbalance_asks_the_half_of_a_split_card() {
    for (cast, offered) in [(1, true), (4, true), (5, false)] {
        let (mut runner, split) = reveal_against(cast, |scenario| {
            let db = shared_card_db().expect("the committed integration fixture loads");
            scenario.add_real_card(P0, "Assault", Zone::Library, db)
        });
        assert_eq!(
            runner.state().objects[&split].effective_mana_value(),
            5,
            "both halves together"
        );
        let mut answers = Answers {
            targets: vec![TargetRef::Player(P1)],
            back_face: cast == 4,
            ..Answers::yes()
        };
        settle(&mut runner, &mut answers);
        assert_eq!(
            answers.count("OptionalEffectChoice"),
            usize::from(offered),
            "cast {cast}"
        );
        assert_eq!(
            zone(&runner, split),
            if offered {
                Zone::Graveyard
            } else {
                Zone::Library
            }
        );
        let state = runner.state();
        assert_eq!(
            state.players[usize::from(P1.0)].life,
            if cast == 1 { 18 } else { 20 },
            "Assault deals 2 damage for a spell with mana value 1 only"
        );
        let elephants = state
            .battlefield
            .iter()
            .filter(|id| state.objects[id].is_token)
            .count();
        assert_eq!(
            elephants,
            usize::from(cast == 4),
            "Battery makes its Elephant for a spell with mana value 4 only"
        );
    }
}
