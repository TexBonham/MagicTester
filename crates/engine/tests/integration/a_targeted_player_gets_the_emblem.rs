//! CR 114.2: "Target opponent gets an emblem with "Whenever a player draws a card, you lose 2
//! life."" The emblem is put into the targeted player's command zone, is theirs, and its "you" is
//! that player. It stays when the planeswalker is gone ("both owned and controlled by the target
//! opponent", Ob Nixilis Reignited's ruling).

use engine::game::combat::AttackTarget;
use engine::game::keywords::has_keyword;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const OB_NIXILIS: &str = "[+1]: You draw a card and you lose 1 life.\n[−3]: Destroy target creature.\n[−8]: Target opponent gets an emblem with \"Whenever a player draws a card, you lose 2 life.\"";
const GARRUK: &str = "[+1]: Destroy another target planeswalker.\n[+1]: Create a 3/3 black Beast creature token with deathtouch.\n[−3]: Destroy target creature. You gain life equal to its toughness.\n[−8]: Target opponent gets an emblem with \"Whenever a creature attacks you, it gets +5/+5 and gains trample until end of turn.\"";
const WILL: &str = "[+2]: Until your next turn, up to two target creatures each have base power and toughness 0/3 and lose all abilities.\n[−2]: Target player draws two cards. Until your next turn, instant, sorcery, and planeswalker spells that player casts cost {2} less to cast.\n[−8]: Target player gets an emblem with \"Whenever you cast an instant or sorcery spell, copy it. You may choose new targets for the copy.\"";
const DRAW: &str = "Draw a card.";

fn emblems(runner: &GameRunner) -> Vec<(PlayerId, PlayerId)> {
    let state = runner.state();
    state
        .objects
        .values()
        .filter(|object| object.is_emblem && object.zone == Zone::Command)
        .map(|object| (object.owner, object.controller))
        .collect()
}

/// Uses the last ability of a planeswalker with exactly 8 loyalty at `target`: it is gone then.
fn minus_eight(runner: &mut GameRunner, walker: ObjectId, index: usize, target: PlayerId) {
    runner
        .activate(walker, index)
        .target_player(target)
        .resolve();
    assert_eq!(runner.state().objects[&walker].zone, Zone::Graveyard);
    assert_eq!(emblems(runner), [(target, target)]);
}

#[test]
fn the_opponent_loses_two_whenever_anybody_draws() {
    let mut scenario = GameScenario::new_n_player(3, 7);
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1, PlayerId(2)] {
        scenario.with_library_top(player, &["Notes", "Notes", "Notes"]);
    }
    let walker = scenario
        .add_planeswalker_from_oracle(P0, "Ob Nixilis Reignited", "Nixilis", 8, OB_NIXILIS)
        .id();
    let draw = scenario
        .add_spell_to_hand_from_oracle(P0, "Glimpse", false, DRAW)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    minus_eight(&mut runner, walker, 2, P1);
    let lives = |runner: &GameRunner| [P0, P1, PlayerId(2)].map(|player| runner.life(player));
    let start = lives(&runner);
    runner.cast(draw).commit();
    runner.advance_until_stack_empty();
    assert_eq!(lives(&runner), [start[0], start[1] - 2, start[2]]);

    // P1's own draw in the next turn costs P1 two life, too.
    for _ in 0..60 {
        let state = runner.state();
        if state.active_player == P1 && state.phase == Phase::PreCombatMain {
            break;
        }
        match state.waiting_for.clone() {
            WaitingFor::DeclareAttackers { .. } => {
                runner.declare_attackers(&[]).unwrap();
            }
            _ => {
                runner.act(GameAction::PassPriority).unwrap();
            }
        }
    }
    assert_eq!(runner.state().active_player, P1);
    assert_eq!(lives(&runner), [start[0], start[1] - 4, start[2]]);
}

#[test]
fn attackers_against_the_opponent_grow() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let walker = scenario
        .add_planeswalker_from_oracle(P0, "Garruk, Apex Predator", "Garruk", 8, GARRUK)
        .id();
    let bear = scenario.add_creature(P0, "Bear", 2, 2).id();
    let mut runner = scenario.build();
    minus_eight(&mut runner, walker, 3, P1);
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(bear, AttackTarget::Player(P1))])
        .unwrap();
    runner.advance_until_stack_empty();
    let attacker = &runner.state().objects[&bear];
    assert_eq!(attacker.power(Reader::Outside), Some(7));
    assert_eq!(attacker.toughness(Reader::Outside), Some(7));
    assert!(has_keyword(attacker, &Keyword::Trample));
}

#[test]
fn whoever_is_targeted_copies_their_spells() {
    let mut scenario = GameScenario::new();
    scenario
        .at_phase(Phase::PreCombatMain)
        .with_library_top(P0, &["Notes", "Notes", "Notes"]);
    let walker = scenario
        .add_planeswalker_from_oracle(P0, "Will Kenrith", "Will", 8, WILL)
        .id();
    let draw = scenario
        .add_spell_to_hand_from_oracle(P0, "Glimpse", false, DRAW)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.activate(walker, 2).target_player(P0).resolve();
    assert_eq!(emblems(&runner), [(P0, P0)]);
    runner.cast(draw).commit();
    runner.advance_until_stack_empty();
    assert_eq!(
        runner.state().players[0].hand.len(),
        2,
        "the spell and its copy"
    );
}

#[test]
fn only_an_opponent_can_get_the_bad_one() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let walker = scenario
        .add_planeswalker_from_oracle(P0, "Ob Nixilis Reignited", "Nixilis", 8, OB_NIXILIS)
        .id();
    let mut runner = scenario.build();
    runner
        .act(GameAction::ActivateAbility {
            source_id: walker,
            ability_index: 2,
            payment_mode: Default::default(),
        })
        .unwrap();
    if let WaitingFor::TargetSelection { target_slots, .. } = runner.state().waiting_for.clone() {
        assert_eq!(
            target_slots[0].legal_targets,
            [TargetRef::Player(P1)],
            "the caster isn't offered"
        );
        runner
            .act(GameAction::SelectTargets {
                targets: vec![TargetRef::Player(P1)],
            })
            .unwrap();
    }
    runner.advance_until_stack_empty();
    assert_eq!(emblems(&runner), [(P1, P1)]);
}
