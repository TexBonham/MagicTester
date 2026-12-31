//! CR 701.20a + CR 701.20e: "Look at the top five cards of your library. You may reveal an artifact
//! card from among them and put it into your hand." Only the looking player sees the five cards;
//! every player sees the ones that are taken, and nobody else learns the rest.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::visibility::filter_state_for_viewer;
use engine::types::actions::GameAction;
use engine::types::events::GameEvent;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const FORGING_THE_ANCHOR: &str = "Look at the top five cards of your library. You may reveal any number of artifact cards from among them and put the revealed cards into your hand. Put the rest on the bottom of your library in a random order.";
const GROWING_RITES: &str = "When Growing Rites of Itlimoc enters, look at the top four cards of your library. You may reveal a creature card from among them and put it into your hand. Put the rest on the bottom of your library in any order.\nAt the beginning of your end step, if you control four or more creatures, transform Growing Rites of Itlimoc.";
const SILHANA_WAYFINDER: &str = "When this creature enters, look at the top four cards of your library. You may reveal a creature or land card from among them and put it on top of your library. Put the rest on the bottom of your library in a random order.";
const GATHER_THE_PACK: &str = "Reveal the top five cards of your library. You may put a creature card from among them into your hand. Put the rest into your graveyard.\nSpell mastery — If there are two or more instant and/or sorcery cards in your graveyard, put up to two creature cards from among the revealed cards into your hand instead of one.";

const HIDDEN: &str = "Hidden Card";

/// The five top cards of P0's library: an artifact creature, two creatures and two instants.
const PILE: [&str; 5] = [
    "Ornithopter",
    "Hill Giant",
    "Grizzly Bears",
    "Shock",
    "Divination",
];

fn library(scenario: &mut GameScenario) -> [ObjectId; 5] {
    let mut pile = PILE;
    pile.reverse();
    scenario.add_card_to_library_top(P0, "Forest");
    let mut ids = pile.map(|name| match name {
        "Ornithopter" => scenario
            .add_creature_to_library_top(P0, name, 0, 2)
            .as_artifact_creature()
            .id(),
        "Shock" | "Divination" => scenario.add_spell_to_library_top(P0, name, true).id(),
        _ => scenario.add_creature_to_library_top(P0, name, 2, 2).id(),
    });
    ids.reverse();
    ids
}

fn seen_by(runner: &GameRunner, viewer: PlayerId, cards: &[ObjectId]) -> Vec<String> {
    let view = filter_state_for_viewer(runner.state(), viewer);
    cards
        .iter()
        .map(|id| view.objects[id].name.clone())
        .collect()
}

fn revealed(events: &[GameEvent]) -> Vec<Vec<String>> {
    events
        .iter()
        .filter_map(|event| match event {
            GameEvent::CardsRevealed { card_names, .. } => Some(card_names.clone()),
            _ => None,
        })
        .collect()
}

/// Passes priority until the look asks what to take. Returns the events on the way.
fn to_the_choice(runner: &mut GameRunner) -> Vec<GameEvent> {
    let mut events = Vec::new();
    for _ in 0..8 {
        if matches!(runner.state().waiting_for, WaitingFor::DigChoice { .. }) {
            return events;
        }
        events.extend(runner.act(GameAction::PassPriority).unwrap().events);
    }
    panic!("no choice: {:?}", runner.state().waiting_for);
}

/// Takes `kept` and orders the rest as offered if that is asked. Returns the events.
fn take(runner: &mut GameRunner, kept: &[ObjectId]) -> Vec<GameEvent> {
    let mut events = runner
        .act(GameAction::SelectCards {
            cards: kept.to_vec(),
        })
        .unwrap()
        .events;
    if let WaitingFor::DigBottomOrder { cards, .. } = runner.state().waiting_for.clone() {
        events.extend(
            runner
                .act(GameAction::SelectCards { cards })
                .unwrap()
                .events,
        );
    }
    assert!(
        matches!(runner.state().waiting_for, WaitingFor::Priority { .. }),
        "{:?}",
        runner.state().waiting_for
    );
    events
}

fn cast_the_look(name: &str, text: &str) -> (GameRunner, [ObjectId; 5]) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let pile = library(&mut scenario);
    let spell = match name {
        "Growing Rites of Itlimoc" => scenario
            .add_enchantment_to_hand_from_oracle(P0, name, text)
            .with_mana_cost(ManaCost::zero())
            .id(),
        "Silhana Wayfinder" => scenario
            .add_creature_to_hand_from_oracle(P0, name, 2, 1, text)
            .with_mana_cost(ManaCost::zero())
            .id(),
        _ => scenario
            .add_spell_to_hand_from_oracle(P0, name, false, text)
            .with_mana_cost(ManaCost::zero())
            .id(),
    };
    let mut runner = scenario.build();
    runner.cast(spell).commit();
    (runner, pile)
}

#[test]
fn only_the_looking_player_sees_the_pile() {
    for (name, text, size) in [
        ("Forging the Anchor", FORGING_THE_ANCHOR, 5),
        ("Growing Rites of Itlimoc", GROWING_RITES, 4),
        ("Silhana Wayfinder", SILHANA_WAYFINDER, 4),
    ] {
        let (mut runner, pile) = cast_the_look(name, text);
        let events = to_the_choice(&mut runner);
        assert!(
            revealed(&events).is_empty(),
            "{name}: a look reveals nothing"
        );
        assert_eq!(seen_by(&runner, P0, &pile[..size]), PILE[..size], "{name}");
        assert_eq!(
            seen_by(&runner, P1, &pile[..size]),
            vec![HIDDEN; size],
            "{name}"
        );

        let events = take(&mut runner, &[]);
        assert!(revealed(&events).is_empty(), "{name}: nothing was taken");
        assert_eq!(seen_by(&runner, P1, &pile), vec![HIDDEN; 5], "{name}");
        assert_eq!(runner.state().players[0].hand.len(), 0, "{name}");
    }
}

#[test]
fn everybody_sees_the_cards_that_are_taken() {
    let (mut runner, pile) = cast_the_look("Forging the Anchor", FORGING_THE_ANCHOR);
    to_the_choice(&mut runner);
    let events = take(&mut runner, &pile[..1]);
    assert_eq!(revealed(&events), [["Ornithopter"]]);
    assert_eq!(runner.state().objects[&pile[0]].zone, Zone::Hand);
    assert_eq!(seen_by(&runner, P1, &pile[..1]), ["Ornithopter"]);
    assert_eq!(seen_by(&runner, P1, &pile[1..]), [HIDDEN; 4]);

    let (mut runner, pile) = cast_the_look("Growing Rites of Itlimoc", GROWING_RITES);
    to_the_choice(&mut runner);
    let events = take(&mut runner, &pile[1..2]);
    assert_eq!(revealed(&events), [["Hill Giant"]]);
    assert_eq!(seen_by(&runner, P1, &pile[1..2]), ["Hill Giant"]);
    assert_eq!(seen_by(&runner, P1, &pile[2..]), [HIDDEN; 3]);

    // The card that goes on top of the library is shown once; its place isn't tracked.
    let (mut runner, pile) = cast_the_look("Silhana Wayfinder", SILHANA_WAYFINDER);
    to_the_choice(&mut runner);
    let events = take(&mut runner, &pile[2..3]);
    assert_eq!(revealed(&events), [["Grizzly Bears"]]);
    assert_eq!(runner.state().players[0].library[0], pile[2]);
}

/// The counterpart: "Reveal the top five cards" shows the whole pile to everybody.
#[test]
fn a_revealed_pile_stays_public() {
    let (mut runner, pile) = cast_the_look("Gather the Pack", GATHER_THE_PACK);
    let events = to_the_choice(&mut runner);
    assert_eq!(revealed(&events), [PILE]);
    assert_eq!(seen_by(&runner, P1, &pile), PILE);
}
