//! CR 608.2g + CR 118.9: "You may cast any number of spells from your hand without paying their
//! mana costs" is done while the ability resolves: one spell after the other until the player
//! stops, never a land, and no later permission.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::triggers::drain_order_triggers_with_identity;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastOfferKind, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const AETHERFLUX_CONDUIT: &str = "Whenever you cast a spell, you get an amount of {E} (energy counters) equal to the amount of mana spent to cast that spell.\n{T}, Pay fifty {E}: Draw seven cards. You may cast any number of spells from your hand without paying their mana costs.";
const CHANDRA_ABLAZE: &str = "[+1]: Discard a card. If a red card is discarded this way, Chandra deals 4 damage to any target.\n[−2]: Each player discards their hand, then draws three cards.\n[−7]: Cast any number of red instant and/or sorcery cards from your graveyard without paying their mana costs.";

/// Passes priority until the window of free casts is open; its candidates, or `None` when
/// everything is done.
fn offered(runner: &mut GameRunner) -> Option<Vec<ObjectId>> {
    for _ in 0..40 {
        match runner.state().waiting_for.clone() {
            WaitingFor::CastOffer {
                player,
                kind:
                    CastOfferKind::FreeCastWindow {
                        mut candidates,
                        remaining_casts,
                        ..
                    },
            } => {
                assert_eq!((player, remaining_casts), (P0, None), "no bound is printed");
                candidates.sort();
                return Some(candidates);
            }
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return None,
            WaitingFor::Priority { .. } => runner.act(GameAction::PassPriority).unwrap(),
            WaitingFor::OrderTriggers { .. } => {
                drain_order_triggers_with_identity(runner.state_mut());
                continue;
            }
            other => panic!("unexpected question: {other:?}"),
        };
    }
    panic!("the stack never emptied");
}

fn choose(runner: &mut GameRunner, selection: Option<ObjectId>) {
    runner
        .act(GameAction::FreeCastWindowChoice { selection })
        .unwrap();
}

#[test]
fn the_conduit_casts_spells_from_the_hand_until_i_stop() {
    let mut scenario = GameScenario::new();
    scenario
        .at_phase(Phase::PreCombatMain)
        .with_library_top(P0, &["Deck"; 9]);
    let conduit = scenario
        .add_artifact_from_oracle(P0, "Aetherflux Conduit", AETHERFLUX_CONDUIT)
        .id();
    let ogre = scenario
        .add_creature_to_hand(P0, "Ogre", 3, 3)
        .with_mana_cost(ManaCost::generic(3))
        .id();
    let elk = scenario
        .add_creature_to_hand(P0, "Elk", 4, 4)
        .with_mana_cost(ManaCost::generic(4))
        .id();
    let lesson = scenario
        .add_spell_to_hand_from_oracle(P0, "Divination", false, "Draw two cards.")
        .with_mana_cost(ManaCost::generic(3))
        .id();
    let land = scenario.add_land_to_hand(P0, "Reef").id();
    let mut runner = scenario.build();
    runner.state_mut().players[0].energy = 50;
    runner
        .act(GameAction::ActivateAbility {
            source_id: conduit,
            ability_index: 0,
            payment_mode: Default::default(),
        })
        .unwrap();
    assert_eq!(runner.state().players[0].energy, 0, "fifty are paid");

    let first = offered(&mut runner).expect("the ability offers the casts");
    assert_eq!(runner.state().players[0].hand.len(), 4 + 7);
    for spell in [ogre, elk, lesson] {
        assert!(first.contains(&spell));
    }
    assert!(!first.contains(&land), "a land can't be cast");
    choose(&mut runner, Some(ogre));
    let second = offered(&mut runner).expect("a second spell may follow");
    assert!(second.contains(&elk) && !second.contains(&ogre));
    choose(&mut runner, Some(lesson));
    assert!(offered(&mut runner).is_some());
    choose(&mut runner, None);

    assert!(offered(&mut runner).is_none());
    let state = runner.state();
    assert_eq!(state.objects[&ogre].zone, Zone::Battlefield);
    assert_eq!(state.objects[&lesson].zone, Zone::Graveyard);
    assert_eq!(
        state.objects[&elk].zone,
        Zone::Hand,
        "not cast, so it stays"
    );
    assert_eq!(state.players[0].energy, 0, "no mana was spent on them");
    let card_id = state.objects[&elk].card_id;
    assert!(
        runner
            .act(GameAction::CastSpell {
                object_id: elk,
                card_id,
                targets: vec![],
                payment_mode: Default::default(),
            })
            .is_err(),
        "nothing is left of the permission"
    );
}

#[test]
fn chandra_casts_the_red_instants_and_sorceries_of_the_graveyard() {
    let red = ManaCost::Cost {
        shards: vec![ManaCostShard::Red],
        generic: 1,
    };
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let chandra = scenario
        .add_planeswalker_from_oracle(P0, "Chandra Ablaze", "Chandra", 7, CHANDRA_ABLAZE)
        .id();
    let mut buried = |name: &str, is_instant: bool, text: &str, color: Option<ManaColor>| {
        let mut card = scenario.add_spell_to_graveyard(P0, name, is_instant);
        card.from_oracle_text(text)
            .with_mana_cost(red.clone())
            .with_color(color.into_iter().collect());
        card.id()
    };
    let shock = buried(
        "Searing Rays",
        true,
        "Searing Rays deals 2 damage to each opponent.",
        Some(ManaColor::Red),
    );
    let blaze = buried(
        "Flame Rift",
        false,
        "Flame Rift deals 4 damage to each player.",
        Some(ManaColor::Red),
    );
    let blue = buried(
        "Divination",
        false,
        "Draw two cards.",
        Some(ManaColor::Blue),
    );
    let creature = scenario
        .add_creature_to_graveyard(P0, "Goblin", 1, 1)
        .with_color(vec![ManaColor::Red])
        .id();
    let mut runner = scenario.build();
    runner
        .act(GameAction::ActivateAbility {
            source_id: chandra,
            ability_index: 2,
            payment_mode: Default::default(),
        })
        .unwrap();

    let mut both = vec![shock, blaze];
    both.sort();
    assert_eq!(
        offered(&mut runner),
        Some(both),
        "not {blue:?}, {creature:?}"
    );
    choose(&mut runner, Some(blaze));
    assert_eq!(offered(&mut runner), Some(vec![shock]));
    choose(&mut runner, Some(shock));
    assert_eq!(offered(&mut runner), None);
    assert_eq!((runner.life(P0), runner.life(P1)), (16, 14));
}
