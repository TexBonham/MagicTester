//! CR 603.7c + CR 608.2c: "Exile the top three cards of your library. You may play those cards this
//! turn. At the beginning of the next end step, if any of those cards remain exiled, put them into
//! your graveyard". The delayed ability knows the cards that were exiled and moves what is left.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const GLIMPSE_THE_IMPOSSIBLE: &str = "Exile the top three cards of your library. You may play those cards this turn. At the beginning of the next end step, if any of those cards remain exiled, put them into your graveyard, then create a 0/1 colorless Eldrazi Spawn creature token for each card put into your graveyard this way. Those tokens have \"Sacrifice this token: Add {C}.\"";
const GRINNING_TOTEM: &str = "{2}, {T}, Sacrifice this artifact: Search target opponent's library for a card and exile it. Then that player shuffles. Until the beginning of your next upkeep, you may play that card. At the beginning of your next upkeep, if you haven't played it, put it into its owner's graveyard.";

fn settle(runner: &mut GameRunner) {
    for _ in 0..32 {
        match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return,
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    panic!("the stack never emptied");
}

/// The sweep alone: the Eldrazi Spawn tokens behind it aren't read yet.
#[test]
fn cards_that_were_not_played_go_to_the_graveyard_at_the_end_step() {
    for played in 0..=3 {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        scenario.add_card_to_library_top(P0, "Forest");
        let cards = ["Ornithopter", "Memnite", "Phyrexian Walker"].map(|name| {
            scenario
                .add_creature_to_library_top(P0, name, 0, 2)
                .as_artifact_creature()
                .with_mana_cost(ManaCost::zero())
                .id()
        });
        let glimpse = scenario
            .add_spell_to_hand_from_oracle(
                P0,
                "Glimpse the Impossible",
                false,
                GLIMPSE_THE_IMPOSSIBLE,
            )
            .with_mana_cost(ManaCost::zero())
            .id();
        let mut runner = scenario.build();
        runner.cast(glimpse).commit();
        settle(&mut runner);
        for id in cards {
            assert_eq!(runner.state().objects[&id].zone, Zone::Exile);
        }
        for id in &cards[..played] {
            runner.cast(*id).commit();
            settle(&mut runner);
        }

        runner.advance_to_end_step();
        settle(&mut runner);
        for (i, id) in cards.iter().enumerate() {
            let expected = if i < played {
                Zone::Battlefield
            } else {
                Zone::Graveyard
            };
            assert_eq!(runner.state().objects[id].zone, expected, "{played} played");
        }
    }
}

#[test]
fn a_card_nobody_played_goes_to_its_owners_graveyard_at_the_next_upkeep() {
    for plays in [false, true] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        scenario
            .with_library_top(P0, &["Forest", "Forest", "Forest"])
            .with_library_top(P1, &["Island", "Island", "Island"])
            .with_mana_pool(
                P0,
                vec![ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]); 2],
            );
        let card = scenario
            .add_creature_to_library_top(P1, "Ornithopter", 0, 2)
            .as_artifact_creature()
            .with_mana_cost(ManaCost::zero())
            .id();
        let totem = scenario
            .add_artifact_from_oracle(P0, "Grinning Totem", GRINNING_TOTEM)
            .id();
        let mut runner = scenario.build();
        runner.activate(totem, 0).target_player(P1).resolve();
        assert!(
            matches!(
                runner.state().waiting_for,
                WaitingFor::SearchChoice { player: P0, .. }
            ),
            "{:?}",
            runner.state().waiting_for
        );
        runner
            .act(GameAction::SelectCards { cards: vec![card] })
            .unwrap();
        settle(&mut runner);
        assert_eq!(runner.state().objects[&card].zone, Zone::Exile);
        if plays {
            runner.cast(card).commit();
            settle(&mut runner);
        }
        // Through P1's turn to P0's next upkeep.
        for _ in 0..80 {
            if runner.state().active_player == P0 && runner.state().phase == Phase::Draw {
                break;
            }
            match runner.state().waiting_for.clone() {
                WaitingFor::Priority { .. } => {
                    runner.act(GameAction::PassPriority).unwrap();
                }
                WaitingFor::DeclareAttackers { .. } => {
                    runner.declare_attackers(&[]).unwrap();
                }
                other => panic!("unexpected prompt {other:?}"),
            }
        }
        assert_eq!(runner.state().active_player, P0);
        let expected = if plays {
            Zone::Battlefield
        } else {
            Zone::Graveyard
        };
        assert_eq!(runner.state().objects[&card].zone, expected);
        assert_eq!(
            runner.state().players[1].graveyard.contains(&card),
            !plays,
            "its owner's graveyard"
        );
    }
}
