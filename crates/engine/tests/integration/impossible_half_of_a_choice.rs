//! CR 608.2d: "You may discard a card or sacrifice a land". A half that can't be done isn't
//! offered ("You can't choose to discard a card if you have no cards in hand", Highway Robbery's
//! ruling), a single half that is left is done without a question, and with none left the "may"
//! isn't asked. The same for fabricate ("If you can't put a +1/+1 counter on the creature for any
//! reason as fabricate resolves [...] you just create a Servo token").

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const HIGHWAY_ROBBERY: &str =
    "You may discard a card or sacrifice a land. If you do, draw two cards.";
const VISION_OF_LOVE: &str =
    "You may sacrifice an artifact or discard a card. If you do, draw two cards.";
const APPRENTICE: &str = "Fabricate 1 (When this creature enters, put a +1/+1 counter on it or create a 1/1 colorless Servo artifact creature token.)\nWhenever another creature or artifact you control is put into a graveyard from the battlefield, each opponent loses 1 life.";
const SOLEMNITY: &str = "Players can't get counters.\nCounters can't be put on artifacts, creatures, enchantments, or lands.";
const CHANGELING_HERO: &str = "Champion a creature (When this enters, sacrifice it unless you exile another creature you control. When this leaves the battlefield, that card returns to the battlefield.)\nLifelink";

/// Resolves what is on the stack; answers yes to every "may" and takes the first card or
/// permanent asked for. Returns the questions in order.
fn questions(runner: &mut GameRunner) -> Vec<String> {
    let mut asked = Vec::new();
    for _ in 0..30 {
        match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } => {
                if runner.state().stack.is_empty() {
                    return asked;
                }
                runner.act(GameAction::PassPriority).unwrap();
            }
            WaitingFor::OptionalEffectChoice { player: P0, .. } => {
                asked.push("may".to_string());
                runner
                    .act(GameAction::DecideOptionalEffect { accept: true })
                    .unwrap();
            }
            WaitingFor::ChooseOneOfBranch { branches, .. } => {
                asked.push(format!("one of {}", branches.len()));
                runner.act(GameAction::ChooseBranch { index: 0 }).unwrap();
            }
            WaitingFor::EffectZoneChoice { cards, .. }
            | WaitingFor::DiscardChoice { cards, .. } => {
                asked.push(format!("pick from {}", cards.len()));
                runner
                    .act(GameAction::SelectCards {
                        cards: vec![cards[0]],
                    })
                    .unwrap();
            }
            other => panic!("unexpected question {other:?}"),
        }
    }
    panic!("the stack never emptied");
}

/// P0 casts the sorcery with `cards` other cards in hand, `lands` lands and `artifacts` artifacts.
/// Returns the questions, and the cards, lands and artifacts P0 has afterwards.
fn cast(
    name: &str,
    text: &str,
    [cards, lands, artifacts]: [usize; 3],
) -> (Vec<String>, [usize; 3]) {
    let mut scenario = GameScenario::new();
    scenario
        .at_phase(Phase::PreCombatMain)
        .with_library_top(P0, &["Drawn A", "Drawn B", "Drawn C"])
        .with_library_top(P1, &["Island"]);
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, name, false, text)
        .id();
    for _ in 0..cards {
        scenario.add_card_to_hand(P0, "Held");
    }
    let lands: Vec<ObjectId> = (0..lands)
        .map(|_| scenario.add_land(P0, "Desert").id())
        .collect();
    let artifacts: Vec<ObjectId> = (0..artifacts)
        .map(|_| {
            scenario
                .add_artifact_from_oracle(P0, "Trinket", "Indestructible")
                .id()
        })
        .collect();
    let mut runner = scenario.build();
    runner.cast(spell).commit();
    let asked = questions(&mut runner);
    let on_battlefield = |ids: &[ObjectId]| {
        ids.iter()
            .filter(|id| runner.state().objects[id].zone == Zone::Battlefield)
            .count()
    };
    let left = [
        runner.state().players[0].hand.len(),
        on_battlefield(&lands),
        on_battlefield(&artifacts),
    ];
    (asked, left)
}

#[test]
fn only_the_half_that_can_be_done_is_taken() {
    // No card in hand: a land goes, and two cards are drawn.
    let (asked, left) = cast("Highway Robbery", HIGHWAY_ROBBERY, [0, 2, 0]);
    assert_eq!(asked, ["may", "pick from 2"]);
    assert_eq!(left, [2, 1, 0]);
    // No artifact: a card goes.
    let (asked, left) = cast("Vision of Love", VISION_OF_LOVE, [2, 1, 0]);
    assert_eq!(asked, ["may", "pick from 2"]);
    assert_eq!(left, [3, 1, 0]);
}

#[test]
fn with_neither_half_possible_nothing_is_offered_or_drawn() {
    let (asked, left) = cast("Highway Robbery", HIGHWAY_ROBBERY, [0, 0, 1]);
    assert_eq!(asked, Vec::<String>::new());
    assert_eq!(left, [0, 0, 1]);
}

#[test]
fn with_both_halves_possible_the_player_chooses() {
    let (asked, left) = cast("Highway Robbery", HIGHWAY_ROBBERY, [2, 2, 0]);
    assert_eq!(asked, ["may", "one of 2", "pick from 2"]);
    assert_eq!(left, [3, 2, 0], "the first half is the discard");
}

fn servos(runner: &GameRunner) -> usize {
    runner
        .state()
        .objects
        .values()
        .filter(|o| o.zone == Zone::Battlefield && o.name == "Servo" && o.controller == P0)
        .count()
}

#[test]
fn a_creature_that_is_gone_fabricates_a_servo_without_a_question() {
    for dies in [true, false] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let apprentice = scenario
            .add_creature_to_hand_from_oracle(P0, "Marionette Apprentice", 1, 2, APPRENTICE)
            .id();
        let bolt = scenario.add_bolt_to_hand(P0);
        let mut runner = scenario.build();
        runner.cast(apprentice).commit();
        runner.pass_both_players();
        assert_eq!(runner.state().stack.len(), 1, "fabricate is on the stack");
        if dies {
            runner.cast(bolt).target_objects(&[apprentice]).commit();
            runner.pass_both_players();
            assert_eq!(runner.state().objects[&apprentice].zone, Zone::Graveyard);
        }
        let asked = questions(&mut runner);
        if dies {
            assert_eq!(asked, Vec::<String>::new());
            assert_eq!(servos(&runner), 1);
        } else {
            assert_eq!(asked, ["one of 2"]);
            assert_eq!(servos(&runner), 0);
            assert_eq!(
                runner.state().objects[&apprentice]
                    .counters(Reader::Outside)
                    .get(&CounterType::Plus1Plus1),
                Some(&1)
            );
        }
    }
}

#[test]
fn a_creature_that_cannot_get_counters_fabricates_a_servo() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_enchantment_from_oracle(P1, "Solemnity", SOLEMNITY);
    let apprentice = scenario
        .add_creature_to_hand_from_oracle(P0, "Marionette Apprentice", 1, 2, APPRENTICE)
        .id();
    let mut runner = scenario.build();
    runner.cast(apprentice).commit();
    assert_eq!(questions(&mut runner), Vec::<String>::new());
    assert_eq!(servos(&runner), 1);
}

/// Champion's "sacrifice it unless you exile another creature" is no choice between two equal
/// halves: without another creature it is sacrificed, and when it has left already nobody has to
/// exile a creature for it.
#[test]
fn champion_without_its_creature_exiles_nothing() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let hero = scenario
        .add_creature_to_hand_from_oracle(P0, "Changeling Hero", 4, 4, CHANGELING_HERO)
        .id();
    let mut runner = scenario.build();
    runner.cast(hero).commit();
    questions(&mut runner);
    assert_eq!(runner.state().objects[&hero].zone, Zone::Graveyard);

    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let bear = scenario.add_creature(P0, "Bear", 2, 2).id();
    let hero = scenario
        .add_creature_to_hand_from_oracle(P0, "Changeling Hero", 4, 3, CHANGELING_HERO)
        .id();
    let bolt = scenario.add_bolt_to_hand(P0);
    let mut runner = scenario.build();
    runner.cast(hero).commit();
    runner.pass_both_players();
    runner.cast(bolt).target_objects(&[hero]).commit();
    runner.pass_both_players();
    assert_eq!(runner.state().objects[&hero].zone, Zone::Graveyard);
    for _ in 0..8 {
        match runner.state().waiting_for.clone() {
            WaitingFor::ChooseOneOfBranch { branches, .. } => {
                assert_eq!(branches.len(), 2, "not exiling is still possible");
                runner.act(GameAction::ChooseBranch { index: 1 }).unwrap();
            }
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => break,
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            other => panic!("unexpected question {other:?}"),
        }
    }
    assert_eq!(runner.state().objects[&bear].zone, Zone::Battlefield);
}
