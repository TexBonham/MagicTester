//! "Spend only black mana on X" limits the X that can be chosen to what black mana can pay.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaColor::{self, Black, Blue, Green, Red, White};
use engine::types::mana::{ManaCost, ManaCostShard};
use engine::types::phase::Phase;

use crate::support::deck_play::{activate, activate_until, cast, cast_until, Answers};

const CONSUME_SPIRIT: &str =
    "Spend only black mana on X.\nConsume Spirit deals X damage to any target and you gain X life.";
const CRYPT_RATS: &str = "{X}: This creature deals X damage to each creature and each player. Spend only black mana on X.";
const CRIMSON_HELLKITE: &str =
    "Flying\n{X}, {T}: This creature deals X damage to target creature. Spend only red mana on X.";
const ATALYA: &str = "{X}, {T}: Choose one —\n• Prevent the next X damage that would be dealt to target creature this turn. Spend only white mana on X.\n• You gain X life. Spend only white mana on X.";
const CABAL_COFFERS: &str = "{2}, {T}: Add {B} for each Swamp you control.";

fn table(lands: &[(ManaColor, usize)]) -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for &(color, count) in lands {
        for _ in 0..count {
            scenario.add_basic_land(P0, color);
        }
    }
    scenario
}

/// The largest X that the game lets the player choose for this spell.
fn offered_x(runner: &GameRunner, spell: ObjectId) -> u32 {
    let mut trial = GameRunner::from_state(runner.state().clone());
    let mut answers = Answers {
        targets: vec![TargetRef::Player(P1)],
        ..Answers::default()
    };
    cast_until(&mut trial, spell, "ChooseXValue", &mut answers);
    let WaitingFor::ChooseXValue { max, .. } = trial.state().waiting_for else {
        unreachable!("the prompt is open");
    };
    max
}

/// The largest X offered for a spell for {X}{1}{B}, and the damage it then deals.
fn largest_x(scenario: GameScenario, spell: ObjectId) -> (u32, i32) {
    let mut runner = scenario.build();
    let max = offered_x(&runner, spell);
    let mut answers = Answers {
        targets: vec![TargetRef::Player(P1)],
        x: max,
        ..Answers::default()
    };
    cast(&mut runner, spell, &mut answers);
    (max, 20 - runner.life(P1))
}

fn consume_spirit(scenario: &mut GameScenario, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, "Consume Spirit", false, text)
        .with_mana_cost(ManaCost::Cost {
            shards: vec![ManaCostShard::X, ManaCostShard::Black],
            generic: 1,
        })
        .id()
}

#[test]
fn only_black_mana_raises_the_x_of_consume_spirit() {
    let lands = [(Black, 3), (White, 2), (Blue, 1)];
    let mut scenario = table(&lands);
    let spell = consume_spirit(&mut scenario, CONSUME_SPIRIT);
    assert_eq!(largest_x(scenario, spell), (2, 2));

    // Any mana will do without that sentence.
    let mut scenario = table(&lands);
    let blaze = consume_spirit(
        &mut scenario,
        "Consume Spirit deals X damage to any target.",
    );
    assert_eq!(largest_x(scenario, blaze), (4, 4));
}

#[test]
fn cabal_coffers_raise_the_x_of_consume_spirit() {
    // Two of the white lands pay for Cabal Coffers, which adds {B}{B}{B}; the last one for {1}.
    let mut scenario = table(&[(Black, 3), (White, 3)]);
    scenario.add_land_from_oracle(P0, "Cabal Coffers", CABAL_COFFERS);
    let spell = consume_spirit(&mut scenario, CONSUME_SPIRIT);
    assert_eq!(offered_x(&scenario.build(), spell), 5);
}

/// The largest X that the game lets the player choose for the only ability of this creature.
fn offered_ability_x(runner: &GameRunner, source: ObjectId, answers: &mut Answers) -> u32 {
    let mut trial = GameRunner::from_state(runner.state().clone());
    activate_until(&mut trial, source, 0, "ChooseXValue", answers);
    let WaitingFor::ChooseXValue { max, .. } = trial.state().waiting_for else {
        unreachable!("the prompt is open");
    };
    max
}

fn untapped_lands(runner: &GameRunner, color: ManaColor) -> usize {
    let name = match color {
        White => "Plains",
        Blue => "Island",
        Black => "Swamp",
        Red => "Mountain",
        Green => "Forest",
    };
    let state = runner.state();
    let lands = state.battlefield.iter().map(|id| &state.objects[id]);
    lands
        .filter(|land| land.name == name && !land.tapped)
        .count()
}

#[test]
fn only_black_mana_pays_for_the_x_of_crypt_rats() {
    for (text, x) in [
        (CRYPT_RATS, 3),
        // Any mana will do without that sentence.
        (
            "{X}: This creature deals X damage to each creature and each player.",
            8,
        ),
    ] {
        let mut scenario = table(&[(Green, 5), (Black, 3)]);
        let rats = scenario
            .add_creature_from_oracle(P0, "Crypt Rats", 1, 1, text)
            .id();
        let mut runner = scenario.build();
        assert_eq!(offered_ability_x(&runner, rats, &mut Answers::default()), x);
        let mut answers = Answers {
            x: 3,
            ..Answers::default()
        };
        activate(&mut runner, rats, 0, &mut answers);
        assert_eq!(runner.life(P1), 17);
        if x == 3 {
            assert_eq!(untapped_lands(&runner, Black), 0);
            assert_eq!(untapped_lands(&runner, Green), 5);
        }
    }
}

#[test]
fn only_red_mana_pays_for_the_x_of_crimson_hellkite() {
    let mut scenario = table(&[(Blue, 4), (Red, 2)]);
    let hellkite = scenario
        .add_creature_from_oracle(P0, "Crimson Hellkite", 6, 6, CRIMSON_HELLKITE)
        .id();
    let giant = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let runner = scenario.build();
    let x = offered_ability_x(&runner, hellkite, &mut Answers::targeting(&[giant]));
    assert_eq!(x, 2);
}

#[test]
fn only_white_mana_pays_for_the_x_of_atalya() {
    let mut scenario = table(&[(Blue, 4), (White, 2)]);
    let atalya = scenario
        .add_creature_from_oracle(P0, "Atalya, Samite Master", 2, 3, ATALYA)
        .id();
    let mut runner = scenario.build();
    let life = || Answers {
        modes: vec![1],
        x: 2,
        ..Answers::default()
    };
    assert_eq!(offered_ability_x(&runner, atalya, &mut life()), 2);
    activate(&mut runner, atalya, 0, &mut life());
    assert_eq!(runner.life(P0), 22);
    assert_eq!(untapped_lands(&runner, White), 0);
}
