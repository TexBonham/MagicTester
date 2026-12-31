//! "You may cast a spell with mana value N or less from your hand without paying its mana cost"
//! behind an instruction with a target: the card is chosen from the hand while the spell
//! resolves. The object that the first instruction aimed at is never that card, though the words
//! may compare with it (Press the Enemy, Reinterpret, Counterlash).

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaColor::Red;
use engine::types::mana::{ManaCost, ManaCostShard, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{cast, zone, Answers};

const ELECTRODOMINANCE: &str = "Electrodominance deals X damage to any target. You may cast a spell with mana value X or less from your hand without paying its mana cost.";
const BARALS_EXPERTISE: &str = "Return up to three target artifacts and/or creatures to their owners' hands.\nYou may cast a spell with mana value 4 or less from your hand without paying its mana cost.";
const KARI_ZEVS_EXPERTISE: &str = "Gain control of target creature or Vehicle until end of turn. Untap it. It gains haste until end of turn.\nYou may cast a spell with mana value 2 or less from your hand without paying its mana cost.";
const PRESS_THE_ENEMY: &str = "Return target spell or nonland permanent an opponent controls to its owner's hand. You may cast an instant or sorcery spell with equal or lesser mana value from your hand without paying its mana cost.";
const REINTERPRET: &str = "Counter target spell. You may cast a spell with equal or lesser mana value from your hand without paying its mana cost.";
const COUNTERLASH: &str = "Counter target spell. You may cast a spell that shares a card type with it from your hand without paying its mana cost.";

struct Table {
    scenario: GameScenario,
    /// In hand of player 0: creatures and draw spells of mana value 2 and 5.
    merfolk: ObjectId,
    giant: ObjectId,
    divination: ObjectId,
    opportunity: ObjectId,
}

fn generic(generic: u32) -> ManaCost {
    ManaCost::Cost {
        shards: vec![],
        generic,
    }
}

fn table() -> Table {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Plains"; 8]);
    }
    let creature = |scenario: &mut GameScenario, name: &str, size, cost| {
        scenario
            .add_creature_to_hand(P0, name, size, size)
            .with_mana_cost(generic(cost))
            .id()
    };
    let merfolk = creature(&mut scenario, "Coral Merfolk", 2, 2);
    let giant = creature(&mut scenario, "Craw Giant", 5, 5);
    let draw = |scenario: &mut GameScenario, name: &str, cost| {
        scenario
            .add_spell_to_hand_from_oracle(P0, name, false, "Draw two cards.")
            .with_mana_cost(generic(cost))
            .id()
    };
    let divination = draw(&mut scenario, "Counsel of the Soratami", 2);
    let opportunity = draw(&mut scenario, "Tidings", 5);
    Table {
        scenario,
        merfolk,
        giant,
        divination,
        opportunity,
    }
}

fn spell(scenario: &mut GameScenario, name: &str, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, name, true, text)
        .with_mana_cost(ManaCost::zero())
        .id()
}

/// What the game offered to cast from the hand.
fn offered(answers: &Answers) -> Vec<ObjectId> {
    let mut offers = answers
        .asked
        .iter()
        .filter(|asked| asked.prompt == "EffectZoneChoice");
    let offer = offers.next().expect("a card is chosen from the hand");
    assert!(offers.next().is_none(), "once");
    let mut offered = offer.offered.clone();
    offered.sort_unstable();
    offered
}

fn accepting(targets: Vec<TargetRef>, pick: ObjectId) -> Answers {
    Answers {
        targets,
        picks: vec![pick],
        accept: true,
        ..Answers::default()
    }
}

#[test]
fn electrodominance_casts_from_the_hand_whatever_it_burns() {
    for at_player in [false, true] {
        let mut table = table();
        let hill = table.scenario.add_creature(P1, "Hill Giant", 3, 3).id();
        let electrodominance = table
            .scenario
            .add_spell_to_hand_from_oracle(P0, "Electrodominance", true, ELECTRODOMINANCE)
            .with_mana_cost(ManaCost::Cost {
                shards: vec![ManaCostShard::X, ManaCostShard::Red, ManaCostShard::Red],
                generic: 0,
            })
            .id();
        for _ in 0..5 {
            table.scenario.add_basic_land(P0, Red);
        }
        let mut runner = table.scenario.build();
        let target = if at_player {
            TargetRef::Player(P1)
        } else {
            TargetRef::Object(hill)
        };
        let mut answers = accepting(vec![target], table.merfolk);
        answers.x = 3;
        cast(&mut runner, electrodominance, &mut answers);
        assert_eq!(offered(&answers), [table.merfolk, table.divination]);
        assert_eq!(zone(&runner, table.merfolk), Zone::Battlefield);
        if at_player {
            assert_eq!(runner.life(P1), 17);
        } else {
            assert_eq!(zone(&runner, hill), Zone::Graveyard);
        }
    }
}

/// One of the creatures that Baral's Expertise returns is my own: it can be cast, but so can
/// everything else in my hand.
#[test]
fn barals_expertise_offers_the_whole_hand() {
    let mut table = table();
    let own = table
        .scenario
        .add_creature(P0, "Elvish Visionary", 1, 1)
        .with_mana_cost(generic(2))
        .id();
    let theirs = table.scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let barals = spell(&mut table.scenario, "Baral's Expertise", BARALS_EXPERTISE);
    let mut runner = table.scenario.build();
    let targets = vec![TargetRef::Object(own), TargetRef::Object(theirs)];
    let mut answers = accepting(targets, table.merfolk);
    cast(&mut runner, barals, &mut answers);
    assert_eq!(zone(&runner, theirs), Zone::Hand);
    let mut expected = vec![table.merfolk, table.divination, own];
    expected.sort_unstable();
    assert_eq!(offered(&answers), expected);
    assert_eq!(zone(&runner, table.merfolk), Zone::Battlefield);
    assert_eq!(zone(&runner, own), Zone::Hand);
}

#[test]
fn kari_zevs_expertise_takes_the_creature_and_casts_a_card() {
    let mut table = table();
    let hill = table.scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let kari = spell(
        &mut table.scenario,
        "Kari Zev's Expertise",
        KARI_ZEVS_EXPERTISE,
    );
    let mut runner = table.scenario.build();
    let mut answers = accepting(vec![TargetRef::Object(hill)], table.merfolk);
    cast(&mut runner, kari, &mut answers);
    assert_eq!(runner.state().objects[&hill].controller, P0);
    assert_eq!(offered(&answers), [table.merfolk, table.divination]);
    assert_eq!(zone(&runner, table.merfolk), Zone::Battlefield);
}

#[test]
fn press_the_enemy_compares_with_what_it_returned() {
    let mut table = table();
    let hill = table
        .scenario
        .add_creature(P1, "Hill Giant", 3, 3)
        .with_mana_cost(generic(4))
        .id();
    let press = spell(&mut table.scenario, "Press the Enemy", PRESS_THE_ENEMY);
    let mut runner = table.scenario.build();
    let mut answers = accepting(vec![TargetRef::Object(hill)], table.divination);
    cast(&mut runner, press, &mut answers);
    assert_eq!(zone(&runner, hill), Zone::Hand);
    assert_eq!(
        offered(&answers),
        [table.divination],
        "neither a creature nor the sorcery for five"
    );
    assert_eq!(zone(&runner, table.divination), Zone::Graveyard);
    assert_eq!(zone(&runner, table.opportunity), Zone::Hand);
}

/// The opponent casts `spell` on my turn, and I have priority again.
fn opponent_casts(runner: &mut GameRunner, spell: ObjectId) {
    while runner.state().waiting_for.acting_player() != Some(P1) {
        runner.act(GameAction::PassPriority).expect("no response");
    }
    runner
        .act(GameAction::CastSpell {
            object_id: spell,
            card_id: runner.state().objects[&spell].card_id,
            targets: vec![],
            payment_mode: Default::default(),
        })
        .expect("it is cast");
    runner
        .act(GameAction::PassPriority)
        .expect("the opponent waits");
}

/// Ruling: a spell that can't be countered isn't, but its mana value still counts.
#[test]
fn reinterpret_compares_with_the_spell_it_aimed_at() {
    for (text, countered) in [
        ("Flash", true),
        ("Flash\nThis spell can't be countered.", false),
    ] {
        let mut table = table();
        let equal = table
            .scenario
            .add_creature_to_hand(P0, "Hill Giant", 3, 3)
            .with_mana_cost(generic(4))
            .id();
        let theirs = table
            .scenario
            .add_creature_to_hand_from_oracle(P1, "Briarpack Alpha", 3, 3, text)
            .with_mana_cost(generic(4))
            .id();
        let colorless = ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]);
        table.scenario.with_mana_pool(P1, vec![colorless; 4]);
        let reinterpret = spell(&mut table.scenario, "Reinterpret", REINTERPRET);
        let mut runner = table.scenario.build();
        opponent_casts(&mut runner, theirs);
        let mut answers = accepting(vec![TargetRef::Object(theirs)], equal);
        cast(&mut runner, reinterpret, &mut answers);
        assert_eq!(
            zone(&runner, theirs),
            if countered {
                Zone::Graveyard
            } else {
                Zone::Battlefield
            }
        );
        let mut castable = [table.merfolk, table.divination, equal];
        castable.sort_unstable();
        assert_eq!(offered(&answers), castable, "countered: {countered}");
        assert_eq!(zone(&runner, equal), Zone::Battlefield);
    }
}

#[test]
fn counterlash_offers_the_types_of_the_spell_it_countered() {
    let mut table = table();
    let theirs = table
        .scenario
        .add_creature_to_hand_from_oracle(P1, "Ambush Viper", 2, 1, "Flash\nDeathtouch")
        .with_mana_cost(ManaCost::zero())
        .id();
    let counterlash = spell(&mut table.scenario, "Counterlash", COUNTERLASH);
    let mut runner = table.scenario.build();
    opponent_casts(&mut runner, theirs);
    let mut answers = accepting(vec![TargetRef::Object(theirs)], table.giant);
    cast(&mut runner, counterlash, &mut answers);
    assert_eq!(zone(&runner, theirs), Zone::Graveyard);
    assert_eq!(offered(&answers), [table.merfolk, table.giant]);
    assert_eq!(zone(&runner, table.giant), Zone::Battlefield);
}
