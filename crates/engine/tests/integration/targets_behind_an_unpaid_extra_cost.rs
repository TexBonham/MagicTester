//! "If this spell was kicked, … another target …" (and the same behind a gift, a bargain or another
//! extra cost): whether the cost is paid is asked first, and the second target is chosen only if it
//! is (rulings on Rushing River and Consumed by Greed).

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::card_type::CoreType;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaType};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{can_cast, cast, cast_until, settle, zone, Answers, Table};

const RUSHING_RIVER: &str = "Kicker—Sacrifice a land. (You may sacrifice a land in addition to any other costs as you cast this spell.)\nReturn target nonland permanent to its owner's hand. If this spell was kicked, return another target nonland permanent to its owner's hand.";
const JILT: &str = "Kicker {1}{R} (You may pay an additional {1}{R} as you cast this spell.)\nReturn target creature to its owner's hand. If this spell was kicked, it deals 2 damage to another target creature.";
const PROBE: &str = "Kicker {1}{B} (You may pay an additional {1}{B} as you cast this spell.)\nDraw three cards, then discard two cards. If this spell was kicked, target player discards two cards.";
const CONSUMED_BY_GREED: &str = "Gift a card (You may promise an opponent a gift as you cast this spell. If you do, they draw a card before its other effects.)\nTarget opponent sacrifices a creature with the greatest power among creatures they control. If the gift was promised, return target creature card from your graveyard to your hand.";
const HULKS_THUNDERCLAP: &str = "As an additional cost to cast this spell, you may behold a Gamma creature. (You may choose a Gamma creature you control or reveal a Gamma creature card from your hand.)\nTarget creature you control deals damage equal to its power to another target creature. If this spell's additional cost was paid, destroy target noncreature artifact or noncreature enchantment.";
const DEADLY_COVER_UP: &str = "As an additional cost to cast this spell, you may collect evidence 6.\nDestroy all creatures. If evidence was collected, exile a card from an opponent's graveyard. Then search its owner's graveyard, hand, and library for any number of cards with that name and exile them. That player shuffles, then draws a card for each card exiled from their hand this way.";
const SILVERQUILL: &str = "Flying, vigilance\nEach instant and sorcery spell you cast has casualty 1. (As you cast that spell, you may sacrifice a creature with power 1 or greater. When you do, copy the spell and you may choose new targets for the copy.)";

fn table() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_library_top(P0, &["Forest", "Plains", "Plains", "Plains"]);
    scenario.with_library_top(P1, &["Island"; 3]);
    scenario
}

/// A spell of P0 that costs nothing but its extra cost.
fn spell(scenario: &mut GameScenario, name: &str, keyword: &str, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand(P0, name, false)
        .with_mana_cost(ManaCost::zero())
        .from_oracle_text_with_keywords(&[keyword], text)
        .id()
}

fn mountains(scenario: &mut GameScenario, count: usize) {
    for _ in 0..count {
        scenario.add_basic_land(P0, ManaColor::Red);
    }
}

fn wanting(targets: &[ObjectId], pay: bool) -> Answers {
    Answers {
        accept: pay,
        ..Answers::targeting(targets)
    }
}

/// The prompts of the cast in order, each once.
fn prompts(answers: &Answers) -> Vec<&'static str> {
    let mut prompts: Vec<_> = answers.asked.iter().map(|asked| asked.prompt).collect();
    prompts.dedup();
    prompts
}

const COST_THEN_TARGETS: [&str; 2] = ["OptionalCostChoice", "TargetSelection"];

#[test]
fn rushing_river_asks_for_the_second_target_only_when_it_is_kicked() {
    for (kicked, targets) in [(false, 1), (true, 2)] {
        let mut scenario = table();
        let land = scenario.add_basic_land(P0, ManaColor::Red);
        let bears = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
        let giant = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
        scenario.add_creature(P1, "Air Elemental", 4, 4);
        let river = spell(&mut scenario, "Rushing River", "Kicker", RUSHING_RIVER);
        let mut runner = scenario.build();
        let mut answers = wanting(&[bears, giant], kicked);
        answers.picks = vec![land];
        cast(&mut runner, river, &mut answers);
        assert_eq!(prompts(&answers)[..2], COST_THEN_TARGETS, "{kicked}");
        assert_eq!(answers.count("TargetSelection"), targets);
        assert_eq!(zone(&runner, bears), Zone::Hand);
        let other = if kicked {
            Zone::Hand
        } else {
            Zone::Battlefield
        };
        assert_eq!(zone(&runner, giant), other);
        assert_eq!(runner.state().players[0].graveyard.len(), targets);
    }
}

#[test]
fn jilt_is_cast_without_its_kicker_on_the_only_creature() {
    let mut scenario = table();
    mountains(&mut scenario, 2);
    let bears = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
    let jilt = spell(&mut scenario, "Jilt", "Kicker", JILT);
    let mut runner = scenario.build();
    let mut answers = wanting(&[bears], true);
    cast(&mut runner, jilt, &mut answers);
    // There is no other creature to deal damage to, so there is no kicker to pay.
    assert_eq!(answers.count("OptionalCostChoice"), 0);
    assert_eq!(zone(&runner, bears), Zone::Hand);
}

#[test]
fn jilt_deals_damage_to_a_second_creature_when_it_is_kicked() {
    let mut scenario = table();
    mountains(&mut scenario, 2);
    let bears = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
    let other = scenario.add_creature(P1, "Elite Vanguard", 2, 1).id();
    let jilt = spell(&mut scenario, "Jilt", "Kicker", JILT);
    let mut runner = scenario.build();
    cast(&mut runner, jilt, &mut wanting(&[bears, other], true));
    assert_eq!(zone(&runner, bears), Zone::Hand);
    assert_eq!(zone(&runner, other), Zone::Graveyard);
}

#[test]
fn probe_asks_for_a_player_only_when_it_is_kicked() {
    for kicked in [false, true] {
        let mut scenario = table();
        for _ in 0..2 {
            scenario.add_basic_land(P0, ManaColor::Black);
            scenario.add_card_to_hand(P1, "Island");
        }
        let probe = spell(&mut scenario, "Probe", "Kicker", PROBE);
        let mut runner = scenario.build();
        let mine: Vec<_> = runner.state().players[0].library.iter().copied().collect();
        let mut answers = Answers {
            targets: vec![TargetRef::Player(P1)],
            accept: kicked,
            picks: mine
                .into_iter()
                .chain(runner.state().players[1].hand.iter().copied())
                .collect(),
            ..Answers::default()
        };
        cast(&mut runner, probe, &mut answers);
        assert_eq!(answers.count("TargetSelection") > 0, kicked);
        let left = if kicked { 0 } else { 2 };
        assert_eq!(runner.state().players[1].hand.len(), left);
        assert_eq!(runner.state().players[0].hand.len(), 1);
    }
}

fn greed(card_in_graveyard: bool) -> (GameRunner, ObjectId, ObjectId, Option<ObjectId>) {
    let mut scenario = table();
    let giant = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    scenario.add_creature(P1, "Grizzly Bears", 2, 2);
    // Two cards, so that the player has a choice.
    let card = card_in_graveyard.then(|| {
        scenario.add_creature_to_graveyard(P0, "Runeclaw Bear", 2, 2);
        scenario
            .add_creature_to_graveyard(P0, "Elvish Warrior", 2, 3)
            .id()
    });
    let greed = spell(
        &mut scenario,
        "Consumed by Greed",
        "Gift",
        CONSUMED_BY_GREED,
    );
    (scenario.build(), greed, giant, card)
}

#[test]
fn consumed_by_greed_targets_a_card_only_when_the_gift_is_promised() {
    for promised in [false, true] {
        let (mut runner, spell, giant, card) = greed(true);
        let card = card.expect("a card in the graveyard");
        let mut answers = wanting(&[card], promised);
        answers.targets.push(TargetRef::Player(P1));
        answers.player = Some(P1);
        cast(&mut runner, spell, &mut answers);
        assert_eq!(zone(&runner, giant), Zone::Graveyard);
        let expected = if promised {
            Zone::Hand
        } else {
            Zone::Graveyard
        };
        assert_eq!(zone(&runner, card), expected);
        let left = answers.targets.contains(&TargetRef::Object(card));
        assert_eq!(left, !promised, "the card is chosen as a target");
        assert_eq!(
            runner.state().players[1].hand.len(),
            usize::from(promised),
            "the gift"
        );
    }
}

#[test]
fn consumed_by_greed_is_cast_with_an_empty_graveyard() {
    let (mut runner, spell, giant, _) = greed(false);
    assert!(can_cast(&runner, spell));
    let mut answers = Answers {
        targets: vec![TargetRef::Player(P1)],
        accept: true,
        ..Answers::default()
    };
    cast(&mut runner, spell, &mut answers);
    // The gift can't be promised: there would be no card to target.
    assert_eq!(answers.count("OptionalCostChoice"), 0);
    assert_eq!(zone(&runner, giant), Zone::Graveyard);
    assert!(runner.state().players[1].hand.is_empty());
}

#[test]
fn brave_the_wilds_needs_no_land_unless_it_is_bargained() {
    let table = |lands: &[&str]| {
        let mut table = Table::new(2);
        let wilds = table.hand(P0, "Brave the Wilds");
        table.mana(P0, &[(ManaType::Green, 3)]);
        let relic = table.battlefield(P0, "Ornithopter");
        let forest = table.library(P0, &["Forest", "Plains", "Plains"])[0];
        let lands: Vec<_> = lands
            .iter()
            .map(|name| table.battlefield(P0, name))
            .collect();
        (table.start(), wilds, relic, forest, lands)
    };

    // No land on the table: it still finds one.
    let (mut runner, wilds, relic, forest, _) = table(&[]);
    let mut answers = Answers {
        accept: true,
        picks: vec![forest],
        ..Answers::default()
    };
    cast(&mut runner, wilds, &mut answers);
    assert_eq!(answers.count("OptionalCostChoice"), 0);
    assert_eq!(answers.count("TargetSelection"), 0);
    assert_eq!(zone(&runner, relic), Zone::Battlefield);
    assert_eq!(zone(&runner, forest), Zone::Hand);

    for bargained in [false, true] {
        let (mut runner, wilds, relic, forest, lands) = table(&["Mountain", "Mountain"]);
        let mut answers = wanting(&lands[..1], bargained);
        answers.picks = vec![relic, forest];
        cast(&mut runner, wilds, &mut answers);
        assert_eq!(zone(&runner, forest), Zone::Hand);
        assert_eq!(answers.count("TargetSelection"), usize::from(bargained));
        let land = &runner.state().objects[&lands[0]];
        let is_creature = land.card_types.core_types.contains(&CoreType::Creature);
        assert_eq!(is_creature, bargained);
        let sacrificed = if bargained {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        };
        assert_eq!(zone(&runner, relic), sacrificed);
    }
}

/// The extra cost of this one belongs to no keyword.
#[test]
fn hulks_thunderclap_asks_what_to_destroy_only_when_the_creature_is_beheld() {
    for (artifact, beholds) in [(true, true), (true, false), (false, true)] {
        let mut scenario = table();
        let hulk = scenario
            .add_creature(P0, "She-Hulk", 5, 5)
            .with_subtypes(vec!["Gamma"])
            .id();
        let bears = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
        let relic = artifact.then(|| scenario.add_artifact_from_oracle(P1, "Test Relic", "").id());
        let clap = spell(&mut scenario, "Hulk's Thunderclap", "", HULKS_THUNDERCLAP);
        let mut runner = scenario.build();
        let mut answers = wanting(&[hulk, bears], beholds);
        answers.targets.extend(relic.map(TargetRef::Object));
        answers.picks = vec![hulk];
        cast(&mut runner, clap, &mut answers);
        assert_eq!(answers.count("OptionalCostChoice"), usize::from(artifact));
        assert_eq!(zone(&runner, bears), Zone::Graveyard);
        if let Some(relic) = relic {
            let expected = if beholds {
                Zone::Graveyard
            } else {
                Zone::Battlefield
            };
            assert_eq!(zone(&runner, relic), expected);
        }
    }
}

/// Silverquill, which lends P0's spells a casualty, and a creature to sacrifice for it.
fn silverquill(scenario: &mut GameScenario) -> ObjectId {
    scenario.add_creature_from_oracle(P0, "Silverquill, the Disputant", 4, 4, SILVERQUILL);
    scenario.add_creature(P0, "Elite Vanguard", 2, 1).id()
}

/// Casts a spell with a lent casualty: first that is asked about, then the spell's own extra cost.
fn cast_with_casualty(
    runner: &mut GameRunner,
    spell: ObjectId,
    [casualty, own]: [bool; 2],
    answers: &mut Answers,
) {
    cast_until(runner, spell, "OptionalCostChoice", answers);
    runner
        .act(GameAction::DecideOptionalCost {
            index: usize::from(!casualty),
        })
        .expect("the casualty is decided");
    answers.accept = own;
    settle(runner, answers);
    assert_eq!(answers.count("OptionalCostChoice"), 1);
}

const CASUALTY_AND_OWN_COST: [[bool; 2]; 4] =
    [[false, false], [false, true], [true, false], [true, true]];

#[test]
fn hulks_thunderclap_asks_what_to_destroy_behind_a_lent_casualty() {
    for costs in CASUALTY_AND_OWN_COST {
        let [casualty, beholds] = costs;
        let mut scenario = table();
        let vanguard = silverquill(&mut scenario);
        let hulk = scenario
            .add_creature(P0, "She-Hulk", 5, 5)
            .with_subtypes(vec!["Gamma"])
            .id();
        let bears = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
        let relic = scenario.add_artifact_from_oracle(P1, "Test Relic", "").id();
        let clap = spell(&mut scenario, "Hulk's Thunderclap", "", HULKS_THUNDERCLAP);
        let mut runner = scenario.build();
        let mut answers = Answers {
            picks: vec![vanguard, hulk],
            ..Answers::targeting(&[hulk, bears, relic])
        };
        cast_with_casualty(&mut runner, clap, costs, &mut answers);
        assert_eq!(answers.count("TargetSelection"), 2 + usize::from(beholds));
        assert_eq!(answers.count("CopyRetarget"), usize::from(casualty));
        assert_eq!(zone(&runner, vanguard) == Zone::Graveyard, casualty);
        assert_eq!(zone(&runner, bears), Zone::Graveyard);
        assert_eq!(zone(&runner, relic) == Zone::Graveyard, beholds);
    }
}

#[test]
fn deadly_cover_up_asks_for_the_card_behind_a_lent_casualty() {
    for costs in CASUALTY_AND_OWN_COST {
        let [casualty, collects] = costs;
        let mut scenario = table();
        let vanguard = silverquill(&mut scenario);
        let wurm = scenario
            .add_creature_to_graveyard(P0, "Craw Wurm", 6, 4)
            .with_mana_cost(ManaCost::generic(6))
            .id();
        let bears = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
        let bolt = scenario
            .add_spell_to_graveyard(P1, "Lightning Bolt", true)
            .id();
        scenario.add_spell_to_graveyard(P1, "Second Card", true);
        let held = scenario.add_spell_to_hand(P1, "Lightning Bolt", true).id();
        let cover_up = spell(&mut scenario, "Deadly Cover-Up", "", DEADLY_COVER_UP);
        let mut runner = scenario.build();
        let mut answers = Answers {
            picks: vec![vanguard, wurm, held],
            ..Answers::targeting(&[bolt])
        };
        cast_with_casualty(&mut runner, cover_up, costs, &mut answers);
        assert_eq!(answers.count("TargetSelection"), usize::from(collects));
        assert_eq!(
            answers.count("CollectEvidenceChoice"),
            usize::from(collects)
        );
        assert_eq!(zone(&runner, bears), Zone::Graveyard);
        for card in [wurm, bolt, held] {
            assert_eq!(zone(&runner, card) == Zone::Exile, collects);
        }
        assert_eq!(
            answers.count("CopyRetarget"),
            usize::from(casualty && collects)
        );
    }
}

/// A casualty is no kicker.
#[test]
fn rushing_river_returns_one_permanent_for_a_lent_casualty() {
    for costs in CASUALTY_AND_OWN_COST {
        let [_, kicked] = costs;
        let mut scenario = table();
        let vanguard = silverquill(&mut scenario);
        let land = scenario.add_basic_land(P0, ManaColor::Red);
        let bears = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
        let giant = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
        let river = spell(&mut scenario, "Rushing River", "Kicker", RUSHING_RIVER);
        let mut runner = scenario.build();
        let mut answers = Answers {
            picks: vec![vanguard, land],
            ..Answers::targeting(&[bears, giant])
        };
        cast_with_casualty(&mut runner, river, costs, &mut answers);
        assert_eq!(answers.count("TargetSelection"), 1 + usize::from(kicked));
        assert_eq!(zone(&runner, bears), Zone::Hand);
        assert_eq!(zone(&runner, giant) == Zone::Hand, kicked);
    }
}
