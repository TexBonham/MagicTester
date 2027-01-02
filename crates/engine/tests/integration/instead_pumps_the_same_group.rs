//! "Creatures you control get +1/+1 until end of turn. If ..., those creatures get +2/+2 until end
//! of turn instead.": "those creatures" are the group of the instruction that is replaced. The
//! replacement looked for a target, and the spell did nothing.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard};
use engine::types::phase::Phase;

use crate::support::deck_play::{cast, play_land, power_toughness, Answers};

const PRIDE_OF_CONQUERORS: &str = "Ascend (If you control ten or more permanents, you get the city's blessing for the rest of the game.)\nCreatures you control get +1/+1 until end of turn. If you have the city's blessing, those creatures get +2/+2 until end of turn instead.";
const DAUNTLESS_UNITY: &str = "Kicker {1}{W} (You may pay an additional {1}{W} as you cast this spell.)\nCreatures you control get +1/+1 until end of turn. If this spell was kicked, those creatures get +2/+1 until end of turn instead.";
const MARSH_CASUALTIES: &str = "Kicker {3} (You may pay an additional {3} as you cast this spell.)\nCreatures target player controls get -1/-1 until end of turn. If this spell was kicked, those creatures get -2/-2 until end of turn instead.";
const GUUL_DRAZ_OVERSEER: &str = "Flying\nLandfall \u{2014} Whenever a land you control enters, other creatures you control get +1/+0 until end of turn. If that land is a Swamp, those creatures get +2/+0 until end of turn instead.";

struct Board {
    scenario: GameScenario,
    mine: Vec<ObjectId>,
    theirs: Vec<ObjectId>,
}

/// Two 3/3 creatures for each player, and `lands` Plains for P0.
fn board(lands: usize) -> Board {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for _ in 0..lands {
        scenario.add_basic_land(P0, ManaColor::White);
    }
    let [mine, theirs] = [P0, P1].map(|player| {
        (0..2)
            .map(|_| scenario.add_creature(player, "Hill Giant", 3, 3).id())
            .collect()
    });
    Board {
        scenario,
        mine,
        theirs,
    }
}

impl Board {
    fn spell(&mut self, name: &str, keywords: &[&str], text: &str) -> ObjectId {
        self.scenario
            .add_spell_to_hand(P0, name, true)
            .with_mana_cost(ManaCost::Cost {
                shards: vec![ManaCostShard::White],
                generic: 0,
            })
            .from_oracle_text_with_keywords(keywords, text)
            .id()
    }
}

fn all_are(runner: &GameRunner, creatures: &[ObjectId], size: (i32, i32)) {
    for creature in creatures {
        assert_eq!(power_toughness(runner, *creature), size);
    }
}

#[test]
fn pride_of_conquerors_with_and_without_the_blessing() {
    // The spell on the stack is no permanent: seven and eight lands beside two creatures.
    for (lands, size) in [(7, (4, 4)), (8, (5, 5))] {
        let mut board = board(lands);
        let pride = board.spell("Pride of Conquerors", &["Ascend"], PRIDE_OF_CONQUERORS);
        let mut runner = board.scenario.build();
        cast(&mut runner, pride, &mut Answers::default());
        all_are(&runner, &board.mine, size);
        all_are(&runner, &board.theirs, (3, 3));
    }
}

#[test]
fn dauntless_unity_kicked_and_unkicked() {
    for (kicked, size) in [(false, (4, 4)), (true, (5, 4))] {
        let mut board = board(6);
        let unity = board.spell("Dauntless Unity", &["Kicker"], DAUNTLESS_UNITY);
        let mut runner = board.scenario.build();
        let mut answers = Answers {
            accept: kicked,
            ..Answers::default()
        };
        cast(&mut runner, unity, &mut answers);
        all_are(&runner, &board.mine, size);
        all_are(&runner, &board.theirs, (3, 3));
    }
}

/// The group belongs to the target player. Kicked, the spell still has that one target.
#[test]
fn marsh_casualties_kicked_and_unkicked() {
    for (kicked, size) in [(false, (2, 2)), (true, (1, 1))] {
        let mut board = board(6);
        let casualties = board.spell("Marsh Casualties", &["Kicker"], MARSH_CASUALTIES);
        let mut runner = board.scenario.build();
        let mut answers = Answers {
            targets: vec![TargetRef::Player(P1)],
            accept: kicked,
            ..Answers::default()
        };
        cast(&mut runner, casualties, &mut answers);
        assert_eq!(answers.count("TargetSelection"), 1);
        all_are(&runner, &board.theirs, size);
        all_are(&runner, &board.mine, (3, 3));
    }
}

/// "Other creatures": the Overseer itself isn't pumped by either.
#[test]
fn guul_draz_overseer_sees_a_swamp() {
    for (land, size) in [("Plains", (4, 3)), ("Swamp", (5, 3))] {
        let mut board = board(0);
        let overseer = board
            .scenario
            .add_creature_from_oracle(P0, "Guul Draz Overseer", 3, 4, GUUL_DRAZ_OVERSEER)
            .id();
        let land = board
            .scenario
            .add_land_to_hand(P0, land)
            .with_subtypes(vec![land])
            .id();
        let mut runner = board.scenario.build();
        play_land(&mut runner, land, &mut Answers::default());
        all_are(&runner, &board.mine, size);
        all_are(&runner, &board.theirs, (3, 3));
        assert_eq!(power_toughness(&runner, overseer), (3, 4));
    }
}
