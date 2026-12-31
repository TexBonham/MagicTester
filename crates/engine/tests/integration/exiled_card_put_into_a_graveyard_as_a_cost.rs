//! Costs that move a card out of exile: "Put a creature card exiled with Shelob into its owner's
//! graveyard" and "Put a card an opponent owns from exile into that player's graveyard". Such an
//! ability couldn't be used at all. Primordial Mist exiles a face-down permanent face up instead.

use engine::ai_support::legal_actions;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{
    activate, activate_until, can_cast, cast, pass_until, power_toughness, settle, zone, Answers,
};

const SHELOB: &str = "Whenever a nontoken creature an opponent controls dies, exile it.\n{2}{B}, Put a creature card exiled with Shelob into its owner's graveyard: Put two +1/+1 counters on Shelob. Draw a card.\n{X}{1}{B}: Put target creature card with mana value X exiled with Shelob onto the battlefield tapped under your control.";
const VOID_ATTENDANT: &str = "Devoid (This card has no color.)\n{1}{G}, Put a card an opponent owns from exile into that player's graveyard: Create a 1/1 colorless Eldrazi Scion creature token. It has \"Sacrifice this token: Add {C}.\"";
const PROCESSOR_ASSAULT: &str = "Devoid (This card has no color.)\nAs an additional cost to cast this spell, put a card an opponent owns from exile into that player's graveyard.\nProcessor Assault deals 5 damage to target creature.";
const VOID_MAW: &str = "Trample\nIf another creature would die, exile it instead.\nPut a card exiled with this creature into its owner's graveyard: This creature gets +2/+2 until end of turn.";
const PRIMORDIAL_MIST: &str = "At the beginning of your end step, you may manifest the top card of your library. (Put it onto the battlefield face down as a 2/2 creature. Turn it face up any time for its mana cost if it's a creature card.)\nExile a face-down permanent you control face up: You may play that card this turn. (You still pay its costs. Timing rules still apply.)";
const MURDER: &str = "Destroy target creature.";

fn table(land: ManaColor) -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for _ in 0..8 {
        scenario.add_basic_land(P0, land);
    }
    scenario.with_library_top(P0, &["First Card", "Second Card"]);
    scenario
}

fn murder(scenario: &mut GameScenario) -> ObjectId {
    scenario
        .add_spell_to_hand(P0, "Murder", true)
        .with_mana_cost(ManaCost::Cost {
            shards: vec![ManaCostShard::Black],
            generic: 0,
        })
        .from_oracle_text(MURDER)
        .id()
}

fn offered(runner: &GameRunner, source: ObjectId, index: usize) -> bool {
    legal_actions(runner.state()).iter().any(|action| {
        matches!(
            action,
            GameAction::ActivateAbility {
                source_id,
                ability_index,
                ..
            } if *source_id == source && *ability_index == index
        )
    })
}

fn hand(runner: &GameRunner) -> usize {
    runner.state().players[P0.0 as usize].hand.len()
}

#[test]
fn shelob_puts_a_card_it_exiled_into_the_graveyard() {
    let mut scenario = table(ManaColor::Black);
    let shelob = scenario
        .add_creature_from_oracle(P0, "Shelob, Dread Weaver", 3, 3, SHELOB)
        .id();
    let giant = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let other = scenario
        .add_creature_to_exile(P1, "Grizzly Bears", 2, 2)
        .id();
    let murder = murder(&mut scenario);
    let mut runner = scenario.build();
    assert!(
        !offered(&runner, shelob, 0),
        "a card that something else exiled doesn't pay"
    );
    cast(&mut runner, murder, &mut Answers::targeting(&[giant]));
    assert_eq!(zone(&runner, giant), Zone::Exile, "Shelob's first ability");
    assert!(offered(&runner, shelob, 0));

    let before = hand(&runner);
    let mut answers = Answers::picking(&[giant]);
    activate(&mut runner, shelob, 0, &mut answers);
    assert_eq!(zone(&runner, giant), Zone::Graveyard);
    assert_eq!(zone(&runner, other), Zone::Exile);
    assert_eq!(power_toughness(&runner, shelob), (5, 5));
    assert_eq!(hand(&runner), before + 1);
    assert!(!offered(&runner, shelob, 0), "nothing is left to pay with");
}

#[test]
fn void_attendant_needs_a_card_that_an_opponent_owns() {
    let attendant_beside = |theirs: &[&str]| {
        let mut scenario = table(ManaColor::Green);
        let attendant = scenario
            .add_creature_from_oracle(P0, "Void Attendant", 2, 3, VOID_ATTENDANT)
            .id();
        scenario.add_creature_to_exile(P0, "Runeclaw Bear", 2, 2);
        let theirs: Vec<ObjectId> = theirs
            .iter()
            .map(|name| scenario.add_creature_to_exile(P1, name, 2, 2).id())
            .collect();
        (scenario.build(), attendant, theirs)
    };
    let (runner, attendant, _) = attendant_beside(&[]);
    assert!(!offered(&runner, attendant, 0), "the only card is mine");

    let (mut runner, attendant, theirs) = attendant_beside(&["Hill Giant", "Grizzly Bears"]);
    let mut answers = Answers::picking(&theirs[..1]);
    activate_until(&mut runner, attendant, 0, "PayCost", &mut answers);
    let WaitingFor::PayCost { choices, .. } = &runner.state().waiting_for else {
        unreachable!("the prompt was awaited");
    };
    assert_eq!(choices, &theirs);
    settle(&mut runner, &mut answers);
    assert_eq!(zone(&runner, theirs[0]), Zone::Graveyard);
    assert!(runner.state().players[P1.0 as usize]
        .graveyard
        .contains(&theirs[0]));
    assert_eq!(zone(&runner, theirs[1]), Zone::Exile);
    let state = runner.state();
    assert!(state
        .battlefield
        .iter()
        .any(|id| state.objects[id].name.contains("Eldrazi Scion")));
}

#[test]
fn processor_assault_pays_with_an_exiled_card_while_it_is_cast() {
    for exiled in [false, true] {
        let mut scenario = table(ManaColor::Red);
        let giant = scenario.add_creature(P1, "Craw Wurm", 6, 4).id();
        let card = exiled.then(|| scenario.add_creature_to_exile(P1, "Hill Giant", 3, 3).id());
        let assault = scenario
            .add_spell_to_hand(P0, "Processor Assault", false)
            .with_mana_cost(ManaCost::Cost {
                shards: vec![ManaCostShard::Red],
                generic: 1,
            })
            .from_oracle_text_with_keywords(&["Devoid"], PROCESSOR_ASSAULT)
            .id();
        let mut runner = scenario.build();
        assert_eq!(can_cast(&runner, assault), exiled);
        let Some(card) = card else { continue };
        let mut answers = Answers::targeting(&[giant]);
        answers.picks = vec![card];
        cast(&mut runner, assault, &mut answers);
        assert_eq!(zone(&runner, card), Zone::Graveyard);
        assert_eq!(zone(&runner, giant), Zone::Graveyard);
    }
}

#[test]
fn void_maw_puts_back_what_it_exiled_instead_of_dying() {
    let mut scenario = table(ManaColor::Black);
    let maw = scenario
        .add_creature_from_oracle(P0, "Void Maw", 4, 5, VOID_MAW)
        .id();
    let giant = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let murder = murder(&mut scenario);
    let mut runner = scenario.build();
    assert!(!offered(&runner, maw, 0));
    cast(&mut runner, murder, &mut Answers::targeting(&[giant]));
    assert_eq!(zone(&runner, giant), Zone::Exile);
    activate(&mut runner, maw, 0, &mut Answers::picking(&[giant]));
    assert_eq!(zone(&runner, giant), Zone::Graveyard);
    assert_eq!(power_toughness(&runner, maw), (6, 7));
}

/// The manifested card is exiled face up, and it may be played that turn for its cost.
#[test]
fn primordial_mist_lets_you_play_the_card_it_exiled() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PostCombatMain);
    for _ in 0..4 {
        scenario.add_basic_land(P0, ManaColor::Red);
    }
    scenario.add_creature_from_oracle(P0, "Primordial Mist", 0, 1, PRIMORDIAL_MIST);
    let shock = scenario
        .add_spell_to_library_top(P0, "Shock", true)
        .with_mana_cost(ManaCost::Cost {
            shards: vec![ManaCostShard::Red],
            generic: 0,
        })
        .from_oracle_text("Shock deals 2 damage to any target.")
        .id();
    let bear = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
    let mut runner = scenario.build();
    let mist = *runner
        .state()
        .battlefield
        .iter()
        .find(|id| runner.state().objects[*id].name == "Primordial Mist")
        .unwrap();
    pass_until(&mut runner, Phase::End, &mut Answers::yes());
    settle(&mut runner, &mut Answers::yes());
    assert_eq!(zone(&runner, shock), Zone::Battlefield, "manifested");
    assert!(runner.state().objects[&shock].face_down);

    activate(&mut runner, mist, 0, &mut Answers::picking(&[shock]));
    assert_eq!(zone(&runner, shock), Zone::Exile);
    assert!(!runner.state().objects[&shock].face_down);
    assert!(can_cast(&runner, shock));
    cast(&mut runner, shock, &mut Answers::targeting(&[bear]));
    assert_eq!(zone(&runner, bear), Zone::Graveyard);
}
