//! CR 608.2c + CR 609.3: "You may put a creature card from your hand onto the battlefield.
//! Return it at the beginning of the next end step": when nothing was put, "it" is nothing. The
//! creature whose ability this is stays (Hellkite Courser; Ilharg, the Raze-Boar).

use engine::game::combat::AttackTarget;
use engine::game::keywords::has_keyword;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const HELLKITE_COURSER: &str = "Flying\nWhen this creature enters, you may put a commander you own from the command zone onto the battlefield. It gains haste. Return it to the command zone at the beginning of the next end step.";
const ILHARG: &str = "Trample\nWhenever Ilharg attacks, you may put a creature card from your hand onto the battlefield tapped and attacking. Return that creature to your hand at the beginning of the next end step.\nWhen Ilharg dies or is put into exile from the battlefield, you may put it into its owner's library third from the top.";

fn zone(runner: &GameRunner, id: ObjectId) -> Zone {
    runner.state().objects[&id].zone
}

/// Answers a "may" that is open. Returns whether there was one.
fn answer(runner: &mut GameRunner, accept: bool) -> bool {
    let open = matches!(
        runner.state().waiting_for,
        WaitingFor::OptionalEffectChoice { player: P0, .. }
    );
    if open {
        runner
            .act(GameAction::DecideOptionalEffect { accept })
            .expect("the offer is answered");
        runner.advance_until_stack_empty();
    }
    open
}

/// Goes on without attackers until the end step's abilities have resolved.
fn through_the_end_step(runner: &mut GameRunner) {
    for _ in 0..80 {
        if runner.state().phase == Phase::End && runner.state().stack.is_empty() {
            return;
        }
        let action = match runner.state().waiting_for {
            WaitingFor::DeclareAttackers { .. } => GameAction::DeclareAttackers {
                attacks: vec![],
                bands: vec![],
            },
            _ => GameAction::PassPriority,
        };
        runner.act(action).expect("the turn goes on");
    }
    panic!("no end step: {:?}", runner.state().waiting_for);
}

/// P0 casts Hellkite Courser with their commander in the command zone or on the battlefield.
fn courser(commander_waits: bool, accept: bool) -> (GameRunner, ObjectId, ObjectId, bool) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let commander = scenario.add_creature(P0, "Test Commander", 3, 3).id();
    if commander_waits {
        scenario.with_commander(commander);
    }
    let courser = scenario
        .add_creature_to_hand_from_oracle(P0, "Hellkite Courser", 6, 5, HELLKITE_COURSER)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    let object = runner.state_mut().objects.get_mut(&commander);
    object.expect("the commander").is_commander = true;
    runner.cast(courser).commit();
    runner.advance_until_stack_empty();
    let asked = answer(&mut runner, accept);
    (runner, courser, commander, asked)
}

#[test]
fn hellkite_courser_stays_when_no_commander_came() {
    for (commander_waits, accept) in [(false, true), (true, false)] {
        let (mut runner, courser, commander, asked) = courser(commander_waits, accept);
        assert_eq!(asked, commander_waits);
        let commander_zone = if commander_waits {
            Zone::Command
        } else {
            Zone::Battlefield
        };
        assert_eq!(zone(&runner, commander), commander_zone);
        assert!(!has_keyword(
            &runner.state().objects[&courser],
            &Keyword::Haste
        ));
        through_the_end_step(&mut runner);
        assert_eq!(zone(&runner, courser), Zone::Battlefield);
        assert_eq!(zone(&runner, commander), commander_zone);
    }
}

#[test]
fn hellkite_courser_brings_the_commander_for_a_turn() {
    let (mut runner, courser, commander, asked) = courser(true, true);
    assert!(asked);
    assert_eq!(zone(&runner, commander), Zone::Battlefield);
    assert!(has_keyword(
        &runner.state().objects[&commander],
        &Keyword::Haste
    ));
    through_the_end_step(&mut runner);
    assert_eq!(zone(&runner, commander), Zone::Command);
    assert_eq!(zone(&runner, courser), Zone::Battlefield);
}

/// Ilharg attacks; P0 has a creature card in hand or not and puts it or doesn't.
fn ilharg(in_hand: bool, accept: bool) -> (Zone, Option<(Zone, Zone)>) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let ilharg = scenario
        .add_creature_from_oracle(P0, "Ilharg, the Raze-Boar", 6, 6, ILHARG)
        .id();
    let card = in_hand.then(|| {
        scenario
            .add_creature_to_hand(P0, "Grizzly Bears", 2, 2)
            .id()
    });
    let mut runner = scenario.build();
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(ilharg, AttackTarget::Player(P1))])
        .expect("Ilharg attacks");
    runner.advance_until_stack_empty();
    assert_eq!(answer(&mut runner, accept), in_hand);
    let in_combat = card.map(|card| zone(&runner, card));
    through_the_end_step(&mut runner);
    let at_the_end = card.map(|card| zone(&runner, card));
    (zone(&runner, ilharg), in_combat.zip(at_the_end))
}

#[test]
fn ilharg_stays_when_no_creature_came() {
    assert_eq!(ilharg(false, true), (Zone::Battlefield, None));
    assert_eq!(
        ilharg(true, false),
        (Zone::Battlefield, Some((Zone::Hand, Zone::Hand)))
    );
    assert_eq!(
        ilharg(true, true),
        (Zone::Battlefield, Some((Zone::Battlefield, Zone::Hand)))
    );
}
