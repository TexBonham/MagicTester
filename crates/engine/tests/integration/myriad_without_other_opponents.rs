//! Myriad in a game with one opponent: there is no opponent other than the defending player, so
//! the attack asks nothing and makes nothing (rulings on Goldlust Triad and Blade of Selves).

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

use crate::support::deck_play::{activate, settle, Answers};

const GOLDLUST_TRIAD: &str = "Flying\nMyriad (Whenever this creature attacks, for each opponent other than defending player, you may create a token copy that's tapped and attacking that player or a planeswalker they control. Exile the tokens at end of combat.)\nWhenever this creature deals combat damage to a player, create a Treasure token.";
const BLADE_OF_SELVES: &str = "Equipped creature has myriad. (Whenever it attacks, for each opponent other than defending player, you may create a token copy that's tapped and attacking that player or a planeswalker they control. Exile the tokens at end of combat.)\nEquip {4}";

fn attacks(runner: &mut GameRunner, attacker: ObjectId) -> Answers {
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(attacker, AttackTarget::Player(P1))])
        .expect("it attacks");
    assert!(!runner.state().stack.is_empty(), "myriad triggers");
    let mut answers = Answers::yes();
    settle(runner, &mut answers);
    answers
}

fn tokens(runner: &GameRunner) -> usize {
    let state = runner.state();
    state
        .battlefield
        .iter()
        .filter(|id| state.objects[id].is_token)
        .count()
}

fn triad(players: u8) -> (GameRunner, ObjectId) {
    let mut scenario = GameScenario::new_n_player(players, 42);
    scenario.at_phase(Phase::PreCombatMain);
    for seat in 0..players {
        scenario.with_library_top(PlayerId(seat), &["Plains"; 3]);
    }
    let mut card = scenario.add_creature(P0, "Goldlust Triad", 4, 3);
    let triad = card
        .from_oracle_text_with_keywords(&["Flying", "Myriad"], GOLDLUST_TRIAD)
        .id();
    (scenario.build(), triad)
}

#[test]
fn goldlust_triad_asks_nothing_when_the_defending_player_is_the_only_opponent() {
    let (mut runner, triad) = triad(2);
    let answers = attacks(&mut runner, triad);
    assert_eq!(answers.count("OptionalEffectChoice"), 0);
    assert_eq!(tokens(&runner), 0);
}

#[test]
fn goldlust_triad_asks_when_there_is_another_opponent() {
    let (mut runner, triad) = triad(3);
    let answers = attacks(&mut runner, triad);
    assert_eq!(answers.count("OptionalEffectChoice"), 1);
    assert_eq!(tokens(&runner), 1);
}

#[test]
fn blade_of_selves_asks_nothing_either() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let bearer = scenario.add_creature(P0, "Hill Giant", 3, 3).id();
    let blade = scenario
        .add_artifact_from_oracle(P0, "Blade of Selves", BLADE_OF_SELVES)
        .with_subtypes(vec!["Equipment"])
        .from_oracle_text(BLADE_OF_SELVES)
        .id();
    for _ in 0..4 {
        scenario.add_basic_land(P0, engine::types::mana::ManaColor::White);
    }
    let mut runner = scenario.build();
    activate(&mut runner, blade, 0, &mut Answers::targeting(&[bearer]));
    let answers = attacks(&mut runner, bearer);
    assert_eq!(answers.count("OptionalEffectChoice"), 0);
    assert_eq!(tokens(&runner), 0);
}
