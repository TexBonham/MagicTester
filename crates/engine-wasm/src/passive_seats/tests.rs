//! The call against the page's single steps, on whole boards, and each of its
//! ends. [`page_step`] is one automatic step as the page takes it: the
//! proposal and its token for a seat, and for the player the published
//! recommendation and pass submission.

use super::*;

use engine::database::CardDatabase;
use engine::game::combat::AttackTarget;
use engine::game::derived_views::derive_views;
use engine::game::scenario::{GameScenario, P0, P1};
use engine::game::scheduled_events::resolve_events;
use engine::types::game_state::{
    ActionDisposition, AutoPassRequest, CastPaymentMode, FirstPass, TurnBoundary,
};
use engine::types::log::GameLogEntry;
use engine::types::mana::{ManaColor, ManaCost};
use engine::types::phase::{PhaseStop, PhaseStopScope};
use engine::types::scheduled_event::{EventAim, EventStage, EventTiming, ScheduledEventRequest};
use engine::types::zones::Zone;
use engine::types::{ActionRejection, ActionRejectionCode, ReplayHeader, ReplayLog};
use rand::SeedableRng;
use rand_chacha::ChaCha20Rng;

use crate::{
    bind_interaction_session, clear_game_state, export_replay_log, install_game_state,
    legal_actions_result_for_viewer, set_multiplayer_mode, submit_action_inner, SubmittedAction,
    REPLAY_LOG,
};

const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);
const SEATS: [PlayerId; 3] = [P1, P2, P3];

/// The end of the player's turn against three do-nothing opponents. Each of
/// them has a land for its next two turns and a hand it has to discard from.
/// The player has a creature and draws a land every turn.
fn table() -> GameScenario {
    let mut scenario = GameScenario::new_n_player(4, 42);
    scenario.at_phase(Phase::PostCombatMain);
    for seat in SEATS {
        scenario.add_basic_land(seat, ManaColor::Green);
        for _ in 0..2 {
            scenario.add_land_to_hand(seat, "Forest").as_basic();
        }
        scenario.with_cards_in_hand(seat, &["Card"; 6]);
        scenario.with_library_top(seat, &["Card"; 12]);
    }
    scenario.add_creature(P0, "Bear", 2, 2);
    for _ in 0..3 {
        scenario.add_basic_land(P0, ManaColor::Green);
    }
    for _ in 0..12 {
        scenario.add_land_to_library_top(P0, "Forest").as_basic();
    }
    scenario
}

/// The game on `scenario`, with the identity the page's submissions are bound to.
fn game(scenario: GameScenario) -> GameState {
    let mut state = scenario.build().state().clone();
    bind_interaction_session(&mut state);
    state
}

/// Start playing `state` in this thread's engine, with a replay recording.
fn install(state: &GameState) {
    clear_game_state();
    set_multiplayer_mode(false);
    let header = ReplayHeader {
        accepted_registrations: None,
        format_config: state.format_config.clone(),
        match_config: state.match_config,
        player_count: state.players.len() as u8,
        first_player: Some(state.active_player.0),
        seed: state.rng_seed,
        deck_data: None,
    };
    REPLAY_LOG.with(|cell| cell.set(Some(ReplayLog::new(header))));
    install_game_state(Some(state.clone()));
}

fn live() -> GameState {
    with_installed_state(GameState::clone).expect("a game is installed")
}

fn seeded() -> ChaCha20Rng {
    ChaCha20Rng::seed_from_u64(7)
}

fn act(action: GameAction) {
    let submitted = submit_action_inner(P0, action.clone()).expect("a game is installed");
    assert!(
        matches!(submitted, SubmittedAction::Applied { .. }),
        "{action:?} was not applied: {submitted:?}"
    );
}

fn call(player_passes: PlayerPasses) -> AiProposalSubmission {
    play_passive_seats_inner(&SEATS, player_passes, &mut seeded())
}

/// One call that plays something, on the board after the player's pass.
fn applied(player_passes: PlayerPasses) -> ActionResult {
    match call(player_passes) {
        AiProposalSubmission::Applied { result } => *result,
        other => panic!("the call played nothing: {other:?}"),
    }
}

fn attack_with(attackers: &[ObjectId]) -> GameAction {
    GameAction::DeclareAttackers {
        attacks: attackers
            .iter()
            .map(|attacker| (*attacker, AttackTarget::Player(P1)))
            .collect(),
        bands: vec![],
    }
}

/// The player passes at the end of their turn, and the call plays on from there.
fn call_after_pass(scenario: GameScenario) -> ActionResult {
    install(&game(scenario));
    act(GameAction::PassPriority);
    applied(PlayerPasses::WhereRecommended)
}

/// One automatic step as the page takes it, or `None` where it waits for the player.
fn page_step(rng: &mut ChaCha20Rng) -> Option<ActionResult> {
    let seat = pending_decision_bindings(&live())
        .into_iter()
        .map(|binding| binding.authorized_actor)
        .find(|actor| *actor != P0);
    if let Some(seat) = seat {
        let (contract, action) = with_installed_state_mut(|state| {
            choose_ai_action(state, AiDifficulty::Passive, seat, rng)
        })
        .expect("a game is installed")
        .expect("a do-nothing seat always has an answer");
        let actor = contract.authorized_actor;
        let token = issue_ai_proposal_token(contract).expect("a local game issues proposals");
        return match submit_ai_action_proposal_inner(&token, actor, action) {
            AiProposalSubmission::Applied { result } => Some(*result),
            other => panic!("the seat's step was not applied: {other:?}"),
        };
    }
    let (recommended, pass) = with_installed_state_mut(|state| {
        flush_layers(state);
        (
            legal_actions_result_for_viewer(state, P0).auto_pass_recommended,
            derive_views(state, Some(P0)).pass_submission,
        )
    })
    .expect("a game is installed");
    if !recommended {
        return None;
    }
    let pass = pass.expect("a recommended pass can be sent");
    let (result, _) = submit_interaction_inner(P0, pass, None)
        .expect("a game is installed")
        .expect("a recommended pass is accepted");
    Some(result)
}

/// A stretch of a game, however it was played.
struct Played {
    events: Vec<GameEvent>,
    log: Vec<GameLogEntry>,
    /// The board at each of the player's decisions, the last one included.
    decisions: Vec<GameState>,
    /// How often `play_on` played something.
    count: usize,
    replay: String,
}

/// Play `start` until the player has decided `decisions` times and has to
/// decide again. They pass, and attack the first opponent with whatever can
/// attack; `play_on` does the rest.
fn play(
    start: &GameState,
    decisions: usize,
    mut play_on: impl FnMut(&mut ChaCha20Rng) -> Option<ActionResult>,
) -> Played {
    install(start);
    let mut rng = seeded();
    let mut played = Played {
        events: Vec::new(),
        log: Vec::new(),
        decisions: Vec::new(),
        count: 0,
        replay: String::new(),
    };
    for _ in 0..decisions {
        let choice = match live().waiting_for {
            WaitingFor::Priority { player: P0 } => GameAction::PassPriority,
            WaitingFor::DeclareAttackers {
                player: P0,
                valid_attacker_ids,
                ..
            } => attack_with(&valid_attacker_ids),
            other => panic!("not a decision of this test's player: {other:?}"),
        };
        act(choice);
        while let Some(result) = play_on(&mut rng) {
            played.events.extend(result.events);
            played.log.extend(result.log_entries);
            played.count += 1;
        }
        with_installed_state_mut(flush_layers).expect("a game is installed");
        played.decisions.push(live());
    }
    played.replay = export_replay_log().expect("the game is recorded");
    played
}

/// The whole of a state, with the order taken out of its lists: a set is
/// written in the order of its hash, which differs between two equal games.
fn contents(state: &GameState) -> serde_json::Value {
    fn sort(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Array(items) => {
                items.iter_mut().for_each(sort);
                items.sort_by_key(ToString::to_string);
            }
            serde_json::Value::Object(fields) => fields.values_mut().for_each(sort),
            _ => {}
        }
    }
    let mut value = serde_json::to_value(state).expect("a state serializes");
    sort(&mut value);
    value
}

fn lands_played(events: &[GameEvent]) -> Vec<PlayerId> {
    events
        .iter()
        .filter_map(|event| match event {
            GameEvent::LandPlayed { player_id, .. } => Some(*player_id),
            _ => None,
        })
        .collect()
}

fn turns_started(events: &[GameEvent]) -> Vec<PlayerId> {
    events
        .iter()
        .filter_map(|event| match event {
            GameEvent::TurnStarted { player_id, .. } => Some(*player_id),
            _ => None,
        })
        .collect()
}

const DRAW_WATCHER: &str = "Whenever an opponent draws a card, you gain 1 life.";

/// The same game, once by the page's single steps and once by calls: same
/// boards, events, log and replay, in the same order. The player's trigger puts
/// something on the stack in every opponent's turn, and the opponents discard,
/// which is chosen at random.
#[test]
fn plays_the_same_game_as_single_steps() {
    let mut scenario = table();
    scenario.add_creature_from_oracle(P0, "Watcher", 1, 1, DRAW_WATCHER);
    let start = game(scenario);
    // Each round is the player's first main phase, attack, and what follows it.
    let decisions = 8;

    let steps = play(&start, decisions, page_step);
    let calls = play(&start, decisions, |rng| {
        match play_passive_seats_inner(&SEATS, PlayerPasses::WhereRecommended, rng) {
            AiProposalSubmission::Applied { result } => Some(*result),
            AiProposalSubmission::Stale { .. } => None,
            AiProposalSubmission::Rejected { rejection } => panic!("refused: {rejection:?}"),
        }
    });

    let end = steps.decisions.last().expect("the player decided");
    assert!(
        end.turn_number >= start.turn_number + 8,
        "two rounds or more"
    );
    assert!(
        steps
            .events
            .iter()
            .any(|event| matches!(event, GameEvent::Discarded { .. })),
        "reach: an opponent discards"
    );
    assert!(end.players[0].life > 20, "reach: the trigger resolves");
    assert!(end.players[1].life < 20, "reach: the player's attack hits");
    assert!(
        calls.count * 5 < steps.count,
        "{} calls for {} steps",
        calls.count,
        steps.count
    );

    assert_eq!(calls.events, steps.events);
    assert_eq!(calls.log, steps.log);
    assert_eq!(calls.replay, steps.replay);
    for (by_calls, by_steps) in calls.decisions.iter().zip(&steps.decisions) {
        assert!(by_calls == by_steps, "the boards differ");
        assert_eq!(by_calls.state_revision, by_steps.state_revision);
        assert_eq!(contents(by_calls), contents(by_steps));
    }
}

#[test]
fn a_round_against_three_opponents_takes_at_most_three_calls() {
    let start = game(table());
    let steps = play(&start, 1, page_step);
    let round = play(&start, 1, |rng| {
        match play_passive_seats_inner(&SEATS, PlayerPasses::WhereRecommended, rng) {
            AiProposalSubmission::Applied { result } => Some(*result),
            _ => None,
        }
    });

    assert!(steps.count >= 60, "reach: {} single steps", steps.count);
    assert!(round.count <= 3, "{} calls", round.count);
    let now = &round.decisions[0];
    assert_eq!(now.active_player, P0);
    assert_eq!(now.phase, Phase::PreCombatMain);
    // What happened on the way is all there, in order.
    assert_eq!(lands_played(&round.events), SEATS);
    assert_eq!(turns_started(&round.events), [P1, P2, P3, P0]);
}

#[test]
fn ends_when_an_ability_of_the_player_goes_on_the_stack_and_when_it_resolves() {
    let mut scenario = table();
    scenario.add_creature_from_oracle(P0, "Watcher", 1, 1, DRAW_WATCHER);

    call_after_pass(scenario);
    let on_the_stack = live();
    assert_eq!(on_the_stack.stack.len(), 1);
    assert_eq!(on_the_stack.stack[0].controller, P0);
    assert_eq!(
        (on_the_stack.active_player, on_the_stack.phase),
        (P1, Phase::Draw)
    );
    assert_eq!(on_the_stack.players[0].life, 20);

    let result = applied(PlayerPasses::WhereRecommended);
    let resolved = live();
    assert!(resolved.stack.is_empty());
    assert_eq!((resolved.active_player, resolved.phase), (P1, Phase::Draw));
    assert_eq!(resolved.players[0].life, 21);
    assert!(result
        .events
        .iter()
        .any(|event| matches!(event, GameEvent::StackResolved { .. })));
}

#[test]
fn ends_when_an_ability_of_an_opponent_goes_on_the_stack_and_when_it_resolves() {
    let mut scenario = table();
    scenario.add_enchantment_from_oracle(
        P2,
        "Springtime",
        "At the beginning of your upkeep, you gain 1 life.",
    );

    call_after_pass(scenario);
    let on_the_stack = live();
    assert_eq!(on_the_stack.stack.len(), 1);
    assert_eq!(on_the_stack.stack[0].controller, P2);
    assert_eq!(
        (on_the_stack.active_player, on_the_stack.phase),
        (P2, Phase::Upkeep)
    );

    applied(PlayerPasses::WhereRecommended);
    let resolved = live();
    assert!(resolved.stack.is_empty());
    assert_eq!(
        (resolved.active_player, resolved.phase),
        (P2, Phase::Upkeep)
    );
    assert_eq!(resolved.players[2].life, 21);
}

/// "Counter my next spell": the first opponent casts Counterspell inside a call. The player sees
/// it on the stack, and nobody passes for them there, although they have no answer to it.
#[test]
fn ends_when_an_opponent_answers_the_players_spell_and_waits_for_the_player() {
    let db = CardDatabase::from_integration_fixture_typing_faces_on_read()
        .expect("the committed card fixture is present");
    let mut scenario = idle_table();
    scenario.at_phase(Phase::PreCombatMain);
    let bear = scenario
        .add_creature_to_hand(P0, "Bear", 2, 2)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut state = game(scenario);
    let counter_my_next_spell = ScheduledEventRequest {
        after_turn: 0,
        card: "Counterspell".to_string(),
        aim: EventAim::BestTarget,
        timing: EventTiming::InResponse,
    };
    state.players[0].turns_taken = 1;
    state.scheduled_events = resolve_events(&db, &[counter_my_next_spell])
        .into_iter()
        .collect();
    let card_id = state.objects[&bear].card_id;
    install(&state);
    act(GameAction::CastSpell {
        object_id: bear,
        card_id,
        targets: Vec::new(),
        payment_mode: CastPaymentMode::Auto,
    });
    act(GameAction::PassPriority);

    applied(PlayerPasses::WhereRecommended);
    let answered = live();
    let EventStage::Played { caster, card, .. } = answered.scheduled_events[0].stage else {
        panic!("not cast: {:?}", answered.scheduled_events[0].stage);
    };
    assert_eq!(caster, P1);
    assert_eq!(stack_ids(&answered), [bear, card]);

    // The next call plays the opponents' passes and stops at the player.
    applied(PlayerPasses::WhereRecommended);
    let window = live();
    assert_eq!(window.waiting_for, WaitingFor::Priority { player: P0 });
    assert_eq!(stack_ids(&window), [bear, card]);
    assert!(!legal_actions_result_for_viewer(&window, P0).auto_pass_recommended);
    assert!(matches!(
        call(PlayerPasses::WhereRecommended),
        AiProposalSubmission::Stale {
            reason: "nothing_to_play"
        }
    ));

    act(GameAction::PassPriority);
    let countered = live();
    assert!(countered.stack.is_empty());
    assert_eq!(countered.objects[&bear].zone, Zone::Graveyard);
}

#[test]
fn ends_when_a_creature_attacks() {
    let mut scenario = table();
    let juggernaut = scenario
        .add_creature_from_oracle(
            P1,
            "Juggernaut",
            5,
            3,
            "This creature attacks each combat if able.",
        )
        .id();

    call_after_pass(scenario);
    let now = live();
    assert_eq!(
        (now.active_player, now.phase),
        (P1, Phase::DeclareAttackers)
    );
    let combat = now.combat.as_ref().expect("a combat is under way");
    assert_eq!(combat.attackers.len(), 1);
    assert_eq!(combat.attackers[0].object_id, juggernaut);
}

/// With mana and an instant the engine recommends no pass, so every window is
/// the player's to decide.
#[test]
fn ends_where_the_player_has_a_decision() {
    let mut scenario = table();
    scenario.add_basic_land(P0, ManaColor::Red);
    scenario.add_bolt_to_hand(P0);

    call_after_pass(scenario);
    let window = |state: &GameState| (state.active_player, state.phase, state.waiting_for.clone());
    let priority = WaitingFor::Priority { player: P0 };
    assert_eq!(window(&live()), (P0, Phase::End, priority.clone()));
    assert!(matches!(
        call(PlayerPasses::WhereRecommended),
        AiProposalSubmission::Stale {
            reason: "nothing_to_play"
        }
    ));

    act(GameAction::PassPriority);
    applied(PlayerPasses::WhereRecommended);
    assert_eq!(window(&live()), (P1, Phase::Upkeep, priority));
}

#[test]
fn ends_at_a_phase_stop_of_the_player() {
    install(&game(table()));
    act(GameAction::SetPhaseStops {
        stops: vec![PhaseStop {
            phase: Phase::End,
            scope: PhaseStopScope::OpponentsTurns,
        }],
    });
    act(GameAction::PassPriority);

    applied(PlayerPasses::WhereRecommended);
    let now = live();
    assert_eq!((now.active_player, now.phase), (P1, Phase::End));
    assert_eq!(now.waiting_for, WaitingFor::Priority { player: P0 });
    assert!(now.stack.is_empty());
}

#[test]
fn passes_nothing_for_the_player_while_their_windows_are_held() {
    install(&game(table()));
    act(GameAction::PassPriority);

    applied(PlayerPasses::Held);
    let now = live();
    assert_eq!((now.active_player, now.phase), (P0, Phase::End));
    assert_eq!(now.waiting_for, WaitingFor::Priority { player: P0 });
    assert!(
        legal_actions_result_for_viewer(&now, P0).auto_pass_recommended,
        "reach: the engine would pass here"
    );
    assert!(matches!(
        call(PlayerPasses::Held),
        AiProposalSubmission::Stale {
            reason: "nothing_to_play"
        }
    ));
}

/// The end of a turn of the player's in which, and in the next ones, they can do
/// nothing: they have no mana for the cards they draw, so the engine recommends
/// every pass.
fn idle_table() -> GameScenario {
    let mut scenario = GameScenario::new_n_player(4, 42);
    scenario.at_phase(Phase::PostCombatMain);
    for seat in SEATS {
        scenario.with_library_top(seat, &["Card"; 12]);
    }
    for _ in 0..12 {
        scenario
            .add_creature_to_library_top(P0, "Bear", 2, 2)
            .with_mana_cost(ManaCost::generic(2));
    }
    scenario
}

/// Their turn still reaches the page, and only the next call passes it.
#[test]
fn hands_the_player_their_own_turn_even_with_nothing_to_do() {
    let result = call_after_pass(idle_table());
    let now = live();
    assert_eq!((now.active_player, now.phase), (P0, Phase::PreCombatMain));
    assert_eq!(turns_started(&result.events).last(), Some(&P0));
    assert!(
        legal_actions_result_for_viewer(&now, P0).auto_pass_recommended,
        "reach: the engine would pass here"
    );

    let next = applied(PlayerPasses::WhereRecommended);
    assert_eq!(turns_started(&next.events).first(), Some(&P1));
}

/// The call before this one ended inside the player's turn, ahead of their main
/// phase. The turn still reaches the page, with the card they drew.
#[test]
fn hands_the_player_their_own_turn_after_a_trigger_in_their_upkeep() {
    let mut scenario = idle_table();
    scenario.add_enchantment_from_oracle(
        P0,
        "Springtime",
        "At the beginning of your upkeep, you gain 1 life.",
    );

    call_after_pass(scenario);
    let window = |state: &GameState| (state.active_player, state.phase, state.stack.len());
    assert_eq!(window(&live()), (P0, Phase::Upkeep, 1));
    applied(PlayerPasses::WhereRecommended);
    assert_eq!(window(&live()), (P0, Phase::Upkeep, 0));

    applied(PlayerPasses::WhereRecommended);
    let now = live();
    assert_eq!(window(&now), (P0, Phase::PreCombatMain, 0));
    assert_eq!(
        now.players[0].hand.len(),
        1,
        "the drawn card is on the board"
    );

    let next = applied(PlayerPasses::WhereRecommended);
    assert_eq!(turns_started(&next.events).first(), Some(&P1));
}

#[test]
fn hands_the_player_their_own_turn_after_a_phase_stop_in_their_draw_step() {
    install(&game(idle_table()));
    act(GameAction::SetPhaseStops {
        stops: vec![PhaseStop {
            phase: Phase::Draw,
            scope: PhaseStopScope::OwnTurn,
        }],
    });
    act(GameAction::PassPriority);
    applied(PlayerPasses::WhereRecommended);
    assert_eq!((live().active_player, live().phase), (P0, Phase::Draw));

    act(GameAction::PassPriority);
    applied(PlayerPasses::WhereRecommended);
    let now = live();
    assert_eq!((now.active_player, now.phase), (P0, Phase::PreCombatMain));
}

/// "End turn" while the player's own spell is on the stack, as the raw request
/// and as the bound one of "Fewer stops": the spell resolves, and the turn ends
/// without asking the player again. A plain pass does ask them, because they
/// hold an instant that they can cast.
#[test]
fn end_turn_over_the_players_own_spell_lets_it_resolve_and_ends_the_turn() {
    let pass = || act(GameAction::PassPriority);
    let request = || {
        act(GameAction::SetAutoPass {
            mode: AutoPassRequest::UntilTurnBoundary {
                until: TurnBoundary::EndOfCurrentTurn,
                first_pass: FirstPass::Unconditional,
            },
        })
    };
    let bound_request = || {
        let submission = derive_views(&live(), Some(P0))
            .pass_turn_submission
            .expect("the engine offers it at the player's window");
        let submitted = submit_interaction_inner(P0, submission, None);
        assert!(matches!(submitted, Ok(Ok(_))), "{submitted:?}");
    };
    let presses: [(&str, &dyn Fn(), bool); 3] = [
        ("a pass", &pass, false),
        ("the request", &request, true),
        ("the bound request", &bound_request, true),
    ];
    for (name, press, ends_the_turn) in presses {
        let mut scenario = idle_table();
        scenario.at_phase(Phase::PreCombatMain);
        let bear = scenario
            .add_creature_to_hand(P0, "Bear", 2, 2)
            .with_mana_cost(ManaCost::zero())
            .id();
        scenario
            .add_spell_to_hand_from_oracle(P0, "Spark", true, "Spark deals 1 damage to any target.")
            .with_mana_cost(ManaCost::zero());
        let state = game(scenario);
        let card_id = state.objects[&bear].card_id;
        install(&state);
        act(GameAction::CastSpell {
            object_id: bear,
            card_id,
            targets: Vec::new(),
            payment_mode: CastPaymentMode::Auto,
        });
        assert_eq!(stack_ids(&live()), [bear], "{name}");

        press();
        applied(PlayerPasses::WhereRecommended);
        assert_eq!(live().objects[&bear].zone, Zone::Battlefield, "{name}");

        let next = call(PlayerPasses::WhereRecommended);
        if ends_the_turn {
            let AiProposalSubmission::Applied { result } = next else {
                panic!("{name}: the player is asked again: {next:?}");
            };
            assert_eq!(turns_started(&result.events).first(), Some(&P1), "{name}");
        } else {
            assert!(
                matches!(
                    next,
                    AiProposalSubmission::Stale {
                        reason: "nothing_to_play"
                    }
                ),
                "reach: {name} leaves the player in their main phase: {next:?}"
            );
        }
    }
}

/// The player's idle table at the end of their first turn, with a creature and
/// an enchantment, and two events that are both due after it.
fn table_with_two_events(enchantment: &str, oracle_text: &str) -> (GameState, [ObjectId; 2]) {
    let db = CardDatabase::from_integration_fixture_typing_faces_on_read()
        .expect("the committed card fixture is present");
    let mut scenario = idle_table();
    let bear = scenario.add_creature(P0, "Bear", 2, 2).id();
    let enchantment = scenario
        .add_enchantment_from_oracle(P0, enchantment, oracle_text)
        .id();
    let mut state = game(scenario);
    let events = ["Wrath of God", "Naturalize"].map(|card| ScheduledEventRequest {
        after_turn: 1,
        card: card.to_string(),
        aim: EventAim::BestTarget,
        timing: EventTiming::OwnTurn,
    });
    state.players[0].turns_taken = 1;
    state.scheduled_events = resolve_events(&db, &events).into_iter().collect();
    (state, [bear, enchantment])
}

fn spells_cast(events: &[GameEvent]) -> Vec<(PlayerId, ObjectId)> {
    events
        .iter()
        .filter_map(|event| match event {
            GameEvent::SpellCast {
                controller,
                object_id,
                ..
            } => Some((*controller, *object_id)),
            _ => None,
        })
        .collect()
}

/// Play up to the spell of event `index`, check that the call ends at it and
/// that the game then waits for the player, and pass for them, so that it
/// resolves. Returns who cast it.
fn see_event(index: usize) -> PlayerId {
    let result = applied(PlayerPasses::WhereRecommended);
    let board = live();
    let EventStage::Played { caster, card, .. } = board.scheduled_events[index].stage else {
        panic!("not cast: {:?}", board.scheduled_events);
    };
    assert_eq!(spells_cast(&result.events), [(caster, card)]);
    assert_eq!(stack_ids(&board), [card]);

    let passes = applied(PlayerPasses::WhereRecommended);
    assert_eq!(spells_cast(&passes.events), []);
    let window = live();
    assert_eq!(window.waiting_for, WaitingFor::Priority { player: P0 });
    assert_eq!(stack_ids(&window), [card]);
    assert!(!legal_actions_result_for_viewer(&window, P0).auto_pass_recommended);
    assert!(matches!(
        call(PlayerPasses::WhereRecommended),
        AiProposalSubmission::Stale {
            reason: "nothing_to_play"
        }
    ));

    act(GameAction::PassPriority);
    // Opponents who come after the player and before the caster still have to pass.
    if !live().stack.is_empty() {
        let passes = applied(PlayerPasses::WhereRecommended);
        assert_eq!(spells_cast(&passes.events), []);
    }
    assert!(live().stack.is_empty());
    caster
}

/// Nothing more is cast up to the player's next main phase.
fn nothing_comes_before_the_players_turn() {
    let rest = applied(PlayerPasses::WhereRecommended);
    let now = live();
    assert_eq!((now.active_player, now.phase), (P0, Phase::PreCombatMain));
    assert_eq!(spells_cast(&rest.events), []);
}

#[test]
fn two_events_of_one_turn_are_cast_in_order_and_each_waits_for_the_player() {
    let (state, [bear, anthem]) =
        table_with_two_events("Glorious Anthem", "Creatures you control get +1/+1.");
    install(&state);
    act(GameAction::PassPriority);

    assert_eq!(see_event(0), P1);
    let wiped = live();
    assert_eq!(wiped.objects[&bear].zone, Zone::Graveyard);
    assert_eq!(wiped.objects[&anthem].zone, Zone::Battlefield);

    assert_eq!(see_event(1), P1);
    let now = live();
    assert_eq!(now.objects[&anthem].zone, Zone::Graveyard);
    assert_eq!((now.active_player, now.phase), (P1, Phase::PreCombatMain));
    nothing_comes_before_the_players_turn();
}

/// The first opponent's one spell of the turn is the first event, so the next
/// opponent casts the second one, in its own turn.
#[test]
fn the_next_opponent_casts_an_event_that_the_first_one_cannot() {
    let (state, [bear, law]) = table_with_two_events(
        "Rule of Law",
        "Each player can't cast more than one spell each turn.",
    );
    install(&state);
    act(GameAction::PassPriority);

    assert_eq!(see_event(0), P1);
    let wiped = live();
    assert_eq!(wiped.objects[&bear].zone, Zone::Graveyard);
    assert_eq!(wiped.objects[&law].zone, Zone::Battlefield);
    assert_eq!(wiped.active_player, P1);
    assert_eq!(
        wiped.scheduled_events[1].stage,
        EventStage::Waiting {
            last_tried_turn: Some(wiped.turn_number)
        },
        "reach: the first opponent could not cast it"
    );

    assert_eq!(see_event(1), P2);
    let now = live();
    assert_eq!(now.objects[&law].zone, Zone::Graveyard);
    assert_eq!((now.active_player, now.phase), (P2, Phase::PreCombatMain));
    nothing_comes_before_the_players_turn();
}

/// The player attacks with a first striker and another creature, and has
/// nothing left to do. Each of the two damage steps reaches the page before
/// anything after it is played.
#[test]
fn ends_when_combat_damage_is_dealt() {
    let mut scenario = idle_table();
    scenario.at_phase(Phase::PreCombatMain);
    let fencer = scenario
        .add_creature(P0, "Fencer", 2, 2)
        .first_strike()
        .id();
    let bear = scenario.add_creature(P0, "Bear", 3, 3).id();
    call_after_pass(scenario);
    assert!(matches!(
        live().waiting_for,
        WaitingFor::DeclareAttackers { player: P0, .. }
    ));
    act(attack_with(&[fencer, bear]));

    let board = |state: &GameState| {
        (
            state.active_player,
            state.phase,
            state.players[1].life,
            state.objects[&bear].tapped,
        )
    };
    applied(PlayerPasses::WhereRecommended);
    assert_eq!(board(&live()), (P0, Phase::CombatDamage, 18, true));
    applied(PlayerPasses::WhereRecommended);
    assert_eq!(board(&live()), (P0, Phase::CombatDamage, 15, true));

    let next = applied(PlayerPasses::WhereRecommended);
    assert_eq!(turns_started(&next.events).first(), Some(&P1));
}

#[test]
fn ends_when_the_game_is_over() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PostCombatMain);
    scenario.with_library_top(P0, &["Card"; 5]);

    // The opponent draws from an empty library.
    let result = call_after_pass(scenario);
    assert!(result
        .events
        .iter()
        .any(|event| matches!(event, GameEvent::GameOver { .. })));
    assert!(matches!(
        live().waiting_for,
        WaitingFor::GameOver { winner: Some(P0) }
    ));
    assert!(matches!(
        call(PlayerPasses::WhereRecommended),
        AiProposalSubmission::Stale { .. }
    ));
}

#[test]
fn leaves_a_hosted_game_alone() {
    install(&game(table()));
    act(GameAction::PassPriority);
    let before = live();

    set_multiplayer_mode(true);
    let submission = call(PlayerPasses::WhereRecommended);
    set_multiplayer_mode(false);

    assert!(matches!(
        submission,
        AiProposalSubmission::Stale {
            reason: "multiplayer_game"
        }
    ));
    assert_eq!(live().state_revision, before.state_revision);
}

/// A step that passes priority to `player`, for the bookkeeping of a call.
fn scripted(player: PlayerId) -> AiProposalSubmission {
    AiProposalSubmission::Applied {
        result: Box::new(ActionResult::applied(
            vec![GameEvent::PriorityPassed { player_id: player }],
            WaitingFor::Priority { player },
        )),
    }
}

fn refused() -> AiProposalSubmission {
    AiProposalSubmission::Rejected {
        rejection: ActionRejection::new(ActionRejectionCode::InvalidAction),
    }
}

#[test]
fn reports_a_refused_first_step() {
    let mut taken = 0;
    let submission = play_steps(|| {
        taken += 1;
        Some((refused(), Next::Step))
    });
    assert!(matches!(submission, AiProposalSubmission::Rejected { .. }));
    assert_eq!(taken, 1);
}

#[test]
fn keeps_what_was_played_before_a_refused_step() {
    let mut steps = vec![
        (scripted(P1), Next::Step),
        (scripted(P2), Next::Step),
        (refused(), Next::Step),
        (scripted(P3), Next::Step),
    ]
    .into_iter();
    let AiProposalSubmission::Applied { result } = play_steps(|| steps.next()) else {
        panic!("the steps before the refusal stand");
    };
    assert_eq!(result.waiting_for, WaitingFor::Priority { player: P2 });
    assert_eq!(result.disposition, ActionDisposition::Applied);
    let passed = [P1, P2].map(|player_id| GameEvent::PriorityPassed { player_id });
    assert_eq!(result.events, passed);
    assert_eq!(steps.len(), 1, "nothing is played after the refusal");
}

#[test]
fn takes_at_most_two_hundred_steps() {
    let mut taken = 0;
    let submission = play_steps(|| {
        taken += 1;
        Some((scripted(P1), Next::Step))
    });
    assert_eq!(taken, 200);
    assert!(matches!(submission, AiProposalSubmission::Applied { .. }));
}
