//! CR 400.7 + CR 113.2c: "if this is the second time this ability has resolved this turn" counts
//! the resolutions of this ability of this object. A permanent that left and came back starts from
//! the beginning (Tannuk), the other face of a card has other abilities (Prowl), and the halves of
//! "whenever A and whenever B" are one ability (Victor).

use std::path::Path;

use engine::database::card_db::CardDatabase;
use engine::game::combat::AttackTarget;
use engine::game::game_object::RoomDoor;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::game::transform::transform_permanent;
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::shared_card_db;

const TANNUK: &str = "Landfall — Whenever a land you control enters, Tannuk deals 1 damage to each opponent. If this is the second time this ability has resolved this turn, draw a card.";
const CLOUDSHIFT: &str = "Exile target creature you control, then return that card to the battlefield under your control.";
const ONE_MORE_LAND: &str = "You may play an additional land on each of your turns.";
const VICTOR: &str = "Eerie — Whenever an enchantment you control enters and whenever you fully unlock a Room, surveil 2 if this is the first time this ability has resolved this turn. If it's the second time, each opponent discards a card. If it's the third time, put a creature card from a graveyard onto the battlefield under your control.";

fn board() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Library Card"; 6]);
    }
    scenario
}

/// Everything on the stack resolves; a surveil leaves its cards on top.
fn settle(runner: &mut GameRunner) {
    for _ in 0..100 {
        let action = match &runner.state().waiting_for {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return,
            WaitingFor::SurveilChoice { .. } => GameAction::SelectCards { cards: vec![] },
            WaitingFor::DiscardChoice { cards, count, .. } => GameAction::SelectCards {
                cards: cards.iter().take(*count).copied().collect(),
            },
            WaitingFor::OrderTriggers { triggers, .. } => GameAction::OrderTriggers {
                order: (0..triggers.len()).collect(),
            },
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            other => panic!("unexpected question: {other:?}"),
        };
        runner.act(action).expect("the stack resolves");
    }
    panic!("the stack never settled");
}

fn play_land(runner: &mut GameRunner, land: ObjectId) {
    let card_id = runner.state().objects[&land].card_id;
    runner
        .act(GameAction::PlayLand {
            object_id: land,
            card_id,
        })
        .expect("P0 plays a land");
    settle(runner);
}

/// P0 plays two lands with Tannuk on the battlefield: how many cards P0 draws.
fn cards_drawn_with_tannuk(blinked_between: bool) -> usize {
    let mut scenario = board();
    let tannuk = scenario
        .add_creature_from_oracle(P0, "Tannuk, Memorial Ensign", 2, 4, TANNUK)
        .id();
    scenario.add_enchantment_from_oracle(P0, "One More Land", ONE_MORE_LAND);
    let lands: Vec<ObjectId> = (0..2)
        .map(|_| scenario.add_land_to_hand(P0, "Test Land").id())
        .collect();
    let cloudshift = scenario
        .add_spell_to_hand_from_oracle(P0, "Cloudshift", true, CLOUDSHIFT)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    play_land(&mut runner, lands[0]);
    if blinked_between {
        runner.cast(cloudshift).target_object(tannuk).resolve();
        assert_eq!(runner.state().objects[&tannuk].zone, Zone::Battlefield);
    }
    let hand = runner.state().players[0].hand.len();
    play_land(&mut runner, lands[1]);
    assert_eq!(runner.life(P1), 18);
    runner.state().players[0].hand.len() + 1 - hand
}

#[test]
fn tannuk_draws_for_the_second_land() {
    assert_eq!(cards_drawn_with_tannuk(false), 1);
}

#[test]
fn a_tannuk_that_came_back_starts_from_the_beginning() {
    assert_eq!(cards_drawn_with_tannuk(true), 0);
}

fn plus_counters(runner: &GameRunner, id: ObjectId) -> u32 {
    let counters = runner.state().objects[&id].counters(Reader::Outside);
    counters.get(&CounterType::Plus1Plus1).copied().unwrap_or(0)
}

/// The front face's attack ability resolves, Prowl converts, and two creatures enter one after
/// the other. The back face's ability resolves for the first and for the second time.
#[test]
fn prowls_other_face_has_its_own_count() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/mtgjson/test_fixture.json");
    let db = CardDatabase::from_mtgjson(&path).expect("the printed cards");
    let mut scenario = board();
    let prowl = scenario.add_real_card(P0, "Prowl, Stoic Strategist", Zone::Battlefield, &db);
    let creatures: Vec<ObjectId> = (0..2)
        .map(|_| {
            scenario
                .add_creature_to_hand(P0, "Grizzly Bears", 2, 2)
                .with_mana_cost(ManaCost::generic(0))
                .id()
        })
        .collect();
    let mut runner = scenario.build();
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(prowl, AttackTarget::Player(P1))])
        .expect("Prowl attacks");
    if matches!(
        runner.state().waiting_for,
        WaitingFor::TriggerTargetSelection { .. }
    ) {
        runner
            .act(GameAction::SelectTargets { targets: vec![] })
            .expect("no target");
    }
    runner.advance_until_stack_empty();
    transform_permanent(runner.state_mut(), prowl, &mut Vec::new()).expect("Prowl converts");
    runner.combat_damage();
    runner.advance_to_phase(Phase::PostCombatMain);
    assert!(runner.state().objects[&prowl].transformed);
    for (creature, counters, still_a_vehicle) in [(creatures[0], 1, true), (creatures[1], 2, false)]
    {
        runner.cast(creature).resolve();
        runner.advance_until_stack_empty();
        assert_eq!(plus_counters(&runner, prowl), counters);
        assert_eq!(runner.state().objects[&prowl].transformed, still_a_vehicle);
    }
}

/// The Room enters (first time: surveil), then its second door is unlocked (second time: P1
/// discards).
#[test]
fn victor_counts_both_of_its_events_together() {
    let db = shared_card_db().expect("the printed cards");
    let mut scenario = board();
    scenario.add_creature_from_oracle(P0, "Victor, Valgavoth's Seneschal", 3, 3, VICTOR);
    let room = scenario.add_real_card(P0, "Unholy Annex", Zone::Hand, db);
    scenario.add_card_to_hand(P1, "Last Card");
    let mana = (0..12)
        .map(|_| ManaUnit::new(ManaType::Black, ObjectId(0), false, vec![]))
        .collect();
    scenario.with_mana_pool(P0, mana);
    let mut runner = scenario.build();
    runner.cast(room).modal_back_face(false).commit();
    settle(&mut runner);
    assert_eq!(runner.state().objects[&room].zone, Zone::Battlefield);
    assert_eq!(runner.state().players[1].hand.len(), 1);
    runner
        .act(GameAction::UnlockRoomDoor {
            object_id: room,
            door: RoomDoor::Right,
        })
        .expect("the second door");
    settle(&mut runner);
    assert_eq!(runner.state().players[1].hand.len(), 0);
}
