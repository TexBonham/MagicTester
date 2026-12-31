//! CR 608.2c: "For each nonland card revealed this way, add {G} and you gain 1 life. Then each
//! player draws a card." Only the "for each" sentence is repeated: the one after it is followed
//! once, also when there was nothing to repeat.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::events::{GameEvent, PlayerActionKind};
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaType};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const SELVALA: &str = "Parley — {T}: Each player reveals the top card of their library. For each nonland card revealed this way, add {G} and you gain 1 life. Then each player draws a card. (Activate only as an instant.)";
/// A tempting offer of a land card.
const OFFER: &str = "Search your library for a land card and put it onto the battlefield tapped. Each opponent may search their library for a land card and put it onto the battlefield tapped. For each opponent who searches a library this way, search your library for a land card and put it onto the battlefield tapped. Then each player who searched a library this way shuffles.";
const WAVE: &str = "Each player sacrifices all artifacts, enchantments, and nonbasic lands they control. For each land sacrificed this way, its controller may search their library for a basic land card and put it onto the battlefield tapped. Then each player who searched their library this way shuffles.";

/// Activates Selvala; `nonland` says for each player whether the top card of their library is a
/// creature. Returns the green mana and life P0 got and the cards each player drew.
fn parley(nonland: [bool; 2]) -> (usize, i32, [usize; 2]) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for (player, nonland) in [P0, P1].into_iter().zip(nonland) {
        scenario.with_library_top(player, &["Rest", "Rest", "Rest"]);
        if nonland {
            scenario.add_creature_to_library_top(player, "Bear", 2, 2);
        } else {
            scenario.add_land_to_library_top(player, "Desert");
        }
    }
    let selvala = scenario
        .add_creature_from_oracle(P0, "Selvala, Explorer Returned", 2, 4, SELVALA)
        .id();
    let mut runner = scenario.build();
    let life = runner.life(P0);
    runner
        .act(GameAction::ActivateAbility {
            source_id: selvala,
            ability_index: 0,
            payment_mode: Default::default(),
        })
        .unwrap();
    runner.pass_both_players();
    let state = runner.state();
    assert!(state.stack.is_empty(), "{:?}", state.waiting_for);
    (
        state.players[0].mana_pool.count_color(ManaType::Green),
        runner.life(P0) - life,
        [0, 1].map(|seat| state.players[seat].hand.len()),
    )
}

#[test]
fn selvala_draws_once_for_any_number_of_nonland_cards() {
    assert_eq!(parley([true, true]), (2, 2, [1, 1]));
    assert_eq!(parley([true, false]), (1, 1, [1, 1]));
    assert_eq!(parley([false, false]), (0, 0, [1, 1]));
}

/// Resolves the stack: takes the first card of every search and answers offers with `accept`.
/// Returns how often each player shuffled.
fn shuffles(runner: &mut GameRunner, accept: bool) -> [usize; 2] {
    let mut events = Vec::new();
    for _ in 0..40 {
        let action = match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => {
                let by = |player: PlayerId| {
                    events
                        .iter()
                        .filter(|event| {
                            matches!(
                                event,
                                GameEvent::PlayerPerformedAction {
                                    player_id,
                                    action: PlayerActionKind::ShuffledLibrary,
                                    ..
                                } if *player_id == player
                            )
                        })
                        .count()
                };
                return [by(P0), by(P1)];
            }
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::OptionalEffectChoice { .. } => GameAction::DecideOptionalEffect { accept },
            WaitingFor::SearchChoice { cards, .. } => GameAction::SelectCards {
                cards: cards[..1].to_vec(),
            },
            other => panic!("unexpected prompt {other:?}"),
        };
        events.extend(runner.act(action).unwrap().events);
    }
    panic!("the spell never resolved");
}

fn lands(runner: &GameRunner, player: PlayerId) -> usize {
    let state = runner.state();
    let is_land = |id: &&ObjectId| {
        let object = &state.objects[id];
        object.zone == Zone::Battlefield && object.controller == player
    };
    state.battlefield.iter().filter(is_land).count()
}

#[test]
fn a_tempting_offer_shuffles_once_whatever_the_opponent_says() {
    for (accept, mine, theirs, shuffled) in [(false, 1, 0, [1, 0]), (true, 2, 1, [1, 1])] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        for player in [P0, P1] {
            for _ in 0..4 {
                scenario.add_land_to_library_top(player, "Desert");
            }
        }
        let spell = scenario
            .add_spell_to_hand_from_oracle(P0, "Tempting Harvest", false, OFFER)
            .id();
        let mut runner = scenario.build();
        runner.cast(spell).commit();
        assert_eq!(
            shuffles(&mut runner, accept),
            shuffled,
            "accepted: {accept}"
        );
        assert_eq!([lands(&runner, P0), lands(&runner, P1)], [mine, theirs]);
    }
}

/// The same behind a question for each land.
#[test]
fn wave_of_vitriol_shuffles_each_library_once() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for (player, nonbasic) in [(P0, 2), (P1, 1)] {
        for _ in 0..nonbasic {
            scenario.add_land(player, "Guildgate");
        }
        for _ in 0..3 {
            scenario
                .add_land_to_library_top(player, "Forest")
                .as_basic();
        }
    }
    scenario.add_basic_land(P1, ManaColor::Blue);
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Wave of Vitriol", false, WAVE)
        .id();
    let mut runner = scenario.build();
    runner.cast(spell).commit();
    assert_eq!(shuffles(&mut runner, true), [1, 1]);
    assert_eq!([lands(&runner, P0), lands(&runner, P1)], [2, 2]);
}
