//! "If an opponent cast three or more spells this turn": one opponent has to have cast them all.
//! Ruling on Mindbreak Trap: "Three opponents each casting a single spell won't work".

use engine::ai_support::legal_actions;
use engine::game::scenario::{GameRunner, GameScenario, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaCostShard, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const FOG: &str = "Prevent all combat damage that would be dealt this turn.";
const MINDBREAK_TRAP: &str = "If an opponent cast three or more spells this turn, you may pay {0} rather than pay this spell's mana cost.\nExile any number of target spells.";
const ERTAIS_SCORN: &str = "This spell costs {U} less to cast if an opponent cast two or more spells this turn.\nCounter target spell.";

/// Four players; the others cast their Fogs in turn order, `fogs[seat]` of them, and player 1 is
/// asked last. Returns player 1's card and the Fogs on the stack.
fn table(
    card: (&str, &str, ManaCost),
    mana: usize,
    fogs: [usize; 4],
) -> (GameRunner, ObjectId, Vec<ObjectId>) {
    let mut scenario = GameScenario::new_n_player(4, 42);
    scenario.at_phase(Phase::PreCombatMain);
    let (name, text, cost) = card;
    let answer = scenario
        .add_spell_to_hand_from_oracle(P1, name, true, text)
        .with_mana_cost(cost)
        .id();
    scenario.with_mana_pool(
        P1,
        vec![ManaUnit::new(ManaType::Blue, ObjectId(0), false, vec![]); mana],
    );
    let mut in_hand: Vec<(PlayerId, ObjectId)> = Vec::new();
    for (seat, count) in fogs.into_iter().enumerate() {
        for _ in 0..count {
            let player = PlayerId(seat as u8);
            let fog = scenario
                .add_spell_to_hand_from_oracle(player, "Fog", true, FOG)
                .id();
            in_hand.push((player, fog));
        }
    }
    let mut runner = scenario.build();
    let mut cast = Vec::new();
    for (player, fog) in in_hand {
        pass_to(&mut runner, player);
        runner.cast(fog).commit();
        cast.push(fog);
    }
    pass_to(&mut runner, P1);
    assert_eq!(runner.state().stack.len(), cast.len());
    (runner, answer, cast)
}

fn pass_to(runner: &mut GameRunner, player: PlayerId) {
    for _ in 0..4 {
        match runner.state().waiting_for {
            WaitingFor::Priority { player: asked } if asked == player => return,
            _ => runner.act(GameAction::PassPriority).unwrap(),
        };
    }
    panic!("{player:?} is never asked");
}

fn can_cast(runner: &GameRunner, card: ObjectId) -> bool {
    legal_actions(runner.state()).iter().any(
        |action| matches!(action, GameAction::CastSpell { object_id, .. } if *object_id == card),
    )
}

fn mindbreak_trap() -> (&'static str, &'static str, ManaCost) {
    let cost = ManaCost::Cost {
        shards: vec![ManaCostShard::Blue; 2],
        generic: 2,
    };
    ("Mindbreak Trap", MINDBREAK_TRAP, cost)
}

fn ertais_scorn() -> (&'static str, &'static str, ManaCost) {
    let cost = ManaCost::Cost {
        shards: vec![ManaCostShard::Blue; 2],
        generic: 1,
    };
    ("Ertai's Scorn", ERTAIS_SCORN, cost)
}

#[test]
fn three_opponents_with_one_spell_each_dont_open_the_trap() {
    let (runner, trap, _) = table(mindbreak_trap(), 0, [1, 0, 1, 1]);
    assert!(!can_cast(&runner, trap));
    // It is the condition that is missing, not the target.
    let (runner, trap, _) = table(mindbreak_trap(), 4, [1, 0, 1, 1]);
    assert!(can_cast(&runner, trap));
}

#[test]
fn one_opponent_with_three_spells_opens_the_trap() {
    let (mut runner, trap, fogs) = table(mindbreak_trap(), 0, [0, 0, 3, 0]);
    assert!(can_cast(&runner, trap));
    let outcome = runner
        .cast(trap)
        .accept_optional()
        .target_objects(&fogs)
        .resolve();
    outcome.assert_zone(&fogs, Zone::Exile);
    outcome.assert_zone(&[trap], Zone::Graveyard);
}

#[test]
fn my_own_spells_dont_count() {
    let (runner, trap, _) = table(mindbreak_trap(), 0, [2, 3, 0, 0]);
    assert!(!can_cast(&runner, trap));
}

#[test]
fn a_cost_reduction_asks_for_one_opponent_too() {
    let (runner, scorn, _) = table(ertais_scorn(), 2, [1, 0, 0, 1]);
    assert!(!can_cast(&runner, scorn));
    let (runner, scorn, _) = table(ertais_scorn(), 2, [2, 0, 0, 0]);
    assert!(can_cast(&runner, scorn));
}
