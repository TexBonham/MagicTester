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
use std::path::Path;

use engine::ai_support::{
    auto_pass_recommended_for_viewer, legal_actions_for_viewer, stuck_decision_diagnostic,
    validated_candidate_actions_for_semantic_owner,
};
use engine::database::card_db::CardDatabase;
use engine::game::casting::{
    untap_witness_scope_work_budget, with_untap_witness_scope_work_budget,
};
use engine::game::effects::resolve_ability_chain;
use engine::game::engine::apply;
use engine::game::interaction::{
    bind_interaction_authority, derive_viewer_decision, derive_viewer_interaction,
    interaction_action_id, object_action_payloads, submit_interaction, ViewerDecision,
};
use engine::game::layers::flush_layers;
use engine::game::perf_counters::{self, decision_listing_snapshot, DecisionListingCounters};
use engine::game::scenario::{GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::game::start_game;
use engine::game::turn_control::authorized_submitters;
use engine::game::visibility::filter_state_for_viewer;
use engine::types::ability::{AbilityCost, Effect, QuantityExpr, ResolvedAbility, TargetFilter};
use engine::types::actions::GameAction;
use engine::types::format::FormatConfig;
use engine::types::game_state::{
    record_captured_onsets, CastPaymentMode, GameState, LayersDirty, PersistedGameState, WaitingFor,
};
use engine::types::interaction::{
    InteractionOpportunityResponse, InteractionPresentationSurface, InteractionResponse,
    InteractionSessionId, InteractionSubmission,
};
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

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
/// peer-to-peer host asks). Returns the most listings that one result took.
fn compare_every_viewer(label: &str, state: &GameState) -> u64 {
    let state = ready(state);
    let submitters = authorized_submitters(&state);
    let mut listings = 0;
    for viewer in state
        .players
        .iter()
        .map(|player| player.id)
        .chain([SPECTATOR])
    {
        let work = compare(label, &state, &state, viewer);
        listings = listings.max(work.shared.passes.listings);
        if submitters.contains(&viewer) {
            let filtered = filter_state_for_viewer(&state, viewer);
            let work = compare(label, &state, &filtered, viewer);
            listings = listings.max(work.shared.passes.listings);
        }
    }
    listings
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

/// How a game is played on at a priority window.
#[derive(Clone, Copy)]
enum Pace {
    /// Rather a play than a pass, now and then a mana tap.
    Busy,
    /// Always pass, so that turns and combats come round.
    Passing,
    /// Play the hand out, pass while something is on the stack, then stop.
    OneCard,
}

/// What `pace` picks from at a priority window. Empty ends the game there.
fn plays(state: &GameState, pace: Pace, submitter: PlayerId, dice: &mut Dice) -> Vec<GameAction> {
    let (mut options, _, by_object) = legal_actions_for_viewer(state, submitter);
    let is_pass = |action: &GameAction| matches!(action, GameAction::PassPriority);
    match pace {
        Pace::Busy if dice.roll(6) == 0 => {
            let taps: Vec<GameAction> = by_object
                .into_iter()
                .collect::<BTreeMap<_, _>>()
                .into_values()
                .flatten()
                .filter(GameAction::is_mana_ability)
                .collect();
            if !taps.is_empty() {
                return taps;
            }
        }
        Pace::Busy => {
            if options.len() > 1 && dice.roll(5) != 0 {
                options.retain(|action| !is_pass(action));
            }
        }
        Pace::Passing => options.retain(is_pass),
        Pace::OneCard => {
            let hand = &state.players[submitter.0 as usize].hand;
            let plays: Vec<GameAction> = options
                .iter()
                .filter(|action| action.source_object().is_some_and(|id| hand.contains(&id)))
                .cloned()
                .collect();
            if !plays.is_empty() {
                return plays;
            }
            options.retain(|action| is_pass(action) && !state.stack.is_empty());
        }
    }
    options
}

/// Answer the current decision with one of its legal actions, at random, and
/// pay for a spell by hand now and then.
fn take_a_step(state: &mut GameState, pace: Pace, dice: &mut Dice) -> bool {
    let Some(submitter) = authorized_submitters(state).first().copied() else {
        return false;
    };
    let mut options = if matches!(state.waiting_for, WaitingFor::Priority { .. }) {
        plays(state, pace, submitter, dice)
    } else {
        legal_actions_for_viewer(state, submitter).0
    };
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
fn play_out(
    label: &str,
    mut state: GameState,
    pace: Pace,
    seed: u64,
    steps: usize,
) -> BTreeSet<&'static str> {
    let mut dice = Dice(seed);
    let mut prompts = BTreeSet::new();
    for step in 0..steps {
        if matches!(state.waiting_for, WaitingFor::GameOver { .. }) {
            break;
        }
        prompts.insert(state.waiting_for.variant_name());
        compare_every_viewer(&format!("{label}, seed {seed}, step {step}"), &state);
        if !take_a_step(&mut state, pace, &mut dice) {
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

/// Each card on its own, from the hand to the end of its last trigger.
#[test]
fn shared_listing_is_the_separate_one_at_every_prompt_a_card_leads_to() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let mut prompts = BTreeSet::new();
    for card in [
        "Birthing Pod",
        "Blaze",
        "Bloodbraid Elf",
        "Bonecrusher Giant",
        "Brainstorm",
        "Burst Lightning",
        "Cavern of Souls",
        "Chord of Calling",
        "Clone",
        "Cryptic Command",
        "Demonic Tutor",
        "Dismember",
        "Fact or Fiction",
        "Faithless Looting",
        "Fireball",
        "Forked Bolt",
        "Growth Spiral",
        "Impulse",
        "Izzet Charm",
        "Jadelight Ranger",
        "Liliana of the Veil",
        "Mind Rot",
        "Murderous Rider",
        "Omnath, Locus of Mana",
        "Rancor",
        "Shock",
        "Solitude",
        "Steam Vents",
        "Treasure Cruise",
        "Valakut Awakening",
        "Village Rites",
        "Walking Ballista",
    ] {
        let board = table(db, 2, &[card], &["Omnath, Locus of Mana", "Viscera Seer"]);
        prompts.extend(play_out(card, board, Pace::OneCard, 1, 16));
    }
    assert_met(
        &prompts,
        &[
            "ManaPayment",
            "ModeChoice",
            "NamedChoice",
            "OptionalCostChoice",
            "PayCost",
            "Priority",
            "ReplacementChoice",
            "SearchChoice",
            "TargetSelection",
        ],
    );
}

#[test]
fn shared_listing_is_the_separate_one_while_spells_and_abilities_are_played() {
    let Some(db) = shared_card_db() else {
        return;
    };
    for seed in 1..=2 {
        let board = table(
            db,
            3,
            &["Shock", "Mana Leak", "Opt", "Mulldrifter", "Consider"],
            &["Merfolk Looter", "Syndic of Tithes", "Lightning Greaves"],
        );
        play_out("a busy table", board, Pace::Busy, seed, 25);
    }
}

#[test]
fn shared_listing_is_the_separate_one_through_combat_and_the_turns_after() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let board = table(
        db,
        2,
        &["Shock", "Forest"],
        &[
            "Grizzly Bears",
            "Grizzly Bears",
            "Ghostly Prison",
            "Lightning Greaves",
        ],
    );
    let prompts = play_out("combat", board, Pace::Passing, 2, 40);
    assert_met(&prompts, &["Priority", "DeclareAttackers"]);
}

/// All players decide about their opening hands at once, so nobody's listing
/// can stand for another's.
#[test]
fn shared_listing_is_the_separate_one_while_every_player_may_mulligan() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let mut scenario = GameScenario::new_n_player(3, 3);
    for player in [P0, P1, P2] {
        for name in ["Forest", "Shock", "Grizzly Bears", "Serum Powder"] {
            for _ in 0..5 {
                scenario.add_real_card(player, name, Zone::Library, db);
            }
        }
    }
    let mut state = scenario.build().state().clone();
    start_game(&mut state);
    let prompts = play_out("mulligans", state, Pace::Passing, 4, 8);
    assert_met(&prompts, &["MulliganDecision"]);
}

/// CR 805.5a: a team holds priority together, and each member has their own
/// casts and activations.
#[test]
fn shared_listing_is_the_separate_one_for_teammates_with_priority() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let mut scenario = GameScenario::new_with_format(FormatConfig::two_headed_giant(), 4, 9);
    scenario.at_phase(Phase::PreCombatMain);
    for player in (0..4).map(PlayerId) {
        scenario.add_basic_land(player, ManaColor::Red);
        scenario.add_basic_land(player, ManaColor::Green);
        scenario.add_real_card(player, "Llanowar Elves", Zone::Battlefield, db);
        for name in ["Shock", "Grizzly Bears", "Forest"] {
            scenario.add_real_card(player, name, Zone::Hand, db);
            scenario.add_real_card(player, name, Zone::Library, db);
        }
    }
    let board = scenario.build().state().clone();
    let prompts = play_out("two-headed giant", board, Pace::Busy, 6, 10);
    assert_met(&prompts, &["Priority"]);
}

/// A committed saved game, or `None` for a file that is not a whole game or
/// that production refuses to restore.
fn saved_game(path: &Path) -> Option<GameState> {
    let packed = std::fs::read(path).expect("a committed file");
    let mut document: serde_json::Value =
        serde_json::from_reader(flate2::read::GzDecoder::new(packed.as_slice())).ok()?;
    record_captured_onsets(&mut document);
    let board = document.get("gameState").cloned();
    [Some(document), board]
        .into_iter()
        .flatten()
        .find_map(|game| {
            serde_json::from_value::<PersistedGameState>(game)
                .ok()?
                .into_game_state()
                .ok()
        })
}

/// In each of them one player decides, and one listing answers for everything.
#[test]
fn shared_listing_is_the_separate_one_on_every_saved_game() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut paths: Vec<_> = std::fs::read_dir(&fixtures)
        .expect("the committed fixtures")
        .map(|entry| entry.expect("a directory entry").path())
        .filter(|path| path.to_string_lossy().ends_with(".json.gz"))
        .collect();
    paths.sort();
    let mut compared = 0;
    for path in &paths {
        let Some(state) = saved_game(path) else {
            continue;
        };
        let name = path.file_name().expect("a file").to_string_lossy();
        let listings = compare_every_viewer(&name, &state);
        assert!(listings <= 1, "{name} took {listings} listings");
        compared += 1;
    }
    assert!(
        compared >= 25,
        "only {compared} of {} saved games restored",
        paths.len()
    );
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
    let board = scenario.build().state().clone();
    let prompts = play_out("40 Scute Swarms", board, Pace::Busy, 5, 6);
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
        let board = table(db, 2, &hand, in_play);
        play_out(&in_play.join(", "), board, Pace::Busy, 3, 12);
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

/// Every exact choice in `decision`, submitted by its id, performs the action
/// it was shown for. A submission lists the choices for itself, so an entry
/// that only one of the two lists holds would shift every id after it.
/// Returns how many choices were submitted.
fn submit_every_choice(
    label: &str,
    state: &GameState,
    viewer: PlayerId,
    decision: &ViewerDecision,
) -> usize {
    let mut submitted = 0;
    for opportunity in &decision.interaction.opportunities {
        let InteractionOpportunityResponse::ExactChoices { choices } = &opportunity.response else {
            continue;
        };
        for choice in choices {
            let shown = choice.surfaces.iter().find_map(|surface| match surface {
                InteractionPresentationSurface::Action { action_id, .. } => action_id.clone(),
                _ => None,
            });
            let submission = InteractionSubmission {
                interaction_id: opportunity.interaction_id.clone(),
                response: InteractionResponse::Choose {
                    choice_id: choice.id.clone(),
                },
            };
            let applied = submit_interaction(&mut state.clone(), viewer, submission)
                .unwrap_or_else(|error| panic!("{label}: {choice:?} is refused: {error:?}"));
            assert_eq!(
                Some(interaction_action_id(&applied.action)),
                shown,
                "{label}: choice {:?} performed {:?}",
                choice.id,
                applied.action
            );
            submitted += 1;
        }
    }
    submitted
}

/// The work that `list` asks for to find out which untap costs can be paid.
fn untap_search_work<T>(list: impl FnOnce() -> T) -> (T, usize) {
    let before = perf_counters::untap_witness_scope_work_requested();
    let listed = list();
    let work = perf_counters::untap_witness_scope_work_requested() - before;
    (listed, work as usize)
}

/// A listing that runs out of the allowance for untap costs may leave an offer
/// out, and must not stand for the interaction's own listing, which starts with
/// a fresh one. Allowances from none to more than enough are tried on `state`:
/// both ways of listing agree at each, and so does every submission.
///
/// Returns whether a small allowance ever left an offer out.
fn compare_at_many_allowances(label: &str, state: &GameState) -> bool {
    let state = ready(state);
    let (full, needed) = untap_search_work(|| legal_actions_for_viewer(&state, P0).0);
    assert!(
        (1..untap_witness_scope_work_budget() as usize).contains(&needed),
        "{label}: a search that ends by itself, not {needed} units of work"
    );
    // The interaction's own listing must never be the one that runs out while
    // the shared one does not.
    let (_, own) = untap_search_work(|| validated_candidate_actions_for_semantic_owner(&state, P0));
    assert!(own <= needed, "{label}: {own} units against {needed}");

    let mut left_out = false;
    let allowances: BTreeSet<usize> = (0..=needed)
        .step_by(needed.div_ceil(10))
        .chain(own.saturating_sub(1)..=own + 1)
        .chain(needed - 1..=needed + 1)
        .collect();
    for allowance in allowances {
        with_untap_witness_scope_work_budget(allowance, || {
            let label = format!("{label}, allowance {allowance} of {needed}");
            let work = compare(&label, &state, &state, P0);
            // Work left over is what tells that nothing was cut short; without
            // it the interaction lists for itself, as the separate way does.
            let lists_for_itself = work.shared.passes == work.separate.passes;
            assert_eq!(lists_for_itself, allowance <= needed, "{label}");
            let decision = derive_viewer_decision(&state, &state, P0);
            assert!(submit_every_choice(&label, &state, P0, &decision) > 1);
            left_out |= decision.actions.len() < full.len();
        });
    }
    left_out
}

/// CR 601.2g: Halo Fountain's costs untap creatures that mana abilities can tap
/// first, which a bounded search has to find.
#[test]
fn shared_listing_is_the_separate_one_when_the_search_for_untap_costs_is_cut_short() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let mut left_out = false;
    for beside in [
        &["Avacyn's Pilgrim", "Avacyn's Pilgrim", "Plains"][..],
        &[
            "Avacyn's Pilgrim",
            "Springleaf Drum",
            "Grizzly Bears",
            "Plains",
        ],
        &["Avacyn's Pilgrim", "Order of Whiteclay", "Plains", "Plains"],
        &["Avacyn's Pilgrim", "Pili-Pala", "Plains", "Plains"],
    ] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        scenario.add_real_card(P0, "Halo Fountain", Zone::Battlefield, db);
        for name in beside {
            scenario.add_real_card(P0, name, Zone::Battlefield, db);
        }
        for name in ["Swords to Plowshares", "Shock"] {
            scenario.add_real_card(P0, name, Zone::Hand, db);
        }
        scenario.add_real_card(P1, "Grizzly Bears", Zone::Battlefield, db);
        let board = scenario.build().state().clone();
        let label = format!("Halo Fountain, {}", beside.join(", "));
        left_out |= compare_at_many_allowances(&label, &board);
    }
    assert!(left_out, "a small allowance never left an offer out");
}

/// The same on a wide board, where every creature is a mana source.
#[test]
fn shared_listing_is_the_separate_one_on_a_wide_halo_fountain_board() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for name in ["Halo Fountain", "Cryptolith Rite", "Sol Ring"] {
        scenario.add_real_card(P0, name, Zone::Battlefield, db);
    }
    let mut tapped = Vec::new();
    for index in 0..20 {
        let id = scenario.add_real_card(P0, "Grizzly Bears", Zone::Battlefield, db);
        if index < 12 {
            tapped.push(id);
        }
    }
    scenario.add_real_card(P0, "Swords to Plowshares", Zone::Hand, db);
    let mut board = scenario.build().state().clone();
    for id in tapped {
        board.objects.get_mut(&id).expect("a Bear").tapped = true;
    }
    assert!(compare_at_many_allowances("wide Halo Fountain", &board));
}

/// Listing flushes the layers of its own copy, so on a state with unflushed
/// layers it reads another board than the interaction does.
#[test]
fn a_listing_of_unflushed_layers_is_not_shared() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let mut state = ready(&table(db, 2, &["Shock", "Opt"], &["Merfolk Looter"]));
    let clean = compare("flushed", &state, &state, P0);
    assert_eq!(clean.shared.passes.listings, 1);
    state.layers_dirty = LayersDirty::full();
    let dirty = compare("unflushed", &state, &state, P0);
    assert_eq!(dirty.shared.passes.listings, dirty.separate.passes.listings);
}

/// CR 601.2h: a payment staged for replay is listed on its replayed copy, and
/// the interaction reads the canonical state.
#[test]
fn a_listing_of_a_replayed_payment_is_not_shared() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let source = scenario.add_vanilla(P0, 1, 1);
    scenario.add_real_card(P0, "Stinkweed Imp", Zone::Graveyard, db);
    for _ in 0..8 {
        scenario.add_real_card(P0, "Forest", Zone::Library, db);
    }
    let mut state = scenario.build().state().clone();
    // Each draw of this cost may be replaced by dredging the Imp.
    let draw = AbilityCost::EffectCost {
        effect: Box::new(Effect::Draw {
            count: QuantityExpr::Fixed { value: 1 },
            target: TargetFilter::Controller,
        }),
    };
    let payment = ResolvedAbility::new(
        Effect::PayCost {
            cost: AbilityCost::Composite {
                costs: vec![draw.clone(), draw],
            },
            scale: None,
            payer: TargetFilter::Controller,
        },
        vec![],
        source,
        P0,
    );
    resolve_ability_chain(&mut state, &payment, &mut Vec::new(), 0).expect("the payment starts");
    let state = ready(&state);
    assert!(state.payment_transaction.is_some(), "the payment is staged");
    assert_eq!(state.waiting_for.variant_name(), "ReplacementChoice");

    let Work { separate, shared } = compare("a staged payment", &state, &state, P0);
    assert_eq!(separate.passes.listings, 3, "{separate:?}");
    // The stuck-decision report still reads the first list.
    assert_eq!(shared.passes.listings, 2, "{shared:?}");
    let decision = derive_viewer_decision(&state, &state, P0);
    assert_eq!(
        submit_every_choice("a staged payment", &state, P0, &decision),
        2
    );
}
