//! "The first spell you cast each turn that mana from a Treasure was spent to cast has cascade"
//! (Rain of Riches) and "Each spell you cast has split second if mana from an artifact was spent to
//! cast it" (Shadow the Hedgehog): which spells have the keyword depends on how each was paid.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard, ManaType};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{can_cast, cast, cast_until, settle, tap_for_mana, zone, Answers};

const RAIN_OF_RICHES: &str = "The first spell you cast each turn that mana from a Treasure was spent to cast has cascade. (When you cast the spell, exile cards from the top of your library until you exile a nonland card that costs less. You may cast it without paying its mana cost. Put the exiled cards on the bottom in a random order.)";
const SHADOW: &str = "Haste\nChaos Control \u{2014} Each spell you cast has split second if mana from an artifact was spent to cast it. (As long as it's on the stack, players can't cast spells or activate abilities that aren't mana abilities.)";
const TREASURE: &str = "{T}, Sacrifice this artifact: Add one mana of any color.";

fn red(generic: u32) -> ManaCost {
    ManaCost::Cost {
        shards: vec![ManaCostShard::Red],
        generic,
    }
}

struct Board {
    runner: GameRunner,
    spells: Vec<ObjectId>,
    lands: Vec<ObjectId>,
    treasures: Vec<ObjectId>,
    free: Vec<ObjectId>,
    theirs: ObjectId,
}

/// Three {1}{R} creatures in hand, three Mountains and three Treasures, and {R} creatures on top of
/// the library for cascade to find.
fn board(permanent: (&str, &str)) -> Board {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let (name, text) = permanent;
    scenario.add_creature_from_oracle(P0, name, 0, 4, text);
    let spells = (0..3)
        .map(|n| {
            scenario
                .add_creature_to_hand(P0, &format!("Two Drop {n}"), 2, 2)
                .with_mana_cost(red(1))
                .id()
        })
        .collect();
    let lands = (0..3)
        .map(|_| scenario.add_basic_land(P0, ManaColor::Red))
        .collect();
    let treasures = (0..3)
        .map(|_| {
            scenario
                .add_artifact_from_oracle(P0, "Treasure", TREASURE)
                .with_subtypes(vec!["Treasure"])
                .id()
        })
        .collect();
    let free = (0..3)
        .map(|n| {
            scenario
                .add_creature_to_library_top(P0, &format!("One Drop {n}"), 1, 1)
                .with_mana_cost(red(0))
                .id()
        })
        .collect();
    scenario.add_basic_land(P1, ManaColor::Red);
    let theirs = scenario
        .add_spell_to_hand(P1, "Shock", true)
        .with_mana_cost(red(0))
        .from_oracle_text("Shock deals 2 damage to any target.")
        .id();
    Board {
        runner: scenario.build(),
        spells,
        lands,
        treasures,
        free,
        theirs,
    }
}

impl Board {
    fn pay_with(&mut self, sources: &[ObjectId]) {
        for source in sources {
            tap_for_mana(&mut self.runner, *source, Some(ManaType::Red));
        }
    }

    /// Casts spell `n` with the mana of these permanents; how many cards cascade put onto the
    /// battlefield so far.
    fn cast_with(&mut self, n: usize, sources: &[ObjectId]) -> usize {
        self.pay_with(sources);
        cast(&mut self.runner, self.spells[n], &mut Answers::yes());
        settle(&mut self.runner, &mut Answers::yes());
        assert_eq!(zone(&self.runner, self.spells[n]), Zone::Battlefield);
        self.free
            .iter()
            .filter(|card| zone(&self.runner, **card) == Zone::Battlefield)
            .count()
    }
}

#[test]
fn only_the_first_spell_paid_with_a_treasure_has_cascade() {
    let mut board = board(("Rain of Riches", RAIN_OF_RICHES));
    let (lands, treasures) = (board.lands.clone(), board.treasures.clone());
    assert_eq!(board.cast_with(0, &lands[..2]), 0, "paid with lands only");
    assert_eq!(
        board.cast_with(1, &[lands[2], treasures[0]]),
        1,
        "the first spell with mana from a Treasure, though the second of the turn"
    );
    assert_eq!(
        board.cast_with(2, &treasures[1..]),
        1,
        "the next one that a Treasure pays for is not the first"
    );
}

/// The spell that cascade casts is paid with no mana, so it neither cascades nor counts.
#[test]
fn the_spell_cast_for_free_does_not_cascade() {
    let mut board = board(("Rain of Riches", RAIN_OF_RICHES));
    let treasures = board.treasures.clone();
    assert_eq!(board.cast_with(0, &treasures[..2]), 1);
}

#[test]
fn split_second_depends_on_the_mana_of_each_spell() {
    let mut board = board(("Shadow the Hedgehog", SHADOW));
    let (lands, treasures) = (board.lands.clone(), board.treasures.clone());
    let mut answers = Answers::default();
    // The opponent gets priority with the spell on the stack.
    board.pay_with(&lands[..2]);
    cast_until(&mut board.runner, board.spells[0], "Priority", &mut answers);
    board.runner.act(GameAction::PassPriority).unwrap();
    assert_eq!(zone(&board.runner, board.spells[0]), Zone::Stack);
    assert!(can_cast(&board.runner, board.theirs), "paid with lands");
    settle(&mut board.runner, &mut answers);

    board.pay_with(&[lands[2], treasures[0]]);
    cast_until(&mut board.runner, board.spells[1], "Priority", &mut answers);
    board.runner.act(GameAction::PassPriority).unwrap();
    assert_eq!(zone(&board.runner, board.spells[1]), Zone::Stack);
    assert!(
        !can_cast(&board.runner, board.theirs),
        "mana from an artifact was spent, so nothing can answer the spell"
    );
}
