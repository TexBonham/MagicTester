//! "You may cast it without paying its mana cost if ..." and "you may cast it if it's a creature
//! spell": the condition behind the permission is asked of the spell.

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaCostShard, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

use crate::support::deck_play::{activate, can_cast, cast, settle, zone, Answers, Table};

const RASHMI: &str = "Whenever you cast your first spell each turn, reveal the top card of your library. You may cast it without paying its mana cost if it's a spell with lesser mana value. If you don't cast it, put it into your hand.";
const ICY_MANIPULATOR: &str = "{1}, {T}: Tap target artifact, creature, or land.";
const POWERBALANCE: &str = "Whenever an opponent casts a spell, you may reveal the top card of your library. If you do, you may cast that card without paying its mana cost if the two spells have the same mana value.";
const YENNETT: &str = "Flying, vigilance, menace\nWhenever Yennett attacks, reveal the top card of your library. You may cast it without paying its mana cost if its mana value is odd. If you don't cast it, draw a card.";
const GALVANOTH: &str = "At the beginning of your upkeep, you may look at the top card of your library. You may cast it without paying its mana cost if it's an instant or sorcery spell.";
const COMMANDER_SPOCK: &str = "Strange new worlds — Whenever Commander Spock enters or attacks, reveal the top card of your library. You may cast that card without paying its mana cost if that spell's mana value is equal to or less than the number of differently named lands you control. If it's a land card, you may put it onto the battlefield tapped. If that card is still on top of your library, draw a card.";
const DISCOVER_THE_IMPOSSIBLE: &str = "Look at the top five cards of your library. Exile one of them face down and put the rest on the bottom of your library in a random order. You may cast the exiled card without paying its mana cost if it's an instant spell with mana value 2 or less. If you don't, put that card into your hand.";
const VIVIEN: &str = "You may cast creature spells as though they had flash.\n[+1]: Until your next turn, up to one target creature gains reach and vigilance.\n[−2]: Look at the top three cards of your library. Exile one face down and put the rest on the bottom of your library in any order. For as long as it remains exiled, you may cast it if it's a creature spell.";
const NIVIX: &str = "{T}: Add {C}.\n{2}{U}{R}, {T}: Exile the top card of your library. Until your next turn, you may cast it if it's an instant or sorcery spell.";

fn red(generic: u32) -> ManaCost {
    ManaCost::Cost {
        shards: vec![ManaCostShard::Red],
        generic,
    }
}

/// A creature without abilities, or an instant without a target.
#[derive(Clone, Copy)]
enum Card {
    Creature,
    Instant,
}

fn library_card(scenario: &mut GameScenario, kind: Card, mana_value: u32) -> ObjectId {
    match kind {
        Card::Creature => scenario
            .add_creature_to_library_top(P0, "Hill Giant", 3, 3)
            .with_mana_cost(red(mana_value - 1))
            .id(),
        Card::Instant => scenario
            .add_spell_to_library_top(P0, "Angel's Mercy", true)
            .from_oracle_text("You gain 7 life.")
            .with_mana_cost(red(mana_value - 1))
            .id(),
    }
}

fn hand_spell(scenario: &mut GameScenario, player: PlayerId, mana_value: u32) -> ObjectId {
    let spell = scenario
        .add_creature_to_hand_from_oracle(player, "Coral Merfolk", 2, 1, "Flash")
        .with_mana_cost(red(mana_value - 1))
        .id();
    scenario.with_mana_pool(player, vec![mana(ManaType::Red); 6]);
    spell
}

fn mana(kind: ManaType) -> ManaUnit {
    ManaUnit::new(kind, ObjectId(0), false, vec![])
}

fn at_main() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario
}

/// Whether the card is where its spell goes as it resolves.
fn was_cast(runner: &GameRunner, card: ObjectId, kind: Card) -> bool {
    zone(runner, card)
        == match kind {
            Card::Creature => Zone::Battlefield,
            Card::Instant => Zone::Graveyard,
        }
}

#[test]
fn rashmi_casts_only_a_cheaper_spell() {
    for (top, offered) in [(1, true), (2, false), (4, false)] {
        let mut scenario = at_main();
        scenario.add_creature_from_oracle(P0, "Rashmi, Eternities Crafter", 2, 3, RASHMI);
        let card = library_card(&mut scenario, Card::Creature, top);
        let first = hand_spell(&mut scenario, P0, 2);
        let mut runner = scenario.build();
        let mut answers = Answers::yes();
        cast(&mut runner, first, &mut answers);
        assert_eq!(answers.count("OptionalEffectChoice"), usize::from(offered));
        let expected = if offered {
            Zone::Battlefield
        } else {
            Zone::Hand
        };
        assert_eq!(zone(&runner, card), expected, "mana value {top}");
    }
}

#[test]
fn powerbalance_casts_only_a_spell_of_the_same_mana_value() {
    for (top, offered) in [(1, false), (2, true), (3, false)] {
        let mut scenario = at_main();
        scenario.add_enchantment_from_oracle(P0, "Powerbalance", POWERBALANCE);
        let card = library_card(&mut scenario, Card::Instant, top);
        let theirs = hand_spell(&mut scenario, P1, 2);
        let mut runner = scenario.build();
        runner
            .act(engine::types::actions::GameAction::PassPriority)
            .expect("player 1 may act");
        let mut answers = Answers::yes();
        cast(&mut runner, theirs, &mut answers);
        // Revealing it is a choice of its own.
        assert_eq!(
            answers.count("OptionalEffectChoice"),
            1 + usize::from(offered)
        );
        assert_eq!(was_cast(&runner, card, Card::Instant), offered);
        if !offered {
            assert_eq!(zone(&runner, card), Zone::Library);
        }
    }
}

#[test]
fn yennett_casts_only_an_odd_spell() {
    for (top, offered) in [(1, true), (2, false), (3, true), (4, false)] {
        let mut scenario = at_main();
        let yennett = scenario
            .add_creature(P0, "Yennett, Cryptic Sovereign", 3, 5)
            .from_oracle_text_with_keywords(&["flying", "vigilance", "menace"], YENNETT)
            .id();
        let card = library_card(&mut scenario, Card::Creature, top);
        let mut runner = scenario.build();
        runner.advance_to_combat();
        runner
            .declare_attackers(&[(yennett, AttackTarget::Player(P1))])
            .expect("Yennett attacks");
        let mut answers = Answers::yes();
        settle(&mut runner, &mut answers);
        assert_eq!(answers.count("OptionalEffectChoice"), usize::from(offered));
        let expected = if offered {
            Zone::Battlefield
        } else {
            Zone::Hand
        };
        assert_eq!(zone(&runner, card), expected, "mana value {top}");
    }
}

#[test]
fn galvanoth_casts_only_an_instant_or_a_sorcery() {
    for (kind, offered) in [(Card::Instant, true), (Card::Creature, false)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::Untap);
        scenario.add_creature_from_oracle(P0, "Galvanoth", 3, 3, GALVANOTH);
        let card = library_card(&mut scenario, kind, 3);
        let mut runner = scenario.build();
        runner.advance_to_upkeep();
        let mut answers = Answers::yes();
        settle(&mut runner, &mut answers);
        assert_eq!(was_cast(&runner, card, kind), offered);
        // Looking at it is a choice of its own.
        assert_eq!(
            answers.count("OptionalEffectChoice"),
            1 + usize::from(offered)
        );
    }
}

/// "If its mana value is odd" asks the revealed card, so both halves of Wear // Tear (2 and 1)
/// may be cast.
#[test]
fn yennett_asks_a_split_card_as_a_whole() {
    for back_face in [false, true] {
        let mut table = Table::new(2);
        let yennett = table
            .scenario
            .add_creature(P0, "Yennett, Cryptic Sovereign", 3, 5)
            .from_oracle_text_with_keywords(&["flying", "vigilance", "menace"], YENNETT)
            .id();
        let artifact = table
            .scenario
            .add_artifact_from_oracle(P1, "Icy Manipulator", ICY_MANIPULATOR)
            .id();
        let enchantment = table
            .scenario
            .add_enchantment_from_oracle(P1, "Glorious Anthem", "Creatures you control get +1/+1.")
            .id();
        let split = table.add(P0, "Wear", Zone::Library);
        let mut runner = table.start();
        runner.advance_to_combat();
        runner
            .declare_attackers(&[(yennett, AttackTarget::Player(P1))])
            .expect("Yennett attacks");
        let mut answers = Answers {
            targets: vec![TargetRef::Object(artifact), TargetRef::Object(enchantment)],
            back_face,
            ..Answers::yes()
        };
        settle(&mut runner, &mut answers);
        assert_eq!(zone(&runner, split), Zone::Graveyard, "it was cast");
        let gone = [artifact, enchantment].map(|id| zone(&runner, id) == Zone::Graveyard);
        assert_eq!(gone, [!back_face, back_face]);
    }
}

/// A creature card with an instant Adventure is cast as that instant.
#[test]
fn galvanoth_casts_the_adventure_of_a_creature_card() {
    let mut table = Table::new(2);
    table.scenario.at_phase(Phase::Untap);
    table
        .scenario
        .add_creature_from_oracle(P0, "Galvanoth", 3, 3, GALVANOTH);
    let giant = table.add(P0, "Bonecrusher Giant", Zone::Library);
    let mut runner = table.start();
    runner.advance_to_upkeep();
    let mut answers = Answers {
        targets: vec![TargetRef::Player(P1)],
        ..Answers::yes()
    };
    settle(&mut runner, &mut answers);
    assert_eq!(answers.count("OptionalEffectChoice"), 2);
    assert_eq!(runner.life(P1), 18, "Stomp");
    assert_eq!(zone(&runner, giant), Zone::Exile, "on an adventure");
}

/// Two Forests count once. A card that is still on top is drawn, one that was cast or put onto
/// the battlefield isn't followed by another.
#[test]
fn commander_spock_counts_the_names_of_the_lands() {
    for (top, offered) in [(2, true), (3, false)] {
        let mut scenario = at_main();
        let spock = scenario
            .add_creature_from_oracle(P0, "Commander Spock", 2, 4, COMMANDER_SPOCK)
            .id();
        for land in ["Forest", "Forest", "Island"] {
            scenario.add_land(P0, land);
        }
        let next = library_card(&mut scenario, Card::Creature, 5);
        let card = library_card(&mut scenario, Card::Creature, top);
        let mut runner = scenario.build();
        runner.advance_to_combat();
        runner
            .declare_attackers(&[(spock, AttackTarget::Player(P1))])
            .expect("Spock attacks");
        settle(&mut runner, &mut Answers::yes());
        let expected = if offered {
            Zone::Battlefield
        } else {
            Zone::Hand
        };
        assert_eq!(zone(&runner, card), expected, "mana value {top}");
        assert_eq!(zone(&runner, next), Zone::Library);
    }

    for accept in [true, false] {
        let mut scenario = at_main();
        let spock = scenario
            .add_creature_from_oracle(P0, "Commander Spock", 2, 4, COMMANDER_SPOCK)
            .id();
        let next = library_card(&mut scenario, Card::Creature, 5);
        let island = scenario.add_land_to_library_top(P0, "Island").id();
        let mut runner = scenario.build();
        runner.advance_to_combat();
        runner
            .declare_attackers(&[(spock, AttackTarget::Player(P1))])
            .expect("Spock attacks");
        let mut answers = Answers {
            accept,
            ..Answers::default()
        };
        settle(&mut runner, &mut answers);
        let expected = if accept {
            Zone::Battlefield
        } else {
            Zone::Hand
        };
        assert_eq!(zone(&runner, island), expected);
        assert_eq!(zone(&runner, next), Zone::Library);
    }
}

#[test]
fn discover_the_impossible_casts_only_a_cheap_instant() {
    for (kind, mana_value, offered) in [
        (Card::Instant, 2, true),
        (Card::Instant, 3, false),
        (Card::Creature, 2, false),
    ] {
        let mut scenario = at_main();
        let card = library_card(&mut scenario, kind, mana_value);
        let discover = scenario
            .add_spell_to_hand_from_oracle(
                P0,
                "Discover the Impossible",
                false,
                DISCOVER_THE_IMPOSSIBLE,
            )
            .with_mana_cost(ManaCost::zero())
            .id();
        let mut runner = scenario.build();
        let mut answers = Answers {
            accept: true,
            ..Answers::picking(&[card])
        };
        cast(&mut runner, discover, &mut answers);
        assert_eq!(was_cast(&runner, card, kind), offered);
        assert_eq!(answers.count("OptionalEffectChoice"), usize::from(offered));
        if !offered {
            assert_eq!(zone(&runner, card), Zone::Hand);
        }
    }
}

/// The permission lasts, so the condition is asked whenever the card would be cast.
#[test]
fn vivien_lets_only_a_creature_be_cast_later() {
    for (kind, castable) in [(Card::Creature, true), (Card::Instant, false)] {
        let mut scenario = at_main();
        let vivien = scenario
            .add_planeswalker_from_oracle(P0, "Vivien, Champion of the Wilds", "Vivien", 4, VIVIEN)
            .id();
        let card = library_card(&mut scenario, kind, 3);
        scenario.with_mana_pool(P0, vec![mana(ManaType::Red); 3]);
        let mut runner = scenario.build();
        activate(&mut runner, vivien, 1, &mut Answers::picking(&[card]));
        assert_eq!(zone(&runner, card), Zone::Exile);
        assert_eq!(can_cast(&runner, card), castable);
    }
}

#[test]
fn nivix_lets_only_an_instant_or_a_sorcery_be_cast_later() {
    for (kind, castable) in [(Card::Creature, false), (Card::Instant, true)] {
        let mut scenario = at_main();
        let nivix = scenario
            .add_land_from_oracle(P0, "Nivix, Aerie of the Firemind", NIVIX)
            .id();
        let card = library_card(&mut scenario, kind, 3);
        let mut pool = vec![mana(ManaType::Red); 6];
        pool.push(mana(ManaType::Blue));
        scenario.with_mana_pool(P0, pool);
        let mut runner = scenario.build();
        activate(&mut runner, nivix, 1, &mut Answers::default());
        assert_eq!(zone(&runner, card), Zone::Exile);
        assert_eq!(can_cast(&runner, card), castable);
    }
}
