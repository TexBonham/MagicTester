//! CR 608.2c: "If you're the monarch, … If you're not the monarch, …" are two gates, and only one
//! of them is open (Court of Vantress).

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::PlayerId;

const COURT_OF_VANTRESS: &str = "When this enchantment enters, you become the monarch.\nAt the beginning of your upkeep, choose up to one other target enchantment or artifact. If you're the monarch, you may create a token that's a copy of it. If you're not the monarch, you may have this enchantment become a copy of it, except it has this ability.";
const PLAIN_RELIC: &str = "{T}: Add {C}.";

fn plain_relics(runner: &GameRunner) -> Vec<ObjectId> {
    let state = runner.state();
    state
        .battlefield
        .iter()
        .copied()
        .filter(|id| state.objects[id].name == "Plain Relic")
        .collect()
}

/// P0's upkeep with `monarch`: the Court's ability targets a Plain Relic, and P0 answers every
/// question with yes. Returns the Court, the game and how many questions came.
fn upkeep(monarch: Option<PlayerId>) -> (ObjectId, GameRunner, usize) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::Untap);
    scenario.with_library_top(P0, &["Island", "Island"]);
    let court = scenario
        .add_enchantment_from_oracle(P0, "Court of Vantress", COURT_OF_VANTRESS)
        .id();
    scenario.add_artifact_from_oracle(P0, "Plain Relic", PLAIN_RELIC);
    let mut runner = scenario.build();
    runner.state_mut().monarch = monarch;
    runner.advance_to_upkeep();
    if matches!(
        runner.state().waiting_for,
        WaitingFor::TriggerTargetSelection { .. }
    ) {
        runner
            .choose_first_legal_target()
            .expect("target the Plain Relic");
    }
    let mut questions = 0;
    loop {
        runner.advance_until_stack_empty();
        if !matches!(
            runner.state().waiting_for,
            WaitingFor::OptionalEffectChoice { player: P0, .. }
        ) {
            break;
        }
        questions += 1;
        assert!(questions < 5, "the questions end");
        runner
            .act(GameAction::DecideOptionalEffect { accept: true })
            .expect("P0 accepts");
    }
    (court, runner, questions)
}

#[test]
fn the_monarch_gets_a_token_and_the_court_stays_what_it_is() {
    let (court, runner, questions) = upkeep(Some(P0));
    assert_eq!(questions, 1);
    assert_eq!(plain_relics(&runner).len(), 2, "the card and a token");
    assert_eq!(runner.state().objects[&court].name, "Court of Vantress");
}

#[test]
fn without_the_crown_the_court_becomes_the_copy() {
    for monarch in [None, Some(P1)] {
        let (court, runner, questions) = upkeep(monarch);
        assert_eq!(questions, 1);
        assert_eq!(plain_relics(&runner).len(), 2, "the card and the Court");
        assert_eq!(runner.state().objects[&court].name, "Plain Relic");
    }
}
