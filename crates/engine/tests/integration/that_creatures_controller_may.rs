//! CR 603.2 + CR 608.2k: "Whenever a creature dies, that creature's controller may draw a card"
//! asks the player who controlled that creature. Pandemonium: "player A controls the triggered
//! ability even though player B chooses the target and chooses whether to have the creature deal
//! damage" (its ruling).

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;
use engine::types::PlayerId;

const FECUNDITY: &str = "Whenever a creature dies, that creature's controller may draw a card.";
const PATTERN_OF_REBIRTH: &str = "Enchant creature\nWhen enchanted creature dies, that creature's controller may search their library for a creature card, put that card onto the battlefield, then shuffle.";
const PANDEMONIUM: &str = "Whenever a creature enters, that creature's controller may have it deal damage equal to its power to any target of their choice.";
const DEATH_MATCH: &str = "Whenever a creature enters, that creature's controller may have target creature of their choice get -3/-3 until end of turn.";
const MURDER: &str = "Destroy target creature.";

fn board() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Library Card"; 4]);
    }
    scenario
}

fn murder(scenario: &mut GameScenario) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, "Murder", true, MURDER)
        .with_mana_cost(ManaCost::generic(0))
        .id()
}

/// Whom the prompt asks "may", if anybody.
fn asked(runner: &GameRunner) -> Option<PlayerId> {
    match runner.state().waiting_for {
        WaitingFor::OptionalEffectChoice { player, .. } => Some(player),
        _ => None,
    }
}

fn accept(runner: &mut GameRunner) {
    runner
        .act(GameAction::DecideOptionalEffect { accept: true })
        .expect("the offer is taken");
    runner.advance_until_stack_empty();
}

fn hand(runner: &GameRunner, player: PlayerId) -> usize {
    runner.state().players[usize::from(player.0)].hand.len()
}

#[test]
fn fecundity_asks_the_controller_of_the_dead_creature() {
    for (owner, token) in [(P0, false), (P1, false), (P1, true)] {
        let mut scenario = board();
        scenario.add_enchantment_from_oracle(P0, "Fecundity", FECUNDITY);
        let giant = scenario.add_creature(owner, "Hill Giant", 3, 3).id();
        let murder = murder(&mut scenario);
        let mut runner = scenario.build();
        runner
            .state_mut()
            .objects
            .get_mut(&giant)
            .expect("the Giant")
            .is_token = token;
        runner.cast(murder).target_object(giant).commit();
        runner.advance_until_stack_empty();
        assert_eq!(asked(&runner), Some(owner), "token: {token}");
        let before = [P0, P1].map(|player| hand(&runner, player));
        accept(&mut runner);
        let drawn = [P0, P1].map(|player| hand(&runner, player) - before[usize::from(player.0)]);
        assert_eq!(drawn, [P0, P1].map(|player| usize::from(player == owner)));
    }
}

#[test]
fn pattern_of_rebirth_lets_the_opponent_search() {
    let mut scenario = board();
    let giant = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let pattern = scenario
        .add_enchantment_from_oracle(P0, "Pattern of Rebirth", PATTERN_OF_REBIRTH)
        .with_subtypes(vec!["Aura"])
        .id();
    let bears = scenario
        .add_creature_to_library_top(P1, "Grizzly Bears", 2, 2)
        .id();
    let murder = murder(&mut scenario);
    let mut runner = scenario.build();
    engine::game::effects::attach::attach_to(runner.state_mut(), pattern, giant);
    runner.cast(murder).target_object(giant).commit();
    runner.advance_until_stack_empty();
    assert_eq!(asked(&runner), Some(P1));
    accept(&mut runner);
    assert!(
        matches!(
            runner.state().waiting_for,
            WaitingFor::SearchChoice { player: P1, .. }
        ),
        "{:?}",
        runner.state().waiting_for
    );
    runner
        .act(GameAction::SelectCards { cards: vec![bears] })
        .expect("P1 takes the Bears");
    runner.advance_until_stack_empty();
    let bears = &runner.state().objects[&bears];
    assert_eq!((bears.zone, bears.controller), (Zone::Battlefield, P1));
}

/// P0's creature enters under P1's enchantment. P0 chooses `target` and says yes.
fn enters_under(name: &str, text: &str, power: i32, target: Option<TargetRef>) -> GameRunner {
    let mut scenario = board();
    scenario.add_enchantment_from_oracle(P1, name, text);
    let giant = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let bears = scenario
        .add_creature_to_hand(P0, "Grizzly Bears", power, 2)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    runner.cast(bears).commit();
    runner.pass_both_players();
    assert!(
        matches!(
            runner.state().waiting_for,
            WaitingFor::TriggerTargetSelection { player: P0, .. }
        ),
        "P0 chooses the target: {:?}",
        runner.state().waiting_for
    );
    runner
        .act(GameAction::ChooseTarget {
            target: Some(target.unwrap_or(TargetRef::Object(giant))),
        })
        .expect("P0 may choose it");
    runner.advance_until_stack_empty();
    assert_eq!(asked(&runner), Some(P0));
    accept(&mut runner);
    runner
}

#[test]
fn pandemonium_lets_the_creatures_controller_choose() {
    let runner = enters_under("Pandemonium", PANDEMONIUM, 2, Some(TargetRef::Player(P1)));
    assert_eq!((runner.life(P0), runner.life(P1)), (20, 18));
    // The controller of the target isn't asked, either.
    let runner = enters_under("Pandemonium", PANDEMONIUM, 3, None);
    assert_eq!(runner.battlefield_count(P1), 1, "the Giant died");
}

#[test]
fn death_match_lets_the_creatures_controller_choose() {
    let runner = enters_under("Death Match", DEATH_MATCH, 2, None);
    assert_eq!(runner.battlefield_count(P1), 1, "the Giant died");
}
