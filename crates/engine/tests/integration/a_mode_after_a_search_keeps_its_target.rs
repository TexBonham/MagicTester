//! Several chosen modes of one spell: what one mode leaves for its resolution ("search your
//! library", "you return a land card") doesn't touch the target of the next.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{cast, cast_until, settle, zone, Answers};

const SCOUR: &str = "Choose one or both —\n• Search your library for an artifact card, reveal it, put it into your hand, then shuffle.\n• Return target artifact card from your graveyard to your hand.";
const WITHERBLOOM: &str = "Choose two —\n• Target player mills three cards, then you return a land card from your graveyard to your hand.\n• Destroy target noncreature, nonland permanent with mana value 2 or less.\n• Target creature gets -3/-1 until end of turn.\n• Target opponent loses 2 life and you gain 2 life.";
const OBSCURA: &str = "Choose three. You may choose the same mode more than once.\n• Until end of turn, target creature loses all abilities and has base power and toughness 1/1.\n• Target creature connives. (Draw a card, then discard a card. If you discarded a nonland card, put a +1/+1 counter on that creature.)\n• Target player returns a creature card from their graveyard to their hand.";

fn spell(scenario: &mut GameScenario, name: &str, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, name, true, text)
        .with_mana_cost(ManaCost::generic(0))
        .id()
}

struct Scour {
    runner: GameRunner,
    spell: ObjectId,
    fountain: ObjectId,
    ornithopter: ObjectId,
}

fn scour() -> Scour {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_library_top(P0, &["Plains"; 4]);
    let ornithopter = scenario
        .add_creature_to_library_top(P0, "Ornithopter", 0, 2)
        .as_artifact_creature()
        .id();
    let fountain = scenario
        .add_creature_to_graveyard(P0, "Fountain of Youth", 0, 0)
        .as_artifact()
        .id();
    let spell = spell(&mut scenario, "Scour for Scrap", SCOUR);
    Scour {
        runner: scenario.build(),
        spell,
        fountain,
        ornithopter,
    }
}

fn answers(modes: &[usize], targets: Vec<TargetRef>, picks: &[ObjectId]) -> Answers {
    Answers {
        modes: modes.to_vec(),
        targets,
        picks: picks.to_vec(),
        accept: true,
        ..Answers::default()
    }
}

#[test]
fn scour_for_scrap_finds_one_artifact_and_returns_another() {
    for (modes, found, returned) in [
        (vec![0, 1], true, true),
        (vec![0], true, false),
        (vec![1], false, true),
    ] {
        let mut board = scour();
        let targets = if returned {
            vec![TargetRef::Object(board.fountain)]
        } else {
            vec![]
        };
        let mut answers = answers(&modes, targets, &[board.ornithopter]);
        cast(&mut board.runner, board.spell, &mut answers);
        assert_eq!(
            zone(&board.runner, board.ornithopter) == Zone::Hand,
            found,
            "{modes:?}"
        );
        assert_eq!(
            zone(&board.runner, board.fountain) == Zone::Hand,
            returned,
            "{modes:?}"
        );
    }
}

/// Its only target has become illegal: nothing of it happens, the search neither.
#[test]
fn scour_for_scrap_does_nothing_without_its_only_target() {
    let mut board = scour();
    let mut answers = answers(
        &[0, 1],
        vec![TargetRef::Object(board.fountain)],
        &[board.ornithopter],
    );
    cast_until(&mut board.runner, board.spell, "Priority", &mut answers);
    engine::game::zones::move_to_zone(
        board.runner.state_mut(),
        board.fountain,
        Zone::Exile,
        &mut Vec::new(),
    );
    settle(&mut board.runner, &mut answers);
    assert_eq!(zone(&board.runner, board.ornithopter), Zone::Library);
    assert_eq!(answers.count("SearchChoice"), 0);
}

#[test]
fn witherbloom_command_mills_and_shrinks() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Plains"; 5]);
    }
    let land = scenario
        .add_creature_to_graveyard(P0, "Forest", 0, 0)
        .as_land()
        .id();
    let ogre = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let command = spell(&mut scenario, "Witherbloom Command", WITHERBLOOM);
    let mut runner = scenario.build();
    let mut answers = answers(
        &[0, 2],
        vec![TargetRef::Player(P1), TargetRef::Object(ogre)],
        &[land],
    );
    cast(&mut runner, command, &mut answers);
    assert_eq!(runner.state().players[1].graveyard.len(), 3);
    assert_eq!(zone(&runner, land), Zone::Hand);
    let ogre = &runner.state().objects[&ogre];
    assert_eq!(ogre.power(Reader::Outside), Some(0));
    assert_eq!(ogre.toughness(Reader::Outside), Some(2));
}

#[test]
fn obscura_confluence_returns_a_card_for_each_player() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let giant = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let [mine, theirs] = [P0, P1].map(|player| {
        scenario
            .add_creature_to_graveyard(player, "Grizzly Bears", 2, 2)
            .id()
    });
    let confluence = spell(&mut scenario, "Obscura Confluence", OBSCURA);
    let mut runner = scenario.build();
    let mut answers = answers(
        &[0, 2, 2],
        vec![
            TargetRef::Object(giant),
            TargetRef::Player(P0),
            TargetRef::Player(P1),
        ],
        &[mine, theirs],
    );
    cast(&mut runner, confluence, &mut answers);
    assert_eq!(
        runner.state().objects[&giant].power(Reader::Outside),
        Some(1)
    );
    assert_eq!(
        [mine, theirs].map(|id| zone(&runner, id)),
        [Zone::Hand; 2],
        "asked: {:?}",
        answers.asked
    );
}
