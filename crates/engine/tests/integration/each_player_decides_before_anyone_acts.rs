//! CR 101.4: "Each player may discard their hand and draw seven cards." The players decide and
//! announce in turn order, and only when the last one has answered do the ones who said yes do it
//! (the rulings of Ruin Grinder, Step Between Worlds and Fandaniel).

use engine::game::derived_views::derive_filtered_views;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::visibility::filter_state_for_viewer;
use engine::types::actions::GameAction;
use engine::types::game_state::{AutoMayChoice, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const P2: PlayerId = PlayerId(2);
const MURDER: &str = "Destroy target creature.";
const RUIN_GRINDER: &str = "Menace\nWhen this creature dies, each player may discard their hand and draw seven cards.\nMountaincycling {2} ({2}, Discard this card: Search your library for a Mountain card, reveal it, put it into your hand, then shuffle.)";
const KWAIN: &str =
    "{T}: Each player may draw a card, then each player who drew a card this way gains 1 life.";
const STEP_BETWEEN_WORLDS: &str = "Each player may shuffle their hand and graveyard into their library. Each player who does draws seven cards. Exile Step Between Worlds.";
const FANDANIEL: &str = "Whenever you cast an instant or sorcery spell, surveil 1.\nAt the beginning of your end step, each opponent may sacrifice a nontoken creature of their choice. Each opponent who doesn't loses 2 life for each instant and sorcery card in your graveyard.";
const LIBRARY_OF_LENG: &str = "You have no maximum hand size.\nIf an effect causes you to discard a card, discard it, but you may put it on top of your library instead of into your graveyard.";
const BLOOD_ARTIST: &str =
    "Whenever this creature or another creature dies, target player loses 1 life and you gain 1 life.";

/// Three players with two cards in hand and ten in the library each.
fn table() -> GameScenario {
    let mut scenario = GameScenario::new_n_player(3, 7);
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1, P2] {
        scenario
            .with_cards_in_hand(player, &["Held", "Held"])
            .with_library_top(player, &["Deck"; 10]);
    }
    scenario
}

/// Passes priority until somebody is asked something; `None` when the stack is empty.
fn next_question(runner: &mut GameRunner) -> Option<WaitingFor> {
    for _ in 0..40 {
        match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return None,
            WaitingFor::Priority { .. } => runner.act(GameAction::PassPriority).unwrap(),
            other => return Some(other),
        };
    }
    panic!("the stack never emptied");
}

fn answer(runner: &mut GameRunner, asked: PlayerId, accept: bool) {
    match next_question(runner) {
        Some(WaitingFor::OptionalEffectChoice { player, .. }) => assert_eq!(player, asked),
        other => panic!("{asked:?} is asked whether to do it: {other:?}"),
    }
    runner
        .act(GameAction::DecideOptionalEffect { accept })
        .unwrap();
}

/// What the page tells `viewer` about the players asked before.
fn answers_so_far(runner: &mut GameRunner, viewer: PlayerId) -> Vec<(PlayerId, bool)> {
    assert!(next_question(runner).is_some());
    let state = runner.state();
    let filtered = filter_state_for_viewer(state, viewer);
    derive_filtered_views(state, &filtered, Some(viewer))
        .choice_presentation
        .expect("a question")
        .prior_answers
        .into_iter()
        .map(|answer| (answer.player, answer.choice == AutoMayChoice::Accept))
        .collect()
}

/// Hand and graveyard of each player.
fn cards(runner: &GameRunner) -> [(usize, usize); 3] {
    [0, 1, 2].map(|seat| {
        let player = &runner.state().players[seat];
        (player.hand.len(), player.graveyard.len())
    })
}

fn murder(scenario: &mut GameScenario) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, "Murder", true, MURDER)
        .id()
}

#[test]
fn no_hand_is_discarded_before_the_last_answer() {
    let mut scenario = table();
    let grinder = scenario
        .add_creature_from_oracle(P0, "Ruin Grinder", 7, 4, RUIN_GRINDER)
        .id();
    let kill = murder(&mut scenario);
    let mut runner = scenario.build();
    runner.cast(kill).target_object(grinder).commit();

    assert_eq!(answers_so_far(&mut runner, P0), []);
    answer(&mut runner, P0, true);
    let undecided = [(2, 2), (2, 0), (2, 0)];
    assert_eq!(cards(&runner), undecided, "P1 decides before P0 discards");
    assert_eq!(answers_so_far(&mut runner, P1), [(P0, true)]);
    answer(&mut runner, P1, false);
    assert_eq!(cards(&runner), undecided, "P2 decides before P0 discards");
    assert_eq!(
        answers_so_far(&mut runner, P2),
        [(P0, true), (P1, false)],
        "later players know who discards"
    );
    answer(&mut runner, P2, true);
    assert!(next_question(&mut runner).is_none());
    assert_eq!(cards(&runner), [(7, 4), (2, 0), (7, 2)]);
}

#[test]
fn a_question_while_discarding_does_not_ask_the_others_again() {
    let mut scenario = table();
    scenario.add_artifact_from_oracle(P0, "Library of Leng", LIBRARY_OF_LENG);
    let grinder = scenario
        .add_creature_from_oracle(P0, "Ruin Grinder", 7, 4, RUIN_GRINDER)
        .id();
    let kill = murder(&mut scenario);
    let mut runner = scenario.build();
    runner.cast(kill).target_object(grinder).commit();

    answer(&mut runner, P0, true);
    answer(&mut runner, P1, false);
    answer(&mut runner, P2, true);
    // P0 puts both cards on top of the library instead, then draws them again.
    let mut redirected = 0;
    while let Some(question) = next_question(&mut runner) {
        assert!(
            matches!(question, WaitingFor::ReplacementChoice { player, .. } if player == P0),
            "nobody decides twice: {question:?}"
        );
        runner
            .act(GameAction::ChooseReplacement { index: 0 })
            .unwrap();
        redirected += 1;
    }
    assert_eq!(redirected, 2);
    assert_eq!(cards(&runner), [(7, 2), (2, 0), (7, 2)]);
}

#[test]
fn only_who_drew_gains_life() {
    let mut scenario = table();
    let kwain = scenario
        .add_creature_from_oracle(P0, "Kwain, Itinerant Meddler", 1, 3, KWAIN)
        .id();
    let mut runner = scenario.build();
    runner
        .act(GameAction::ActivateAbility {
            source_id: kwain,
            ability_index: 0,
            payment_mode: Default::default(),
        })
        .unwrap();

    answer(&mut runner, P0, true);
    assert_eq!(cards(&runner)[0].0, 2, "P1 is asked before P0 draws");
    answer(&mut runner, P1, false);
    answer(&mut runner, P2, true);
    assert!(next_question(&mut runner).is_none());
    assert_eq!(cards(&runner).map(|(hand, _)| hand), [3, 2, 3]);
    assert_eq!([P0, P1, P2].map(|p| runner.life(p)), [21, 20, 21]);
}

#[test]
fn who_does_draws_seven_and_the_spell_is_exiled() {
    let mut scenario = table();
    for player in [P0, P1, P2] {
        scenario.with_graveyard(player, &["Spent"]);
    }
    let step = scenario
        .add_spell_to_hand_from_oracle(P0, "Step Between Worlds", false, STEP_BETWEEN_WORLDS)
        .id();
    let mut runner = scenario.build();
    runner.cast(step).commit();

    answer(&mut runner, P0, false);
    answer(&mut runner, P1, true);
    assert_eq!(
        cards(&runner)[1],
        (2, 1),
        "P2 decides before P1's cards are shuffled away"
    );
    answer(&mut runner, P2, true);
    assert!(next_question(&mut runner).is_none());
    assert_eq!(cards(&runner), [(2, 1), (7, 0), (7, 0)]);
    assert_eq!(runner.state().players[1].library.len(), 10 + 3 - 7);
    assert_eq!(runner.state().objects[&step].zone, Zone::Exile);
}

/// Fandaniel at P0's end step with one sorcery in the graveyard; P1 and P2 have two creatures
/// each, and a Blood Artist of P1 counts what dies.
fn fandaniel() -> (GameRunner, [ObjectId; 2], [ObjectId; 2]) {
    let mut scenario = table();
    scenario.at_phase(Phase::PostCombatMain);
    scenario.add_creature_from_oracle(P0, "Fandaniel, Telophoroi Ascian", 4, 5, FANDANIEL);
    scenario.add_spell_to_graveyard(P0, "Divination", false);
    let artist = scenario
        .add_creature_from_oracle(P1, "Blood Artist", 0, 1, BLOOD_ARTIST)
        .id();
    let mine = [artist, scenario.add_creature(P1, "Bear", 2, 2).id()];
    let theirs = ["Elk", "Ox"].map(|name| scenario.add_creature(P2, name, 3, 3).id());
    let mut runner = scenario.build();
    runner.advance_to_phase(Phase::End);
    (runner, mine, theirs)
}

fn sacrifice(runner: &mut GameRunner, asked: PlayerId, creature: ObjectId) {
    match next_question(runner) {
        Some(WaitingFor::EffectZoneChoice { player, cards, .. }) => {
            assert_eq!((player, cards.len()), (asked, 2));
        }
        other => panic!("{asked:?} chooses the creature: {other:?}"),
    }
    runner
        .act(GameAction::SelectCards {
            cards: vec![creature],
        })
        .unwrap();
}

#[test]
fn the_creatures_given_up_die_together() {
    let (mut runner, mine, theirs) = fandaniel();
    answer(&mut runner, P1, true);
    answer(&mut runner, P2, true);
    sacrifice(&mut runner, P1, mine[0]);
    assert_eq!(
        runner.state().objects[&mine[0]].zone,
        Zone::Battlefield,
        "P2 chooses before P1's creature dies"
    );
    sacrifice(&mut runner, P2, theirs[1]);
    for creature in [mine[0], theirs[1]] {
        assert_eq!(runner.state().objects[&creature].zone, Zone::Graveyard);
    }
    let triggers = match next_question(&mut runner) {
        Some(WaitingFor::OrderTriggers { triggers, .. }) => triggers.len(),
        Some(WaitingFor::TriggerTargetSelection { .. }) => 1 + runner.state().stack.len(),
        other => panic!("the Blood Artist saw both deaths: {other:?}"),
    };
    assert_eq!(triggers, 2, "both creatures died at the same time");
    assert_eq!([P1, P2].map(|p| runner.life(p)), [20, 20]);
}

#[test]
fn who_keeps_the_creatures_loses_life() {
    let (mut runner, mine, theirs) = fandaniel();
    answer(&mut runner, P1, false);
    assert_eq!(runner.life(P1), 20, "P2 decides before P1 loses life");
    answer(&mut runner, P2, false);
    assert!(next_question(&mut runner).is_none());
    assert_eq!([P0, P1, P2].map(|p| runner.life(p)), [20, 18, 18]);
    for creature in mine.into_iter().chain(theirs) {
        assert_eq!(runner.state().objects[&creature].zone, Zone::Battlefield);
    }
}

#[test]
fn one_gives_up_a_creature_and_the_other_loses_life() {
    let (mut runner, mine, theirs) = fandaniel();
    answer(&mut runner, P1, false);
    answer(&mut runner, P2, true);
    sacrifice(&mut runner, P2, theirs[0]);
    assert_eq!(runner.state().objects[&theirs[0]].zone, Zone::Graveyard);
    assert_eq!([P1, P2].map(|p| runner.life(p)), [18, 20]);
    assert_eq!(runner.state().objects[&mine[0]].zone, Zone::Battlefield);
}
