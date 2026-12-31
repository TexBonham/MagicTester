//! CR 614.1c + CR 732.1: "If it's neither day nor night, it becomes day as ~ enters" belongs to the
//! entry, not to a spell: it happens for a permanent that is put onto the battlefield, and for a
//! token (Brimstone Vandal, Gavony Dawnguard, The Celestus). No day has become night by it.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::game_state::DayNight;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const BRIMSTONE_VANDAL: &str = "Menace (This creature can't be blocked except by two or more creatures.)\nIf it's neither day nor night, it becomes day as this creature enters.\nWhenever day becomes night or night becomes day, this creature deals 1 damage to each opponent.";
const THE_CELESTUS: &str = "If it's neither day nor night, it becomes day as The Celestus enters.\n{T}: Add one mana of any color.\n{3}, {T}: If it's night, it becomes day. Otherwise, it becomes night. Activate only as a sorcery.\nWhenever day becomes night or night becomes day, you gain 1 life. You may draw a card. If you do, discard a card.";
const ZOMBIFY: &str = "Return target creature card from your graveyard to the battlefield.";
const CACKLING_COUNTERPART: &str = "Create a token that's a copy of target creature you control.\nFlashback {5}{U}{U} (You may cast this card from your graveyard for its flashback cost. Then exile it.)";

fn board() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario
}

fn spell(scenario: &mut GameScenario, name: &str, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, name, true, text)
        .with_mana_cost(ManaCost::generic(0))
        .id()
}

/// P0 returns Brimstone Vandal from the graveyard to the battlefield, with this designation before.
fn returned_vandal(before: Option<DayNight>) -> GameRunner {
    let mut scenario = board();
    let vandal = scenario
        .add_creature_to_graveyard(P0, "Brimstone Vandal", 2, 3)
        .from_oracle_text(BRIMSTONE_VANDAL)
        .id();
    let zombify = spell(&mut scenario, "Zombify", ZOMBIFY);
    let mut runner = scenario.build();
    runner.state_mut().day_night = before;
    runner.cast(zombify).target_object(vandal).resolve();
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().objects[&vandal].zone, Zone::Battlefield);
    runner
}

#[test]
fn it_becomes_day_as_a_returned_creature_enters() {
    let runner = returned_vandal(None);
    assert_eq!(runner.state().day_night, Some(DayNight::Day));
    assert_eq!(runner.life(P1), 20, "nothing became day from night");
}

#[test]
fn it_stays_night() {
    let runner = returned_vandal(Some(DayNight::Night));
    assert_eq!(runner.state().day_night, Some(DayNight::Night));
    assert_eq!(runner.life(P1), 20);
}

#[test]
fn it_becomes_day_as_a_token_enters() {
    let mut scenario = board();
    let vandal = scenario
        .add_creature_from_oracle(P0, "Brimstone Vandal", 2, 3, BRIMSTONE_VANDAL)
        .id();
    let copy = spell(&mut scenario, "Cackling Counterpart", CACKLING_COUNTERPART);
    let mut runner = scenario.build();
    assert_eq!(runner.state().day_night, None);
    runner.cast(copy).target_object(vandal).resolve();
    let names = runner.battlefield_names();
    let vandals = names.iter().filter(|name| *name == "Brimstone Vandal");
    assert_eq!(vandals.count(), 2);
    assert_eq!(runner.state().day_night, Some(DayNight::Day));
}

/// Cast, it is still neither day nor night while the spell waits on the stack.
#[test]
fn the_celestus_makes_it_day_as_it_enters() {
    let mut scenario = board();
    let celestus = scenario
        .add_artifact_to_hand_from_oracle(P0, "The Celestus", THE_CELESTUS)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    runner.cast(celestus).commit();
    assert_eq!(runner.state().day_night, None);
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().objects[&celestus].zone, Zone::Battlefield);
    assert_eq!(runner.state().day_night, Some(DayNight::Day));
    assert_eq!(runner.life(P0), 20);
}
