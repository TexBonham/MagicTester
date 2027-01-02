//! CR 603.6c + CR 603.10: "is put into your graveyard from anywhere" never looks back in time, so
//! a permanent that watches from the battlefield doesn't see the event it leaves in (rulings of
//! Sefris of the Hidden Ways and Sand Scout). A card whose own ability works from the graveyard
//! (Worldspine Wurm) and a dies trigger (Zulaport Cutthroat) still see it.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const SEFRIS: &str = "Whenever one or more creature cards are put into your graveyard from anywhere, venture into the dungeon. This ability triggers only once each turn.\nCreate Undead — Whenever you complete a dungeon, return target creature card from your graveyard to the battlefield.";
const MOONSHADOW: &str = "Menace\nThis creature enters with six -1/-1 counters on it.\nWhenever one or more permanent cards are put into your graveyard from anywhere while this creature has a -1/-1 counter on it, remove a -1/-1 counter from this creature.";
const WORLDSPINE_WURM: &str = "Trample\nWhen this creature dies, create three 5/5 green Wurm creature tokens with trample.\nWhen Worldspine Wurm is put into a graveyard from anywhere, shuffle it into its owner's library.";
const ZULAPORT_CUTTHROAT: &str = "Whenever this creature or another creature you control dies, each opponent loses 1 life and you gain 1 life.";
const MURDER: &str = "Destroy target creature.";
const DAMNATION: &str = "Destroy all creatures. They can't be regenerated.";

/// P0 has `watcher` and Grizzly Bears, and a spell that kills.
struct Board {
    runner: GameRunner,
    watcher: ObjectId,
    bears: ObjectId,
    murder: ObjectId,
    damnation: ObjectId,
}

fn board(name: &str, power: i32, toughness: i32, text: &str) -> Board {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let mut watcher = scenario.add_creature_from_oracle(P0, name, power, toughness, text);
    if name == "Moonshadow" {
        watcher.with_minus_counters(6);
    }
    let watcher = watcher.id();
    let bears = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let mut spell = |name, instant, text| {
        scenario
            .add_spell_to_hand_from_oracle(P0, name, instant, text)
            .with_mana_cost(ManaCost::generic(0))
            .id()
    };
    let murder = spell("Murder", true, MURDER);
    let damnation = spell("Damnation", false, DAMNATION);
    Board {
        runner: scenario.build(),
        watcher,
        bears,
        murder,
        damnation,
    }
}

impl Board {
    /// The spell resolves; nothing after it does.
    fn murder(&mut self, creature: ObjectId) {
        self.runner
            .cast(self.murder)
            .target_object(creature)
            .commit();
        self.runner.pass_both_players();
        assert_eq!(self.zone(creature), Zone::Graveyard);
    }

    fn damnation(&mut self) {
        self.runner.cast(self.damnation).commit();
        self.runner.pass_both_players();
        assert_eq!(self.zone(self.bears), Zone::Graveyard);
        assert_eq!(self.zone(self.watcher), Zone::Graveyard);
    }

    fn zone(&self, id: ObjectId) -> Zone {
        self.runner.state().objects[&id].zone
    }

    /// P0 is asked for a dungeon as soon as the trigger resolves.
    fn ventures(&mut self) -> bool {
        self.runner.advance_until_stack_empty();
        matches!(
            self.runner.state().waiting_for,
            WaitingFor::ChooseDungeon { player: P0, .. }
        )
    }
}

#[test]
fn sefris_ventures_for_another_creature() {
    let mut board = board("Sefris of the Hidden Ways", 2, 3, SEFRIS);
    board.murder(board.bears);
    assert!(board.ventures());
}

#[test]
fn sefris_does_not_venture_for_its_own_death() {
    let mut board = board("Sefris of the Hidden Ways", 2, 3, SEFRIS);
    board.murder(board.watcher);
    assert!(board.runner.state().stack.is_empty());
    assert!(!board.ventures());
}

/// Ruling: "It does not trigger when Sefris goes to the graveyard from the battlefield, even if
/// other creature cards also went to the graveyard at the same time."
#[test]
fn sefris_does_not_venture_when_everything_dies_together() {
    let mut board = board("Sefris of the Hidden Ways", 2, 3, SEFRIS);
    board.damnation();
    assert!(board.runner.state().stack.is_empty());
    assert!(!board.ventures());
}

#[test]
fn moonshadow_does_not_see_its_own_card_arrive() {
    let mut alone = board("Moonshadow", 7, 7, MOONSHADOW);
    alone.murder(alone.watcher);
    assert!(alone.runner.state().stack.is_empty());

    let mut other = board("Moonshadow", 7, 7, MOONSHADOW);
    other.murder(other.bears);
    assert_eq!(other.runner.state().stack.len(), 1);
}

/// "When ~ is put into a graveyard from anywhere" works in the graveyard, and "dies" looks back.
#[test]
fn abilities_that_see_their_own_death_still_do() {
    let mut wurm = board("Worldspine Wurm", 15, 15, WORLDSPINE_WURM);
    wurm.murder(wurm.watcher);
    wurm.runner.advance_until_stack_empty();
    assert_eq!(wurm.zone(wurm.watcher), Zone::Library);
    let names = wurm.runner.battlefield_names();
    assert_eq!(names.iter().filter(|name| *name == "Wurm").count(), 3);

    let mut cutthroat = board("Zulaport Cutthroat", 1, 1, ZULAPORT_CUTTHROAT);
    cutthroat.damnation();
    cutthroat.runner.advance_until_stack_empty();
    assert_eq!(cutthroat.runner.life(P1), 18);
}
