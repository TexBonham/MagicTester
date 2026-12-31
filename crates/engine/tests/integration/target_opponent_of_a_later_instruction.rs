//! "… creatures target opponent controls" as a later instruction of a spell: only opponents can
//! be chosen, whatever the first instruction aims at.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const QUICK_DRAW: &str = "Target creature you control gets +1/+1 and gains first strike until end of turn. Creatures target opponent controls lose first strike and double strike until end of turn.";
const SEISMIC_WAVE: &str = "Seismic Wave deals 2 damage to any target and 1 damage to each nonartifact creature target opponent controls.";
const REINS_OF_POWER: &str = "Untap all creatures you control and all creatures target opponent controls. You and that opponent each gain control of all creatures the other controls until end of turn. Those creatures gain haste until end of turn.";
const TWISTED_FATES: &str = "Destroy target nonland permanent. Put a +1/+1 counter on each creature target player controls.";
const P2: PlayerId = PlayerId(2);

/// Three players with a creature each; player 0 casts the spell.
fn table(name: &str, instant: bool, text: &str) -> (GameRunner, [ObjectId; 3]) {
    let mut scenario = GameScenario::new_n_player(3, 42);
    scenario.at_phase(Phase::PreCombatMain);
    let creatures = [P0, P1, P2].map(|player| {
        scenario
            .add_creature(player, "Fencing Ace", 1, 1)
            .with_keyword(Keyword::DoubleStrike)
            .id()
    });
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, name, instant, text)
        .id();
    let mut runner = scenario.build();
    let card_id = runner.state().objects[&spell].card_id;
    runner
        .act(GameAction::CastSpell {
            object_id: spell,
            card_id,
            targets: vec![],
            payment_mode: CastPaymentMode::Auto,
        })
        .unwrap();
    (runner, creatures)
}

/// The players offered for the slot that is asked now.
fn offered_players(runner: &GameRunner) -> Vec<PlayerId> {
    let WaitingFor::TargetSelection {
        target_slots,
        selection,
        ..
    } = &runner.state().waiting_for
    else {
        panic!("a target is asked for: {:?}", runner.state().waiting_for);
    };
    let legal = if selection.current_legal_targets.is_empty() {
        &target_slots[selection.current_slot].legal_targets
    } else {
        &selection.current_legal_targets
    };
    legal
        .iter()
        .filter_map(|target| match target {
            TargetRef::Player(player) => Some(*player),
            TargetRef::Object(_) => None,
        })
        .collect()
}

fn choose(runner: &mut GameRunner, target: TargetRef) {
    runner
        .act(GameAction::ChooseTarget {
            target: Some(target),
        })
        .unwrap();
}

#[test]
fn after_a_creature_of_mine_only_opponents_are_offered() {
    let (mut runner, [mine, theirs, others]) = table("Quick Draw", true, QUICK_DRAW);
    choose(&mut runner, TargetRef::Object(mine));
    assert_eq!(offered_players(&runner), [P1, P2]);
    choose(&mut runner, TargetRef::Player(P2));
    runner.advance_until_stack_empty();
    let has = |id| runner.state().objects[&id].has_keyword(&Keyword::DoubleStrike);
    assert!(has(mine) && has(theirs) && !has(others));
}

#[test]
fn after_any_target_only_opponents_are_offered() {
    let (mut runner, [mine, theirs, others]) = table("Seismic Wave", true, SEISMIC_WAVE);
    assert_eq!(offered_players(&runner), [P0, P1, P2]);
    choose(&mut runner, TargetRef::Player(P1));
    assert_eq!(offered_players(&runner), [P1, P2]);
    choose(&mut runner, TargetRef::Player(P2));
    runner.advance_until_stack_empty();
    let zone = |id| runner.state().objects[&id].zone;
    assert_eq!(
        [mine, theirs, others].map(zone),
        [Zone::Battlefield, Zone::Battlefield, Zone::Graveyard]
    );
    assert_eq!(runner.life(P1), 18);
}

#[test]
fn an_untap_of_mine_and_theirs_asks_for_an_opponent() {
    let (runner, _) = table("Reins of Power", true, REINS_OF_POWER);
    assert_eq!(offered_players(&runner), [P1, P2]);
}

#[test]
fn a_target_player_is_still_anyone() {
    let (mut runner, [_, theirs, _]) = table("Twisted Fates", false, TWISTED_FATES);
    choose(&mut runner, TargetRef::Object(theirs));
    assert_eq!(offered_players(&runner), [P0, P1, P2]);
}
