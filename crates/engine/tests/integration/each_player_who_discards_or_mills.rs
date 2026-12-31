//! CR 603.2c: "Whenever a player discards / mills one or more cards" triggers once for each
//! player who does (Tinybones, Zellix, Lo and Li), however many cards that player discards.
//! "Whenever one or more players discard one or more cards" (Hostile Investigator) is one event.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::PlayerId;

const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);

const TINYBONES: &str = "When Tinybones enters, each opponent discards a card.\nWhenever a player discards one or more cards, Tinybones deals 1 damage to each opponent.";
const HOSTILE_INVESTIGATOR: &str = "When this creature enters, target opponent discards a card.\nWhenever one or more players discard one or more cards, investigate. This ability triggers only once each turn. (Create a Clue token. It's an artifact with \"{2}, Sacrifice this token: Draw a card.\")";
const ZELLIX: &str = "Hive Mind — Whenever a player mills one or more creature cards, you create a 1/1 black Horror creature token.\n{1}, {T}: Target player mills three cards.";
const LO_AND_LI: &str = "Whenever an opponent discards a card or mills one or more cards, put a +1/+1 counter on each Advisor you control.\n{2}{U/B}: Target player mills four cards.";
const WHEEL_OF_FORTUNE: &str = "Each player discards their hand, then draws seven cards.";
/// No printed cards: what one player, or everybody, does.
const DISCARD_ALL: &str = "Discard your hand.";
const EVERYBODY_MILLS: &str = "Each player mills two cards.";

/// Four players, each with two cards in hand and twenty creature cards in the library.
fn board(watcher: (&str, &str), spell: &str) -> (GameRunner, ObjectId, ObjectId) {
    let mut scenario = GameScenario::new_n_player(4, 42);
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1, P2, P3] {
        scenario.with_cards_in_hand(player, &["First Card", "Second Card"]);
        for _ in 0..20 {
            scenario.add_creature_to_library_top(player, "Grizzly Bears", 2, 2);
        }
    }
    let watcher = scenario
        .add_creature_from_oracle(P0, watcher.0, 2, 2, watcher.1)
        .with_subtypes(vec!["Advisor"])
        .id();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "The Spell", false, spell)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    (scenario.build(), watcher, spell)
}

fn cast(runner: &mut GameRunner, spell: ObjectId) {
    runner.cast(spell).resolve();
    runner.advance_until_stack_empty();
    assert!(runner.state().stack.is_empty());
}

fn tokens(runner: &GameRunner, name: &str) -> usize {
    let names = runner.battlefield_names();
    names.iter().filter(|found| *found == name).count()
}

#[test]
fn tinybones_triggers_for_each_player_who_discards() {
    let tinybones = ("Tinybones, Pocket Nuisance", TINYBONES);
    let (mut runner, _, wheel) = board(tinybones, WHEEL_OF_FORTUNE);
    cast(&mut runner, wheel);
    let lives = [P0, P1, P2, P3].map(|player| runner.life(player));
    assert_eq!(lives, [20, 16, 16, 16]);
}

#[test]
fn tinybones_triggers_once_for_all_the_cards_of_one_player() {
    let tinybones = ("Tinybones, Pocket Nuisance", TINYBONES);
    let (mut runner, _, discard) = board(tinybones, DISCARD_ALL);
    cast(&mut runner, discard);
    let lives = [P0, P1, P2, P3].map(|player| runner.life(player));
    assert_eq!(lives, [20, 19, 19, 19]);
}

#[test]
fn hostile_investigator_triggers_once_for_everybody() {
    // Without its last sentence, which would hide a second trigger.
    let text = HOSTILE_INVESTIGATOR.replace(" This ability triggers only once each turn.", "");
    let (mut runner, _, wheel) = board(("Hostile Investigator", &text), WHEEL_OF_FORTUNE);
    cast(&mut runner, wheel);
    assert_eq!(tokens(&runner, "Clue"), 1);
}

#[test]
fn zellix_makes_a_horror_for_each_player_who_mills_creatures() {
    let (mut runner, _, mill) = board(("Zellix, Sanity Flayer", ZELLIX), EVERYBODY_MILLS);
    cast(&mut runner, mill);
    assert_eq!(tokens(&runner, "Horror"), 4);
}

#[test]
fn lo_and_li_grow_for_each_opponent_who_mills() {
    let (mut runner, advisors, mill) =
        board(("Lo and Li, Royal Advisors", LO_AND_LI), EVERYBODY_MILLS);
    cast(&mut runner, mill);
    let advisors = &runner.state().objects[&advisors];
    assert_eq!(advisors.power(Reader::Outside), Some(5));
}
