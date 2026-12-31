//! CR 603.4 + CR 603.6a: "When this land enters untapped" is the trigger event, no "if" behind
//! it: it is judged as the permanent enters and never again. Tapping the land for mana in
//! response takes nothing away (Mystic Sanctuary, Federation Outpost, Charismatic Conqueror).

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost};
use engine::types::phase::Phase;
use engine::types::zones::Zone;
use engine::types::PlayerId;

const MYSTIC_SANCTUARY: &str = "({T}: Add {U}.)\nThis land enters tapped unless you control three or more other Islands.\nWhen this land enters untapped, you may put target instant or sorcery card from your graveyard on top of your library.";
const FEDERATION_OUTPOST: &str = "This land enters tapped unless you control two or more other lands.\nWhen this land enters untapped, choose one —\n• You gain 2 life.\n• Surveil 1.\n{T}: Add {W}.";
const CHARISMATIC_CONQUEROR: &str = "Vigilance\nWhenever an artifact or creature an opponent controls enters untapped, they may tap that permanent. If they don't, you create a 1/1 white Vampire creature token with lifelink.";
const GITAXIAN_ANATOMIST: &str = "When this creature enters, you may tap it. If you do, proliferate. (Choose any number of permanents and/or players, then give each another counter of each kind already there.)";
const PRESSURE_POINT: &str = "Tap target creature.\nDraw a card.";

fn board() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Library Card"; 4]);
    }
    scenario
}

fn instant(scenario: &mut GameScenario, name: &str, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, name, true, text)
        .with_mana_cost(ManaCost::generic(0))
        .id()
}

fn play_land(runner: &mut GameRunner, land: ObjectId) {
    let card_id = runner.state().objects[&land].card_id;
    runner
        .act(GameAction::PlayLand {
            object_id: land,
            card_id,
        })
        .expect("P0 plays the land");
}

fn tap_for_mana(runner: &mut GameRunner, land: ObjectId) {
    let (_, _, by_object) = engine::ai_support::legal_actions_full(runner.state());
    let tap = by_object[&land]
        .iter()
        .find(|action| {
            matches!(
                action,
                GameAction::TapLandForMana { .. } | GameAction::ActivateAbility { .. }
            )
        })
        .expect("the land can be tapped for mana")
        .clone();
    runner.act(tap).expect("the land makes mana");
    assert!(runner.state().objects[&land].tapped);
}

fn triggers_of(runner: &GameRunner, source: ObjectId) -> usize {
    let stack = &runner.state().stack;
    stack
        .iter()
        .filter(|entry| entry.source_id == source)
        .count()
}

/// Whom the prompt asks "may", if anybody.
fn asked(runner: &GameRunner) -> Option<PlayerId> {
    match runner.state().waiting_for {
        WaitingFor::OptionalEffectChoice { player, .. } => Some(player),
        _ => None,
    }
}

fn answer(runner: &mut GameRunner, accept: bool) {
    runner
        .act(GameAction::DecideOptionalEffect { accept })
        .expect("the offer is answered");
    runner.advance_until_stack_empty();
}

/// P0 plays Mystic Sanctuary beside `islands` Islands with an instant in the graveyard.
fn sanctuary(islands: usize) -> (GameRunner, ObjectId, ObjectId) {
    let mut scenario = board();
    for _ in 0..islands {
        scenario.add_basic_land(P0, ManaColor::Blue);
    }
    let instant = scenario
        .add_spell_to_graveyard(P0, "Opt", true)
        .from_oracle_text("Scry 1.\nDraw a card.")
        .id();
    let land = scenario
        .add_land_to_hand(P0, "Mystic Sanctuary")
        .with_subtypes(vec!["Island"])
        .from_oracle_text(MYSTIC_SANCTUARY)
        .id();
    let mut runner = scenario.build();
    play_land(&mut runner, land);
    if matches!(
        runner.state().waiting_for,
        WaitingFor::TriggerTargetSelection { .. }
    ) {
        runner
            .act(GameAction::ChooseTarget {
                target: Some(TargetRef::Object(instant)),
            })
            .expect("the instant is a legal target");
    }
    (runner, land, instant)
}

#[test]
fn mystic_sanctuary_tapped_for_mana_in_response_still_works() {
    let (mut runner, land, instant) = sanctuary(3);
    assert!(!runner.state().objects[&land].tapped);
    assert_eq!(triggers_of(&runner, land), 1);

    tap_for_mana(&mut runner, land);

    runner.advance_until_stack_empty();
    assert_eq!(asked(&runner), Some(P0));
    answer(&mut runner, true);
    assert_eq!(runner.state().objects[&instant].zone, Zone::Library);
    assert_eq!(runner.state().players[0].library.front(), Some(&instant));
}

#[test]
fn mystic_sanctuary_that_enters_tapped_does_nothing() {
    let (runner, land, instant) = sanctuary(2);
    assert!(runner.state().objects[&land].tapped);
    assert_eq!(triggers_of(&runner, land), 0);
    assert_eq!(runner.state().objects[&instant].zone, Zone::Graveyard);
}

/// P0 casts a creature against P1's Charismatic Conqueror; `tapped` in response or not.
fn against_the_conqueror(tapped: bool) -> (GameRunner, ObjectId) {
    let mut scenario = board();
    scenario.add_creature_from_oracle(P1, "Charismatic Conqueror", 2, 2, CHARISMATIC_CONQUEROR);
    let bears = scenario
        .add_creature_to_hand(P0, "Grizzly Bears", 2, 2)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let pressure_point = instant(&mut scenario, "Pressure Point", PRESSURE_POINT);
    let mut runner = scenario.build();
    runner.cast(bears).commit();
    runner.pass_both_players();
    assert_eq!(runner.state().objects[&bears].zone, Zone::Battlefield);
    assert_eq!(runner.state().stack.len(), 1, "the Conqueror triggered");
    if tapped {
        runner.cast(pressure_point).target_object(bears).commit();
        runner.resolve_top();
        assert!(runner.state().objects[&bears].tapped);
        assert_eq!(runner.state().stack.len(), 1);
    }
    runner.advance_until_stack_empty();
    (runner, bears)
}

fn vampires(runner: &GameRunner) -> usize {
    let state = runner.state();
    state
        .battlefield
        .iter()
        .filter(|id| state.objects[*id].is_token && state.objects[*id].name.as_str() == "Vampire")
        .count()
}

/// Ruling: "If the permanent is tapped as the ability resolves, the opponent can't choose to
/// tap it, so you'll create a Vampire token."
#[test]
fn charismatic_conqueror_makes_a_vampire_for_a_creature_tapped_in_response() {
    let (runner, _) = against_the_conqueror(true);
    assert_eq!(asked(&runner), None, "there is nothing to tap");
    assert_eq!(vampires(&runner), 1);
}

#[test]
fn charismatic_conqueror_asks_the_opponent() {
    for accept in [true, false] {
        let (mut runner, bears) = against_the_conqueror(false);
        assert_eq!(asked(&runner), Some(P0));
        answer(&mut runner, accept);
        assert_eq!(runner.state().objects[&bears].tapped, accept);
        assert_eq!(vampires(&runner), usize::from(!accept));
    }
}

/// The same with modes: the land is tapped for mana after one was chosen.
#[test]
fn federation_outpost_tapped_for_mana_in_response_still_gains_life() {
    let mut scenario = board();
    for _ in 0..2 {
        scenario.add_basic_land(P0, ManaColor::Blue);
    }
    let land = scenario
        .add_land_to_hand(P0, "Federation Outpost")
        .from_oracle_text(FEDERATION_OUTPOST)
        .id();
    let mut runner = scenario.build();
    play_land(&mut runner, land);
    assert!(matches!(
        runner.state().waiting_for,
        WaitingFor::AbilityModeChoice { .. }
    ));
    runner
        .act(GameAction::SelectModes { indices: vec![0] })
        .expect("gain 2 life");
    assert_eq!(triggers_of(&runner, land), 1);
    tap_for_mana(&mut runner, land);
    runner.advance_until_stack_empty();
    assert_eq!(runner.life(P0), 22);
}

/// "You may tap it. If you do": a creature that is tapped already can't be tapped.
#[test]
fn gitaxian_anatomist_tapped_in_response_doesnt_proliferate() {
    for tapped in [true, false] {
        let mut scenario = board();
        let bears = scenario
            .add_creature(P0, "Grizzly Bears", 2, 2)
            .with_plus_counters(1)
            .id();
        let anatomist = scenario
            .add_creature_to_hand_from_oracle(P0, "Gitaxian Anatomist", 2, 5, GITAXIAN_ANATOMIST)
            .with_mana_cost(ManaCost::generic(0))
            .id();
        let pressure_point = instant(&mut scenario, "Pressure Point", PRESSURE_POINT);
        let mut runner = scenario.build();
        runner.cast(anatomist).commit();
        runner.pass_both_players();
        assert_eq!(triggers_of(&runner, anatomist), 1);
        if tapped {
            runner
                .cast(pressure_point)
                .target_object(anatomist)
                .commit();
            runner.resolve_top();
        }
        runner.advance_until_stack_empty();
        assert_eq!(asked(&runner), (!tapped).then_some(P0));
        if !tapped {
            answer(&mut runner, true);
            assert!(matches!(
                runner.state().waiting_for,
                WaitingFor::ProliferateChoice { .. }
            ));
            runner
                .act(GameAction::SelectTargets {
                    targets: vec![TargetRef::Object(bears)],
                })
                .expect("proliferate the Bears");
        }
        let counters = runner.state().objects[&bears]
            .counters(engine::game::object_reads::Reader::Outside)
            .get(&CounterType::Plus1Plus1)
            .copied();
        assert_eq!(counters, Some(if tapped { 1 } else { 2 }));
    }
}
