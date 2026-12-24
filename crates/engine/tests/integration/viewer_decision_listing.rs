//! One viewer's legal-action result comes from one listing of the legal
//! actions, and says exactly what the engine's separate listings say.
//!
//! [`listed_separately`] asks each public product by itself, as the server and
//! the peer-to-peer host do: the viewer's legal actions, the pass
//! recommendation, the stuck-decision report and the interaction projection.
//! [`derive_viewer_decision`] must return the same bytes for every seat, on
//! every board here, for less work.
//!
//! The boards: played-out games with real cards that lead through many prompts,
//! the committed saved games, a board wide with tokens, and boards with
//! hexproof, cost-changing and untap-cost cards.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use engine::ai_support::{
    auto_pass_recommended_for_viewer, legal_actions_for_viewer, stuck_decision_diagnostic,
};
use engine::database::card_db::CardDatabase;
use engine::game::engine::apply;
use engine::game::interaction::{
    bind_interaction_authority, derive_viewer_decision, derive_viewer_interaction,
    object_action_payloads, ViewerDecision,
};
use engine::game::layers::flush_layers;
use engine::game::perf_counters::{self, decision_listing_snapshot, DecisionListingCounters};
use engine::game::scenario::{GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::game::turn_control::authorized_submitters;
use engine::game::visibility::filter_state_for_viewer;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, GameState, WaitingFor};
use engine::types::interaction::InteractionSessionId;
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

use crate::committed_dump_walk::restore_committed;
use crate::loop_shortcut_drain_boards::collect_gz;
use crate::support::shared_card_db;

const P2: PlayerId = PlayerId(2);

/// Someone who watches and has no seat.
const SPECTATOR: PlayerId = PlayerId(u8::MAX);

/// The four products, each from its own listing.
fn listed_separately(state: &GameState, filtered: &GameState, viewer: PlayerId) -> ViewerDecision {
    let (actions, spell_costs, legal_actions_by_object) = legal_actions_for_viewer(state, viewer);
    let auto_pass_recommended = auto_pass_recommended_for_viewer(state, viewer, &actions);
    ViewerDecision {
        actions,
        spell_costs,
        legal_actions_by_object,
        auto_pass_recommended,
        stuck_diagnostic: stuck_decision_diagnostic(state),
        interaction: derive_viewer_interaction(state, filtered, viewer),
    }
}

/// The decision as the bytes that reach the app: maps in key order, each
/// object's actions with their published identities.
fn wire(decision: &ViewerDecision) -> String {
    let costs: BTreeMap<u64, _> = decision
        .spell_costs
        .iter()
        .map(|(id, cost)| (id.0, cost))
        .collect();
    let by_object: BTreeMap<u64, _> = object_action_payloads(&decision.legal_actions_by_object)
        .into_iter()
        .map(|(id, actions)| (id.0, actions))
        .collect();
    serde_json::to_string(&(
        &decision.actions,
        costs,
        by_object,
        decision.auto_pass_recommended,
        &decision.stuck_diagnostic,
        &decision.interaction,
    ))
    .expect("the decision serializes")
}

/// The state as the bridge lists it: an authority bound, the layers flushed.
fn ready(state: &GameState) -> GameState {
    let mut state = state.clone();
    if state.interaction_session_id.is_none() {
        let _ = bind_interaction_authority(
            &mut state,
            InteractionSessionId("viewer-decision-listing".to_string()),
        );
    }
    flush_layers(&mut state);
    state
}

/// What deriving one decision took.
#[derive(Debug, Default, PartialEq)]
struct Cost {
    passes: DecisionListingCounters,
    /// Whole-game copies made to try candidates and payments on.
    copies: u64,
}

struct Work {
    separate: Cost,
    shared: Cost,
}

fn counted<T>(run: impl FnOnce() -> T) -> (T, Cost) {
    perf_counters::reset();
    let value = run();
    let copies = perf_counters::snapshot();
    let cost = Cost {
        passes: decision_listing_snapshot(),
        copies: copies.state_clone_for_legality
            + copies.priority_cast_probe_state_clones
            + copies.auto_payment_borrowed_wrapper_calls,
    };
    (value, cost)
}

/// Compare both ways of listing for one viewer, and return what each cost.
fn compare(label: &str, state: &GameState, filtered: &GameState, viewer: PlayerId) -> Work {
    let (separate, separate_cost) = counted(|| listed_separately(state, filtered, viewer));
    let (shared, shared_cost) = counted(|| derive_viewer_decision(state, filtered, viewer));
    assert_eq!(
        wire(&shared),
        wire(&separate),
        "{label}: the shared listing differs for {viewer:?} at {}",
        state.waiting_for.variant_name()
    );
    assert!(
        shared_cost.passes.listings <= separate_cost.passes.listings
            && shared_cost.copies <= separate_cost.copies,
        "{label}: {viewer:?} at {}: {shared_cost:?} against {separate_cost:?}",
        state.waiting_for.variant_name()
    );
    Work {
        separate: separate_cost,
        shared: shared_cost,
    }
}

/// Every seat and a spectator, each on the full state (as the local app asks)
/// and, for whoever may answer, on the state filtered for them (as the
/// peer-to-peer host asks).
fn compare_every_viewer(label: &str, state: &GameState) {
    let state = ready(state);
    let submitters = authorized_submitters(&state);
    for viewer in state
        .players
        .iter()
        .map(|player| player.id)
        .chain([SPECTATOR])
    {
        compare(label, &state, &state, viewer);
        if submitters.contains(&viewer) {
            let filtered = filter_state_for_viewer(&state, viewer);
            compare(label, &state, &filtered, viewer);
        }
    }
}

/// A small repeatable random sequence.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % sides
    }
}

/// Answer the current decision with one of its legal actions, at random: at
/// priority rather a play than a pass, now and then a mana tap or a payment by
/// hand.
fn take_a_step(state: &mut GameState, dice: &mut Dice) -> bool {
    let Some(submitter) = authorized_submitters(state).first().copied() else {
        return false;
    };
    let (mut options, _, by_object) = legal_actions_for_viewer(state, submitter);
    if matches!(state.waiting_for, WaitingFor::Priority { .. }) {
        if dice.roll(6) == 0 {
            let mut taps: Vec<GameAction> = by_object
                .into_iter()
                .collect::<BTreeMap<_, _>>()
                .into_values()
                .flatten()
                .filter(GameAction::is_mana_ability)
                .collect();
            if !taps.is_empty() {
                options = vec![taps.swap_remove(dice.roll(taps.len()))];
            }
        } else if options.len() > 1 && dice.roll(5) != 0 {
            options.retain(|action| !matches!(action, GameAction::PassPriority));
        }
    }
    while !options.is_empty() {
        let mut action = options.swap_remove(dice.roll(options.len()));
        if let GameAction::CastSpell { payment_mode, .. } = &mut action {
            if dice.roll(3) == 0 {
                *payment_mode = CastPaymentMode::Manual;
            }
        }
        let mut next = state.clone();
        if apply(&mut next, submitter, action).is_ok() {
            *state = next;
            return true;
        }
    }
    false
}

/// Play `steps` random steps, comparing at each, and note the prompts met.
fn play_out(label: &str, mut state: GameState, seed: u64, steps: usize) -> BTreeSet<&'static str> {
    let mut dice = Dice(seed);
    let mut prompts = BTreeSet::new();
    for step in 0..steps {
        if matches!(state.waiting_for, WaitingFor::GameOver { .. }) {
            break;
        }
        prompts.insert(state.waiting_for.variant_name());
        compare_every_viewer(&format!("{label}, seed {seed}, step {step}"), &state);
        if !take_a_step(&mut state, &mut dice) {
            break;
        }
    }
    prompts
}

/// Two or three players with the same cards in hand and library and enough
/// lands to cast them.
fn table(db: &CardDatabase, players: u8, hand: &[&str], in_play: &[&str]) -> GameState {
    let mut scenario = GameScenario::new_n_player(players, 7);
    scenario.at_phase(Phase::PreCombatMain);
    for player in (0..players).map(PlayerId) {
        for color in [
            ManaColor::White,
            ManaColor::Blue,
            ManaColor::Black,
            ManaColor::Red,
            ManaColor::Green,
        ] {
            scenario.add_basic_land(player, color);
        }
        for name in in_play {
            scenario.add_real_card(player, name, Zone::Battlefield, db);
        }
        for name in hand {
            scenario.add_real_card(player, name, Zone::Hand, db);
            scenario.add_real_card(player, name, Zone::Library, db);
        }
        for name in ["Forest", "Grizzly Bears", "Island", "Lightning Bolt"] {
            scenario.add_real_card(player, name, Zone::Library, db);
            scenario.add_real_card(player, name, Zone::Graveyard, db);
        }
    }
    scenario.build().state().clone()
}

/// Every prompt named here has to turn up, or the cards no longer lead there.
fn assert_met(prompts: &BTreeSet<&'static str>, expected: &[&str]) {
    let missing: Vec<_> = expected
        .iter()
        .filter(|prompt| !prompts.contains(**prompt))
        .collect();
    assert!(missing.is_empty(), "not met: {missing:?}; met: {prompts:?}");
}

#[test]
fn shared_listing_is_the_separate_one_while_spells_and_abilities_are_played() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let mut prompts = BTreeSet::new();
    for seed in 1..=3 {
        prompts.extend(play_out(
            "spells",
            table(
                db,
                2,
                &[
                    "Shock",
                    "Izzet Charm",
                    "Opt",
                    "Blaze",
                    "Burst Lightning",
                    "Mana Leak",
                ],
                &["Llanowar Elves", "Merfolk Looter"],
            ),
            seed,
            30,
        ));
        prompts.extend(play_out(
            "permanents",
            table(
                db,
                3,
                &[
                    "Clone",
                    "Steam Vents",
                    "Cavern of Souls",
                    "Mulldrifter",
                    "Jadelight Ranger",
                ],
                &["Viscera Seer", "Birds of Paradise"],
            ),
            seed,
            30,
        ));
        prompts.extend(play_out(
            "library and hand",
            table(
                db,
                2,
                &[
                    "Demonic Tutor",
                    "Consider",
                    "Brainstorm",
                    "Mind Rot",
                    "Impulse",
                    "Village Rites",
                ],
                &["Syndic of Tithes", "Springleaf Drum"],
            ),
            seed,
            30,
        ));
    }
    assert_met(
        &prompts,
        &[
            "Priority",
            "ManaPayment",
            "TargetSelection",
            "ScryChoice",
            "SearchChoice",
        ],
    );
}

#[test]
fn shared_listing_is_the_separate_one_on_every_saved_game() {
    let mut saves: Vec<PathBuf> = Vec::new();
    collect_gz(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        &mut saves,
    );
    saves.sort();
    let mut compared = 0;
    for path in &saves {
        // A few committed files are not whole games, or are ones that production
        // refuses to restore; `committed_dump_walk` pins which.
        let Ok(state) = restore_committed(path) else {
            continue;
        };
        let name = path.file_name().expect("a file").to_string_lossy();
        compare_every_viewer(&name, &state);
        compared += 1;
    }
    assert!(compared >= 25, "only {compared} saved games restored");
}

#[test]
fn shared_listing_is_the_separate_one_on_a_wide_token_board() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let mut scenario = GameScenario::new_n_player(3, 11);
    scenario.at_phase(Phase::PreCombatMain);
    for _ in 0..40 {
        scenario.add_real_card(P0, "Scute Swarm", Zone::Battlefield, db);
    }
    for player in [P0, P1, P2] {
        for color in [ManaColor::Green, ManaColor::Red, ManaColor::Blue] {
            scenario.add_basic_land(player, color);
            scenario.add_basic_land(player, color);
        }
        scenario.add_vanilla(player, 2, 2);
    }
    for name in [
        "Doubling Cube",
        "Omnath, Locus of Mana",
        "Llanowar Elves",
        "Goblin Bombardment",
    ] {
        scenario.add_real_card(P0, name, Zone::Battlefield, db);
    }
    for name in [
        "Forest",
        "Shock",
        "Clone",
        "Chord of Calling",
        "Stoke the Flames",
    ] {
        scenario.add_real_card(P0, name, Zone::Hand, db);
    }
    let prompts = play_out("40 Scute Swarms", scenario.build().state().clone(), 5, 6);
    assert_met(&prompts, &["Priority"]);
}

#[test]
fn shared_listing_is_the_separate_one_with_hexproof_and_changed_costs() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let hand = [
        "Shock",
        "Pacifism",
        "Myr Enforcer",
        "Treasure Cruise",
        "Dismember",
        "Force of Will",
        "Blasphemous Act",
        "Solitude",
    ];
    for in_play in [
        &["Slippery Bogle", "Invisible Stalker"][..],
        &[
            "Thalia, Guardian of Thraben",
            "Gladecover Scout",
            "Sol Ring",
        ],
        &[
            "Sphere of Resistance",
            "Witherbloom, the Balancer",
            "Azorius Signet",
        ],
        &[
            "Halo Fountain",
            "Springleaf Drum",
            "Phyrexian Altar",
            "Grizzly Bears",
        ],
        &[
            "Manabarbs",
            "Zhur-Taa Druid",
            "Overflowing Basin",
            "Mystic Gate",
        ],
        &[
            "Ghostly Prison",
            "Rhystic Study",
            "Smothering Tithe",
            "Birds of Paradise",
        ],
    ] {
        play_out(&in_play.join(", "), table(db, 2, &hand, in_play), 3, 12);
    }
}

/// The active player waits while another player decides, and the other way
/// round: the one who may act gets the list, everyone else an empty one.
#[test]
fn shared_listing_is_the_separate_one_when_a_player_out_of_turn_decides() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let mut state = table(db, 3, &["Shock", "Counterspell"], &["Merfolk Looter"]);
    state.active_player = P0;
    for holder in [P1, P2] {
        state.waiting_for = WaitingFor::Priority { player: holder };
        state.priority_player = holder;
        compare_every_viewer("out of turn", &state);
        let ready = ready(&state);
        assert!(derive_viewer_decision(&ready, &ready, holder).actions.len() > 1);
        assert!(derive_viewer_decision(&ready, &ready, P0)
            .actions
            .is_empty());
    }
}

/// The saving, in passes over the board: one listing and one walk down the
/// auto-pass ladder for a player with priority, and fewer copies of the game.
#[test]
fn one_result_at_priority_takes_one_listing() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let state = ready(&table(
        db,
        2,
        &["Shock", "Opt", "Clone", "Lightning Bolt"],
        &["Llanowar Elves", "Sol Ring", "Merfolk Looter"],
    ));
    let Work { separate, shared } = compare("priority", &state, &state, P0);
    assert_eq!(shared.passes.listings, 1, "{shared:?}");
    assert_eq!(shared.passes.pass_ladders, 1, "{shared:?}");
    assert!(separate.passes.listings >= 3, "{separate:?}");
    assert_eq!(separate.passes.pass_ladders, 2, "{separate:?}");
    assert!(shared.passes.manual_payment_trials > 0, "{shared:?}");
    assert!(shared.copies < separate.copies, "{shared:?} {separate:?}");

    // For whoever may not act nothing is listed.
    let waiting = compare("priority", &state, &state, P1);
    assert_eq!(waiting.shared, Cost::default());
}

/// A prompt that is not a priority window is listed once as well; the
/// stuck-decision report reads the same list.
#[test]
fn one_result_at_a_prompt_takes_one_listing() {
    let Some(db) = shared_card_db() else {
        return;
    };
    // Steam Vents asks for 2 life as it enters.
    let mut state = table(db, 2, &["Steam Vents"], &[]);
    let play = legal_actions_for_viewer(&state, P0)
        .0
        .into_iter()
        .find(|action| matches!(action, GameAction::PlayLand { .. }))
        .expect("a land to play");
    apply(&mut state, P0, play).expect("the land drop");
    assert!(
        !matches!(state.waiting_for, WaitingFor::Priority { .. }),
        "Steam Vents asks for 2 life"
    );
    let state = ready(&state);
    let Work { separate, shared } = compare("shock land", &state, &state, P0);
    assert_eq!(shared.passes.listings, 1, "{shared:?}");
    assert!(separate.passes.listings >= 3, "{separate:?}");
}
