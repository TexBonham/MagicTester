//! CR 400.3: "whenever a creature enters from your graveyard" asks whose graveyard it was: only a
//! card that I own can have been in mine, under whose control it enters doesn't matter (ruling of
//! Flayer of the Hatebound).

use engine::game::game_object::AttachTarget;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const FLAYER: &str = "Undying (When this creature dies, if it had no +1/+1 counters on it, return it to the battlefield under its owner's control with a +1/+1 counter on it.)\nWhenever this creature or another creature enters from your graveyard, that creature deals damage equal to its power to any target.";
const CLAW: &str = "Equipped creature gets +1/+0 and has menace. (It can't be blocked except by two or more creatures.)\nWhenever a creature enters from your graveyard, you may attach this Equipment to it.\nEquip {1}{B} ({1}{B}: Attach to target creature you control. Equip only as a sorcery.)";
const REANIMATE: &str = "Put target creature card from a graveyard onto the battlefield under your control. You lose life equal to that card's mana value.";
const MURDER: &str = "Destroy target creature.";

fn board() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Library Card"; 4]);
    }
    scenario
}

/// P0 puts a dead creature of that player onto the battlefield.
fn reanimate(mut scenario: GameScenario, owner: PlayerId) -> (GameRunner, ObjectId) {
    let dead = scenario
        .add_creature_to_graveyard(owner, "Test Corpse", 3, 3)
        .id();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Reanimate", false, REANIMATE)
        .id();
    let mut runner = scenario.build();
    runner.cast(spell).target_object(dead).commit();
    runner.pass_both_players();
    assert_eq!(runner.state().objects[&dead].zone, Zone::Battlefield);
    assert_eq!(runner.state().objects[&dead].controller, P0);
    (runner, dead)
}

/// The player who is asked for the target of a triggered ability.
fn aims(runner: &GameRunner) -> Option<PlayerId> {
    match &runner.state().waiting_for {
        WaitingFor::TriggerTargetSelection { player, .. } => Some(*player),
        _ => None,
    }
}

#[test]
fn flayer_of_the_hatebound_watches_its_players_graveyard() {
    for (flayer, graveyard) in [(P0, P0), (P0, P1), (P1, P0), (P1, P1)] {
        let mut scenario = board();
        scenario.add_creature_from_oracle(flayer, "Flayer of the Hatebound", 4, 2, FLAYER);
        let (runner, _) = reanimate(scenario, graveyard);
        let expected = (flayer == graveyard).then_some(flayer);
        assert_eq!(
            aims(&runner),
            expected,
            "Flayer of {flayer:?}, graveyard of {graveyard:?}"
        );
        assert!(runner.state().stack.len() <= 1);
    }
}

#[test]
fn flayer_of_the_hatebound_sees_itself_return() {
    let mut scenario = board();
    let flayer = scenario
        .add_creature_from_oracle(P0, "Flayer of the Hatebound", 4, 2, FLAYER)
        .id();
    let murder = scenario
        .add_spell_to_hand_from_oracle(P0, "Murder", true, MURDER)
        .id();
    let mut runner = scenario.build();
    runner.cast(murder).target_object(flayer).commit();
    for _ in 0..10 {
        if aims(&runner).is_some() {
            break;
        }
        runner.act(GameAction::PassPriority).expect("pass");
    }
    assert_eq!(aims(&runner), Some(P0));
    let back = &runner.state().objects[&flayer];
    assert_eq!(back.zone, Zone::Battlefield);
    assert_eq!(back.power(Reader::Outside), Some(5));
}

#[test]
fn dredging_claw_is_offered_to_my_dead_only() {
    for (graveyard, attached) in [(P0, true), (P1, false)] {
        let mut scenario = board();
        let claw = scenario
            .add_artifact_from_oracle(P0, "Dredging Claw", CLAW)
            .with_subtypes(vec!["Equipment"])
            .id();
        let (mut runner, dead) = reanimate(scenario, graveyard);
        for _ in 0..10 {
            let action = match &runner.state().waiting_for {
                WaitingFor::OptionalEffectChoice { .. } => {
                    GameAction::DecideOptionalEffect { accept: true }
                }
                _ if runner.state().stack.is_empty() => break,
                _ => GameAction::PassPriority,
            };
            runner.act(action).expect("a legal answer");
        }
        let host = runner.state().objects[&claw].attached_to;
        let expected = attached.then_some(AttachTarget::Object(dead));
        assert_eq!(host, expected, "the graveyard of {graveyard:?}");
    }
}
