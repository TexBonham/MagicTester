//! "Prevent all damage that would be dealt to this creature" as an ability that a creature gains
//! (Caduceus, Staff of Hermes) or a token is made with (The Girl in the Fireplace): it works like
//! the printed line of Cho-Manno, Revolutionary.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::counter::CounterType;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{
    activate, cast, pass_until, power_toughness, settle, zone, Answers,
};

const CADUCEUS: &str = "Equipped creature has lifelink.\nAs long as you have 30 or more life, equipped creature gets +5/+5 and has indestructible and \"Prevent all damage that would be dealt to this creature.\"\nEquip {W}{W}";
const GIRL_IN_THE_FIREPLACE: &str = "(As this Saga enters and after your draw step, add a lore counter. Sacrifice after III.)\nI — Create a 1/1 white Human Noble creature token with vanishing 3 and \"Prevent all damage that would be dealt to this token.\"\nII — Create a 2/2 white Horse creature token with \"Doctors you control have horsemanship.\" (They can't be blocked except by creatures with horsemanship.)\nIII — Whenever a creature you control deals combat damage to a player this turn, time travel.";
const CANT_STAY_AWAY: &str = "Return target creature card with mana value 3 or less from your graveyard to the battlefield. It gains \"If this creature would die, exile it instead.\"\nFlashback {3}{W}{B} (You may cast this card from your graveyard for its flashback cost. Then exile it.)";
const SHOCK: &str = "Shock deals 2 damage to any target.";

fn shock(scenario: &mut GameScenario) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, "Shock", true, SHOCK)
        .with_mana_cost(ManaCost::zero())
        .id()
}

/// The damage marked on a creature after Shock.
fn damage_of_shock(runner: &mut GameRunner, shock: ObjectId, target: ObjectId) -> u32 {
    cast(runner, shock, &mut Answers::targeting(&[target]));
    runner.state().objects[&target].damage_marked(Reader::Outside)
}

#[test]
fn caduceus_prevents_all_damage_at_thirty_life() {
    for (life, size, survives) in [(31, (6, 6), true), (29, (1, 1), false)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        scenario.with_life(P0, life);
        let bearer = scenario.add_creature(P0, "Eager Cadet", 1, 1).id();
        let caduceus = scenario
            .add_artifact_from_oracle(P0, "Caduceus, Staff of Hermes", CADUCEUS)
            .with_subtypes(vec!["Equipment"])
            .from_oracle_text(CADUCEUS)
            .id();
        for _ in 0..2 {
            scenario.add_basic_land(P0, ManaColor::White);
        }
        let shock = shock(&mut scenario);
        let mut runner = scenario.build();
        activate(&mut runner, caduceus, 0, &mut Answers::targeting(&[bearer]));
        assert_eq!(power_toughness(&runner, bearer), size);
        let damage = damage_of_shock(&mut runner, shock, bearer);
        if survives {
            assert_eq!(damage, 0);
            assert_eq!(zone(&runner, bearer), Zone::Battlefield);
        } else {
            assert_eq!(zone(&runner, bearer), Zone::Graveyard);
        }
    }
}

#[test]
fn the_token_of_the_girl_in_the_fireplace_takes_no_damage() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::Draw);
    scenario.with_library_top(P0, &["Plains"; 3]);
    let saga = scenario
        .add_enchantment_from_oracle(P0, "The Girl in the Fireplace", GIRL_IN_THE_FIREPLACE)
        .with_subtypes(vec!["Saga"])
        .from_oracle_text(GIRL_IN_THE_FIREPLACE)
        .id();
    scenario.with_counter(saga, CounterType::Lore, 0);
    let shock = shock(&mut scenario);
    let mut runner = scenario.build();
    let mut answers = Answers::default();
    pass_until(&mut runner, Phase::PreCombatMain, &mut answers);
    settle(&mut runner, &mut answers);
    let state = runner.state();
    let token = *state
        .battlefield
        .iter()
        .find(|id| state.objects[id].is_token)
        .expect("chapter I makes a token");
    assert_eq!(damage_of_shock(&mut runner, shock, token), 0);
    assert_eq!(zone(&runner, token), Zone::Battlefield);
}

/// Another sentence of that kind: what happens when the creature would die.
#[test]
fn a_creature_that_cant_stay_away_is_exiled_when_it_dies() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let dead = scenario
        .add_creature_to_graveyard(P0, "Grizzly Bears", 2, 2)
        .id();
    let other = scenario.add_creature(P0, "Elite Vanguard", 2, 1).id();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Can't Stay Away", false, CANT_STAY_AWAY)
        .with_mana_cost(ManaCost::zero())
        .id();
    let shocks = [shock(&mut scenario), shock(&mut scenario)];
    let mut runner = scenario.build();
    cast(&mut runner, spell, &mut Answers::targeting(&[dead]));
    assert_eq!(zone(&runner, dead), Zone::Battlefield);
    cast(&mut runner, shocks[0], &mut Answers::targeting(&[dead]));
    cast(&mut runner, shocks[1], &mut Answers::targeting(&[other]));
    assert_eq!(zone(&runner, dead), Zone::Exile);
    assert_eq!(zone(&runner, other), Zone::Graveyard);
}
