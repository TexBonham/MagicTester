//! "You may cast Dragon spells without paying their mana costs" (Dracogenesis) names no zone: a
//! Dragon that may be cast from exile or from the top of the library is free there, too. One with
//! an alternative cost of its own (escape) isn't: only one alternative cost can be used. "You may":
//! a player who can pay the mana cost chooses.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastingVariant, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{can_cast, cast, cast_until, pass_until, settle, zone, Answers};
use crate::support::shared_card_db;

const DRACOGENESIS: &str = "You may cast Dragon spells without paying their mana costs.";
const RECKLESS_IMPULSE: &str =
    "Exile the top two cards of your library. Until the end of your next turn, you may play those cards.";
const MAGUS_OF_THE_FUTURE: &str = "Play with the top card of your library revealed.\nYou may play lands and cast spells from the top of your library.";
const UNDERWORLD_BREACH: &str = "Each nonland card in your graveyard has escape. The escape cost is equal to the card's mana cost plus exile three other cards from your graveyard. (You may cast cards from your graveyard for their escape cost.)\nAt the beginning of the end step, sacrifice this enchantment.";

/// Dracogenesis, a Dragon and a Giant for six mana each on top of the library, and no land.
fn table() -> (GameScenario, ObjectId, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_library_top(P0, &["Plains"; 3]);
    scenario.add_enchantment_from_oracle(P0, "Dracogenesis", DRACOGENESIS);
    let mut card = |name: &str, subtype: &str| {
        scenario
            .add_creature_to_library_top(P0, name, 4, 4)
            .with_subtypes(vec![subtype])
            .with_mana_cost(ManaCost::Cost {
                shards: vec![ManaCostShard::Red; 2],
                generic: 4,
            })
            .id()
    };
    let giant = card("Fire Giant", "Giant");
    let dragon = card("Shivan Dragon", "Dragon");
    (scenario, dragon, giant)
}

fn cast_for_nothing(mut runner: GameRunner, dragon: ObjectId) {
    assert!(can_cast(&runner, dragon));
    cast(&mut runner, dragon, &mut Answers::default());
    assert_eq!(zone(&runner, dragon), Zone::Battlefield);
}

#[test]
fn an_exiled_dragon_that_may_be_played_is_free() {
    let (mut scenario, dragon, giant) = table();
    let impulse = scenario
        .add_spell_to_hand_from_oracle(P0, "Reckless Impulse", false, RECKLESS_IMPULSE)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    cast(&mut runner, impulse, &mut Answers::default());
    assert_eq!(zone(&runner, dragon), Zone::Exile);
    assert_eq!(zone(&runner, giant), Zone::Exile);
    assert!(!can_cast(&runner, giant), "no Dragon: to be paid");
    cast_for_nothing(runner, dragon);
}

#[test]
fn a_dragon_on_top_of_the_library_is_free() {
    let (mut scenario, dragon, _) = table();
    scenario.add_creature_from_oracle(P0, "Magus of the Future", 2, 3, MAGUS_OF_THE_FUTURE);
    cast_for_nothing(scenario.build(), dragon);
}

#[test]
fn a_dragon_with_escape_costs_its_escape_cost() {
    let (mut scenario, _, _) = table();
    scenario.add_enchantment_from_oracle(P0, "Underworld Breach", UNDERWORLD_BREACH);
    scenario.with_graveyard(P0, &["Plains"; 4]);
    let dragon = scenario
        .add_creature_to_graveyard(P0, "Dragon Hatchling", 0, 1)
        .with_subtypes(vec!["Dragon"])
        .with_mana_cost(ManaCost::Cost {
            shards: vec![ManaCostShard::Red],
            generic: 1,
        })
        .id();
    assert!(!can_cast(&scenario.build(), dragon));
}

/// Without its mana ability, beside which the player pays by hand.
const EVENDO_BRUSHRAZER: &str = "Whenever you sacrifice a nontoken permanent, exile the top card of your library.\nDuring your turn, as long as you've sacrificed a nontoken permanent this turn, you may play cards exiled with this creature.";
const ALTARS_REAP: &str =
    "As an additional cost to cast this spell, sacrifice a creature.\nDraw two cards.";
const YAWGMOTHS_WILL: &str = "Until end of turn, you may play lands and cast spells from your graveyard.\nIf a card would be put into your graveyard from anywhere this turn, exile that card instead.";
const NOVA_HELLKITE: &str = "Flying, haste\nWhen this creature enters, it deals 1 damage to target creature an opponent controls.\nWarp {2}{R} (You may cast this card from your hand for its warp cost. Exile this creature at the beginning of the next end step, then you may cast it from exile on a later turn.)";

fn untapped_lands(runner: &GameRunner) -> usize {
    let state = runner.state();
    let lands = state.battlefield.iter().map(|id| &state.objects[id]);
    lands
        .filter(|object| object.name == "Mountain" && !object.tapped)
        .count()
}

/// Casts the card and takes, of the ways that the game offers, the first that fits.
fn cast_by(runner: &mut GameRunner, card: ObjectId, way: impl Fn(CastingVariant) -> bool) {
    let mut answers = Answers::default();
    cast_until(runner, card, "CastingVariantChoice", &mut answers);
    let WaitingFor::CastingVariantChoice { options, .. } = &runner.state().waiting_for else {
        unreachable!("the prompt is open");
    };
    let index = options
        .iter()
        .position(|option| way(option.variant))
        .unwrap_or_else(|| panic!("not among {options:?}"));
    runner
        .act(GameAction::ChooseCastingVariant { index })
        .expect("an offered way");
    settle(runner, &mut answers);
}

fn free(variant: CastingVariant) -> bool {
    matches!(variant, CastingVariant::HandPermission { .. })
}

/// With the lands for it on the table, the Dragon is offered for nothing and for its mana cost.
fn free_or_paid(runner: &GameRunner, dragon: ObjectId, cost: usize) {
    let lands = untapped_lands(runner);
    assert!(lands >= cost);
    for (paid, left) in [(false, lands), (true, lands - cost)] {
        let mut trial = GameRunner::from_state(runner.state().clone());
        cast_by(&mut trial, dragon, |variant| free(variant) != paid);
        assert_eq!(zone(&trial, dragon), Zone::Battlefield);
        assert_eq!(untapped_lands(&trial), left, "paid: {paid}");
    }
}

fn mountains(scenario: &mut GameScenario, count: usize) {
    for _ in 0..count {
        scenario.add_basic_land(P0, ManaColor::Red);
    }
}

#[test]
fn a_dragon_exiled_by_a_spell_is_offered_both_ways() {
    let (mut scenario, dragon, _) = table();
    mountains(&mut scenario, 6);
    let impulse = scenario
        .add_spell_to_hand_from_oracle(P0, "Reckless Impulse", false, RECKLESS_IMPULSE)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    cast(&mut runner, impulse, &mut Answers::default());
    free_or_paid(&runner, dragon, 6);
}

#[test]
fn a_dragon_exiled_with_a_permanent_is_offered_both_ways() {
    let (mut scenario, dragon, _) = table();
    mountains(&mut scenario, 6);
    scenario.add_creature_from_oracle(P0, "Evendo Brushrazer", 2, 2, EVENDO_BRUSHRAZER);
    let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let reap = scenario
        .add_spell_to_hand_from_oracle(P0, "Altar's Reap", true, ALTARS_REAP)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    cast(&mut runner, reap, &mut Answers::picking(&[bear]));
    assert_eq!(zone(&runner, dragon), Zone::Exile);
    free_or_paid(&runner, dragon, 6);
}

#[test]
fn a_dragon_on_top_of_the_library_is_offered_both_ways() {
    let (mut scenario, dragon, _) = table();
    mountains(&mut scenario, 6);
    scenario.add_creature_from_oracle(P0, "Magus of the Future", 2, 3, MAGUS_OF_THE_FUTURE);
    free_or_paid(&scenario.build(), dragon, 6);
}

#[test]
fn a_dragon_in_the_graveyard_is_offered_both_ways() {
    let (mut scenario, _, _) = table();
    mountains(&mut scenario, 6);
    let dragon = scenario
        .add_creature_to_graveyard(P0, "Shivan Dragon", 5, 5)
        .with_subtypes(vec!["Dragon"])
        .with_mana_cost(ManaCost::Cost {
            shards: vec![ManaCostShard::Red; 2],
            generic: 4,
        })
        .id();
    let will = scenario
        .add_spell_to_hand_from_oracle(P0, "Yawgmoth's Will", false, YAWGMOTHS_WILL)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    cast(&mut runner, will, &mut Answers::default());
    free_or_paid(&runner, dragon, 6);
}

/// The commander tax is an additional cost: it is paid either way.
#[test]
fn a_dragon_commander_is_offered_both_ways() {
    let (mut scenario, dragon, _) = table();
    mountains(&mut scenario, 8);
    scenario.with_commander(dragon);
    let mut runner = scenario.build();
    runner.state_mut().format_config.command_zone = true;
    runner.state_mut().commander_cast_count.insert(dragon, 1);
    for (paid, left) in [(false, 6), (true, 0)] {
        let mut trial = GameRunner::from_state(runner.state().clone());
        cast_by(&mut trial, dragon, |variant| free(variant) != paid);
        assert_eq!(zone(&trial, dragon), Zone::Battlefield);
        assert_eq!(untapped_lands(&trial), left, "paid: {paid}");
    }
}

#[test]
fn an_adventurer_dragon_in_exile_is_offered_both_ways() {
    let (mut scenario, _, _) = table();
    mountains(&mut scenario, 6);
    scenario.with_library_top(P1, &["Plains"; 3]);
    let db = shared_card_db().expect("card fixture");
    let dragon = scenario.add_real_card(P0, "Decadent Dragon", Zone::Hand, db);
    let black = ManaUnit::new(ManaType::Black, ObjectId(0), false, vec![]);
    scenario.with_mana_pool(P0, vec![black; 3]);
    let mut runner = scenario.build();
    runner
        .cast(dragon)
        .adventure_face(false)
        .target_player(P1)
        .resolve();
    assert_eq!(zone(&runner, dragon), Zone::Exile);
    free_or_paid(&runner, dragon, 4);
}

#[test]
fn a_dragon_exiled_after_warp_is_offered_both_ways() {
    let (mut scenario, _, _) = table();
    mountains(&mut scenario, 6);
    scenario.with_library_top(P1, &["Plains"; 3]);
    let hellkite = scenario
        .add_creature_to_hand(P0, "Nova Hellkite", 4, 5)
        .with_subtypes(vec!["Dragon"])
        .from_oracle_text_with_keywords(&["Flying", "Haste", "Warp"], NOVA_HELLKITE)
        .with_mana_cost(ManaCost::Cost {
            shards: vec![ManaCostShard::Red; 2],
            generic: 3,
        })
        .id();
    let mut runner = scenario.build();
    cast_by(&mut runner, hellkite, |variant| {
        variant == CastingVariant::Warp
    });
    assert_eq!(untapped_lands(&runner), 3);
    for phase in [
        Phase::Upkeep,
        Phase::End,
        Phase::Upkeep,
        Phase::PreCombatMain,
    ] {
        pass_until(&mut runner, phase, &mut Answers::default());
    }
    assert_eq!(runner.state().active_player, P0);
    assert_eq!(zone(&runner, hellkite), Zone::Exile);
    free_or_paid(&runner, hellkite, 5);
}
