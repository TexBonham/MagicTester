//! `DerivedViews::combat_ready`: which of the viewer's creatures could attack or
//! block, and which of the two the game is at. The app shows them in rows and
//! works nothing out itself.

use engine::database::card_db::CardDatabase;
use engine::game::combat::AttackTarget;
use engine::game::derived_views::{
    derive_filtered_views, derive_views, CombatReadyView, CombatRole, DerivedViews,
};
use engine::game::engine::{apply, start_game_with_starting_player};
use engine::game::filter_state_for_viewer;
use engine::game::game_object::{GameObject, PhaseOutCause};
use engine::game::phasing::phase_out_object;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::types::actions::{GameAction, MulliganChoice};
use engine::types::format::FormatConfig;
use engine::types::game_state::{GameState, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::{ManaColor, ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;
use serde_json::json;

use super::support::shared_card_db;

/// Someone who watches and has no seat.
const SPECTATOR: PlayerId = PlayerId(u8::MAX);

fn db() -> &'static CardDatabase {
    shared_card_db().expect("the committed card fixture is present")
}

/// `P0`'s first main phase, with a library for the turns a test plays.
fn main_phase() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Filler"; 8]);
    }
    scenario
}

fn add_real(scenario: &mut GameScenario, name: &str, zone: Zone) -> ObjectId {
    scenario.add_real_card(P0, name, zone, db())
}

fn add_mountains(scenario: &mut GameScenario, count: usize) {
    for _ in 0..count {
        scenario.add_basic_land(P0, ManaColor::Red);
    }
}

fn object_mut(runner: &mut GameRunner, id: ObjectId) -> &mut GameObject {
    runner
        .state_mut()
        .objects
        .get_mut(&id)
        .expect("the object exists")
}

/// What `viewer` is sent, on the path that every delivery takes.
fn delivered(state: &GameState, viewer: PlayerId) -> DerivedViews {
    let filtered = filter_state_for_viewer(state, viewer);
    derive_filtered_views(state, &filtered, Some(viewer))
}

fn combat_ready(runner: &GameRunner, viewer: PlayerId) -> Option<CombatReadyView> {
    delivered(runner.state(), viewer).combat_ready
}

fn attack<const N: usize>(creatures: [ObjectId; N]) -> Option<CombatReadyView> {
    Some(CombatReadyView {
        role: CombatRole::Attack,
        creatures: creatures.to_vec(),
    })
}

fn block<const N: usize>(creatures: [ObjectId; N]) -> Option<CombatReadyView> {
    Some(CombatReadyView {
        role: CombatRole::Block,
        creatures: creatures.to_vec(),
    })
}

/// Everyone passes until `done`. `P0` attacks `P1` with `attackers` whenever it
/// is asked; nobody else attacks, and nobody blocks.
fn drive(runner: &mut GameRunner, attackers: &[ObjectId], done: impl Fn(&GameState) -> bool) {
    for _ in 0..200 {
        if done(runner.state()) {
            return;
        }
        let action = match &runner.state().waiting_for {
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::DeclareAttackers { player, .. } => GameAction::DeclareAttackers {
                attacks: attackers
                    .iter()
                    .filter(|_| *player == P0)
                    .map(|id| (*id, AttackTarget::Player(P1)))
                    .collect(),
                bands: Vec::new(),
            },
            WaitingFor::DeclareBlockers { .. } => GameAction::DeclareBlockers {
                assignments: Vec::new(),
            },
            other => panic!("unexpected prompt {other:?}"),
        };
        runner.act(action).expect("the default answer is legal");
    }
    panic!(
        "never got there: {:?} in {:?}",
        runner.state().waiting_for,
        runner.state().phase
    );
}

/// Priority in `phase` with an empty stack.
fn settled_in(phase: Phase) -> impl Fn(&GameState) -> bool {
    move |state| {
        state.phase == phase
            && state.stack.is_empty()
            && matches!(state.waiting_for, WaitingFor::Priority { .. })
    }
}

fn asked_to_attack(state: &GameState) -> bool {
    matches!(state.waiting_for, WaitingFor::DeclareAttackers { .. })
}

#[test]
fn before_the_attack_it_lists_the_creatures_that_can_attack() {
    let mut scenario = main_phase();
    let ready = scenario.add_creature(P0, "Ready", 2, 2).id();
    let tapped = scenario.add_creature(P0, "Tapped", 2, 2).id();
    scenario
        .add_creature(P0, "New", 2, 2)
        .with_summoning_sickness();
    let hasty = scenario
        .add_creature(P0, "New with haste", 2, 2)
        .with_summoning_sickness()
        .haste()
        .id();
    scenario.add_creature(P0, "Wall", 0, 4).defender();
    scenario.add_creature(P1, "Not mine", 2, 2);
    scenario.add_basic_land(P0, ManaColor::Red);
    let mut runner = scenario.build();
    object_mut(&mut runner, tapped).tapped = true;

    assert_eq!(combat_ready(&runner, P0), attack([ready, hasty]));
    runner.advance_to_combat();
    assert!(asked_to_attack(runner.state()));
    assert_eq!(combat_ready(&runner, P0), attack([ready, hasty]));
}

#[test]
fn a_land_counts_while_it_is_a_creature() {
    let mut scenario = main_phase();
    let mutavault = add_real(&mut scenario, "Mutavault", Zone::Battlefield);
    scenario.with_mana_pool(
        P0,
        vec![ManaUnit::new(
            ManaType::Colorless,
            ObjectId(0),
            false,
            Vec::new(),
        )],
    );
    let mut runner = scenario.build();
    object_mut(&mut runner, mutavault).summoning_sick = false;
    assert_eq!(combat_ready(&runner, P0), attack([]));

    runner.activate(mutavault, 1).resolve();

    assert_eq!(combat_ready(&runner, P0), attack([mutavault]));
}

#[test]
fn after_the_attack_it_lists_the_creatures_that_can_block() {
    let mut scenario = main_phase();
    let attacker = scenario.add_creature(P0, "Attacker", 2, 2).id();
    let home = scenario.add_creature(P0, "Stays home", 2, 2).id();
    let new = scenario
        .add_creature(P0, "New", 2, 2)
        .with_summoning_sickness()
        .id();
    let wall = scenario.add_creature(P0, "Wall", 0, 4).defender().id();
    scenario
        .add_creature(P0, "Zombie", 2, 2)
        .with_keyword(Keyword::Decayed);
    let mut runner = scenario.build();

    runner.advance_to_combat();
    runner
        .declare_attackers(&[(attacker, AttackTarget::Player(P1))])
        .expect("the attack is legal");

    assert!(runner.state().objects[&attacker].tapped);
    assert_eq!(combat_ready(&runner, P0), block([home, new, wall]));
    drive(&mut runner, &[], settled_in(Phase::PostCombatMain));
    assert_eq!(combat_ready(&runner, P0), block([home, new, wall]));
}

#[test]
fn on_an_opponents_turn_the_opponent_attacks_and_the_viewer_blocks() {
    let mut scenario = main_phase();
    let mine = scenario.add_creature(P0, "Mine", 2, 2).id();
    let theirs = scenario.add_creature(P1, "Theirs", 2, 2).id();
    let mut runner = scenario.build();
    assert_eq!(combat_ready(&runner, P1), block([theirs]));

    drive(&mut runner, &[], |state| {
        state.active_player == P1 && settled_in(Phase::PreCombatMain)(state)
    });

    assert_eq!(combat_ready(&runner, P0), block([mine]));
    assert_eq!(combat_ready(&runner, P1), attack([theirs]));
}

#[test]
fn a_pacified_creature_can_neither_attack_nor_block() {
    let mut scenario = main_phase();
    let pacified = scenario.add_creature(P0, "Pacified", 2, 2).id();
    let free = scenario.add_creature(P0, "Free", 2, 2).id();
    let pacifism = add_real(&mut scenario, "Pacifism", Zone::Hand);
    for _ in 0..2 {
        scenario.add_basic_land(P0, ManaColor::White);
    }
    let mut runner = scenario.build();
    assert_eq!(combat_ready(&runner, P0), attack([pacified, free]));

    runner.cast(pacifism).target_object(pacified).resolve();

    assert_eq!(combat_ready(&runner, P0), attack([free]));
    drive(&mut runner, &[], settled_in(Phase::PostCombatMain));
    assert_eq!(combat_ready(&runner, P0), block([free]));
}

/// An opponent detains one of the viewer's creatures in the viewer's main phase.
#[test]
fn a_detained_creature_can_neither_attack_nor_block() {
    let mut scenario = main_phase();
    let detained = scenario.add_creature(P0, "Detained", 2, 2).id();
    let free = scenario.add_creature(P0, "Free", 2, 2).id();
    let detain = scenario
        .add_spell_to_hand_from_oracle(P1, "Jailer's Writ", true, "Detain target permanent.")
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    assert_eq!(combat_ready(&runner, P0), attack([detained, free]));

    runner.act(GameAction::PassPriority).expect("P0 passes");
    runner.cast(detain).target_object(detained).resolve();

    assert!(
        runner.state().objects[&detained].detained_by.contains(&P1),
        "the spell detained the creature"
    );
    assert_eq!(runner.state().phase, Phase::PreCombatMain);
    assert_eq!(combat_ready(&runner, P0), attack([free]));
    drive(&mut runner, &[], asked_to_attack);
    assert_eq!(combat_ready(&runner, P0), attack([free]));
    runner
        .declare_attackers(&[(detained, AttackTarget::Player(P1))])
        .expect_err("a detained creature can't be declared as an attacker");
    drive(&mut runner, &[], settled_in(Phase::PostCombatMain));
    assert_eq!(combat_ready(&runner, P0), block([free]));
}

/// Relentless Assault untaps the creatures that attacked and adds a combat phase
/// and a main phase after this main phase.
#[test]
fn a_combat_phase_added_after_the_second_main_phase_means_attack_again() {
    let mut scenario = main_phase();
    let attacker = scenario.add_creature(P0, "Attacker", 2, 2).id();
    let assault = add_real(&mut scenario, "Relentless Assault", Zone::Hand);
    add_mountains(&mut scenario, 4);
    let mut runner = scenario.build();
    drive(&mut runner, &[attacker], settled_in(Phase::PostCombatMain));
    assert_eq!(combat_ready(&runner, P0), block([]));

    runner.cast(assault).resolve();

    assert_eq!(runner.state().phase, Phase::PostCombatMain);
    assert_eq!(combat_ready(&runner, P0), attack([attacker]));
    drive(&mut runner, &[], asked_to_attack);
    assert_eq!(combat_ready(&runner, P0), attack([attacker]));
    drive(&mut runner, &[attacker], settled_in(Phase::PostCombatMain));
    assert_eq!(combat_ready(&runner, P0), block([]));
}

/// Activated in the first main phase, Aggravated Assault adds a combat phase and
/// a main phase in front of the turn's own combat phase.
#[test]
fn after_a_combat_phase_added_before_it_the_turns_own_attack_is_still_to_come() {
    let mut scenario = main_phase();
    let first = scenario.add_creature(P0, "Attacks first", 2, 2).id();
    let second = scenario.add_creature(P0, "Attacks second", 2, 2).id();
    let assault = add_real(&mut scenario, "Aggravated Assault", Zone::Battlefield);
    add_mountains(&mut scenario, 5);
    let mut runner = scenario.build();
    runner.activate(assault, 0).resolve();
    assert_eq!(combat_ready(&runner, P0), attack([first, second]));

    drive(&mut runner, &[first], settled_in(Phase::DeclareAttackers));
    assert_eq!(
        combat_ready(&runner, P0),
        attack([second]),
        "in the added combat phase, after its attack"
    );
    drive(&mut runner, &[], settled_in(Phase::PostCombatMain));
    assert!(
        runner.state().extra_phases.is_empty(),
        "nothing else is scheduled: only the turn's own combat phase is left"
    );
    assert_eq!(
        combat_ready(&runner, P0),
        attack([second]),
        "in the added main phase"
    );

    drive(&mut runner, &[], settled_in(Phase::BeginCombat));
    drive(&mut runner, &[second], settled_in(Phase::DeclareAttackers));
    assert_eq!(
        combat_ready(&runner, P0),
        block([]),
        "after the turn's own attack"
    );
}

/// Sphinx of the Second Sun adds a beginning phase after the second main phase.
#[test]
fn a_beginning_phase_added_after_the_second_main_phase_brings_no_attack() {
    let mut scenario = main_phase();
    let sphinx = add_real(&mut scenario, "Sphinx of the Second Sun", Zone::Battlefield);
    let bear = scenario.add_creature(P0, "Bear", 2, 2).id();
    let mut runner = scenario.build();
    let turn = runner.state().turn_number;
    assert_eq!(runner.state().phase, Phase::PreCombatMain);

    drive(&mut runner, &[], settled_in(Phase::Upkeep));

    assert_eq!(
        (runner.state().turn_number, runner.state().active_player),
        (turn, P0),
        "the added upkeep step is in the same turn"
    );
    assert_eq!(combat_ready(&runner, P0), block([sphinx, bear]));

    drive(&mut runner, &[], |state| {
        state.turn_number > turn && state.active_player == P0 && settled_in(Phase::Upkeep)(state)
    });
    assert_eq!(
        combat_ready(&runner, P0),
        attack([sphinx, bear]),
        "in the upkeep step that begins a turn"
    );
}

#[test]
fn a_phased_out_creature_can_neither_attack_nor_block() {
    let mut scenario = main_phase();
    let gone = scenario.add_creature(P0, "Phased out", 2, 2).id();
    let here = scenario.add_creature(P0, "Phased in", 2, 2).id();
    let mut runner = scenario.build();
    phase_out_object(
        runner.state_mut(),
        gone,
        PhaseOutCause::Directly,
        &mut Vec::new(),
    );

    assert_eq!(combat_ready(&runner, P0), attack([here]));
    drive(&mut runner, &[], settled_in(Phase::PostCombatMain));
    assert_eq!(combat_ready(&runner, P0), block([here]));
}

/// The side attacks as one, but each player is shown their own creatures.
#[test]
fn a_teammate_of_the_active_player_attacks_with_their_own_creatures() {
    let mut scenario = GameScenario::new_with_format(FormatConfig::two_headed_giant(), 4, 42);
    scenario.at_phase(Phase::PreCombatMain);
    let creatures =
        [0, 1, 2, 3].map(|seat| scenario.add_creature(PlayerId(seat), "Bear", 2, 2).id());
    let runner = scenario.build();

    let views = [0, 1, 2, 3].map(|seat| combat_ready(&runner, PlayerId(seat)));

    assert_eq!(
        views,
        [
            attack([creatures[0]]),
            attack([creatures[1]]),
            block([creatures[2]]),
            block([creatures[3]]),
        ]
    );
}

#[test]
fn a_spectator_is_told_nothing() {
    let mut scenario = main_phase();
    let ready = scenario.add_creature(P0, "Ready", 2, 2).id();
    let runner = scenario.build();

    assert_eq!(combat_ready(&runner, P0), attack([ready]));
    assert_eq!(combat_ready(&runner, SPECTATOR), None);
    assert_eq!(derive_views(runner.state(), None).combat_ready, None);
}

#[test]
fn it_is_absent_before_the_first_turn_and_after_the_game() {
    let mut scenario = GameScenario::new();
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Filler"; 12]);
    }
    let mut state = scenario.build().state().clone();
    start_game_with_starting_player(&mut state, P0);
    assert!(matches!(
        state.waiting_for,
        WaitingFor::MulliganDecision { .. }
    ));
    assert_eq!(delivered(&state, P0).combat_ready, None);

    while let WaitingFor::MulliganDecision { pending, .. } = &state.waiting_for {
        let player = pending[0].player;
        apply(
            &mut state,
            player,
            GameAction::MulliganDecision {
                choice: MulliganChoice::Keep,
            },
        )
        .expect("the hand is kept");
    }
    assert_eq!(delivered(&state, P0).combat_ready, attack([]));
    assert_eq!(delivered(&state, P1).combat_ready, block([]));

    apply(&mut state, P1, GameAction::Concede { player_id: P1 }).expect("a player may concede");
    assert!(matches!(state.waiting_for, WaitingFor::GameOver { .. }));
    assert_eq!(delivered(&state, P0).combat_ready, None);
}

#[test]
fn it_goes_over_the_wire_as_the_app_reads_it() {
    let mut scenario = main_phase();
    let ready = scenario.add_creature(P0, "Ready", 2, 2).id();
    let runner = scenario.build();

    let views = delivered(runner.state(), P0);
    let wire = serde_json::to_value(&views).expect("the views serialize");
    assert_eq!(
        wire["combat_ready"],
        json!({ "role": "Attack", "creatures": [ready.0] })
    );
    let read: DerivedViews = serde_json::from_value(wire).expect("the views deserialize");
    assert_eq!(read.combat_ready, views.combat_ready);

    let spectator =
        serde_json::to_value(delivered(runner.state(), SPECTATOR)).expect("the views serialize");
    assert_eq!(spectator.get("combat_ready"), None);
}
