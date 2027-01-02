//! CR 610.3a + CR 702.26a: "phases out until ~ leaves the battlefield". When the source has left
//! before the ability resolves, nothing phases out (rulings of Oubliette and The Moment). While it
//! stays, the creature doesn't phase in at its controller's untap step.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const OUBLIETTE: &str = "When this enchantment enters, target creature phases out until this enchantment leaves the battlefield. Tap that creature as it phases in this way. (Auras and Equipment phase out with it. While permanents are phased out, they're treated as though they don't exist.)";
const THE_MOMENT: &str = "At the beginning of your upkeep, put a time counter on The Moment.\n{2}, {T}: Untap target creature you control. It phases out until The Moment leaves the battlefield.\n{3}, {T}: Destroy each nonland permanent with mana value less than or equal to the number of time counters on The Moment. Then sacrifice The Moment. Activate only as a sorcery.";
const SLIP_OUT_THE_BACK: &str = "Put a +1/+1 counter on target creature. It phases out.";
const DISENCHANT: &str = "Destroy target artifact or enchantment.";

fn board() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Library Card"; 8]);
    }
    scenario
}

fn disenchant(scenario: &mut GameScenario) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, "Disenchant", true, DISENCHANT)
        .with_mana_cost(ManaCost::generic(0))
        .id()
}

fn slip_out(scenario: &mut GameScenario) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, "Slip Out the Back", true, SLIP_OUT_THE_BACK)
        .with_mana_cost(ManaCost::generic(0))
        .id()
}

/// Nothing holds the creature: phased out by another card, it comes back in the next untap step of
/// its controller, that many turns from now.
fn slips_out_and_comes_back(runner: &mut GameRunner, creature: ObjectId, turns: usize) {
    let hand = &runner.state().players[0].hand;
    let slip = *hand
        .iter()
        .find(|id| runner.state().objects[*id].name == "Slip Out the Back")
        .expect("in P0's hand");
    runner.cast(slip).target_object(creature).resolve();
    assert!(gone_and_tapped(runner, creature).0);
    for _ in 0..turns {
        next_turn(runner);
    }
    assert!(!gone_and_tapped(runner, creature).0, "it phases in again");
}

/// The creature is out of the game for now, and whether it is tapped.
fn gone_and_tapped(runner: &GameRunner, creature: ObjectId) -> (bool, bool) {
    let object = &runner.state().objects[&creature];
    (object.is_phased_out(), object.tapped)
}

/// Goes on without attacks until the next turn begins.
fn next_turn(runner: &mut GameRunner) {
    let turn = runner.state().turn_number;
    for _ in 0..60 {
        if runner.state().turn_number > turn && runner.state().phase == Phase::PreCombatMain {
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
    panic!("no next turn: {:?}", runner.state().waiting_for);
}

fn oubliette_on_a_creature(respond: bool) -> (GameRunner, ObjectId, ObjectId, ObjectId) {
    let mut scenario = board();
    let giant = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let oubliette = scenario
        .add_enchantment_to_hand_from_oracle(P0, "Oubliette", OUBLIETTE)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let disenchant = disenchant(&mut scenario);
    slip_out(&mut scenario);
    let mut runner = scenario.build();
    runner.cast(oubliette).commit();
    runner.pass_both_players();
    assert_eq!(runner.state().stack.len(), 1, "the Giant is the target");
    if respond {
        runner.cast(disenchant).target_object(oubliette).commit();
        runner.pass_both_players();
        assert_eq!(runner.state().objects[&oubliette].zone, Zone::Graveyard);
    }
    runner.advance_until_stack_empty();
    (runner, giant, oubliette, disenchant)
}

#[test]
fn oubliette_destroyed_in_response_takes_nothing_away() {
    let (mut runner, giant, _, _) = oubliette_on_a_creature(true);
    assert_eq!(gone_and_tapped(&runner, giant), (false, false));
    slips_out_and_comes_back(&mut runner, giant, 1);
}

#[test]
fn oubliette_gives_the_creature_back_tapped() {
    let (mut runner, giant, oubliette, disenchant) = oubliette_on_a_creature(false);
    assert!(gone_and_tapped(&runner, giant).0);
    runner.cast(disenchant).target_object(oubliette).resolve();
    runner.advance_until_stack_empty();
    assert_eq!(gone_and_tapped(&runner, giant), (false, true));
}

fn the_moment_on_a_tapped_creature(respond: bool) -> (GameRunner, ObjectId, ObjectId, ObjectId) {
    let mut scenario = board();
    let bears = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let moment = scenario
        .add_artifact_from_oracle(P0, "The Moment", THE_MOMENT)
        .id();
    let disenchant = disenchant(&mut scenario);
    slip_out(&mut scenario);
    scenario.with_mana_pool(
        P0,
        vec![ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]); 2],
    );
    let mut runner = scenario.build();
    runner.state_mut().objects.get_mut(&bears).unwrap().tapped = true;
    runner
        .act(GameAction::ActivateAbility {
            source_id: moment,
            ability_index: 0,
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("P0 activates The Moment");
    while runner.state().stack.is_empty() {
        let action = match runner.state().waiting_for {
            WaitingFor::TargetSelection { .. } => GameAction::ChooseTarget {
                target: Some(TargetRef::Object(bears)),
            },
            WaitingFor::ManaPayment { .. } => GameAction::PassPriority,
            ref other => panic!("unexpected prompt: {other:?}"),
        };
        runner.act(action).expect("the ability is announced");
    }
    if respond {
        runner.cast(disenchant).target_object(moment).commit();
        runner.pass_both_players();
        assert_eq!(runner.state().objects[&moment].zone, Zone::Graveyard);
    }
    runner.advance_until_stack_empty();
    (runner, bears, moment, disenchant)
}

/// Ruling: "the target creature will be untapped, but won't phase out."
#[test]
fn the_moment_destroyed_in_response_only_untaps() {
    let (mut runner, bears, _, _) = the_moment_on_a_tapped_creature(true);
    assert_eq!(gone_and_tapped(&runner, bears), (false, false));
    slips_out_and_comes_back(&mut runner, bears, 2);
}

#[test]
fn the_moment_keeps_the_creature_away_until_it_leaves() {
    let (mut runner, bears, moment, disenchant) = the_moment_on_a_tapped_creature(false);
    assert!(gone_and_tapped(&runner, bears).0);
    for _ in 0..2 {
        next_turn(&mut runner);
        assert!(gone_and_tapped(&runner, bears).0, "still away");
    }
    assert_eq!(runner.state().active_player, P0);
    runner.cast(disenchant).target_object(moment).resolve();
    runner.advance_until_stack_empty();
    assert_eq!(gone_and_tapped(&runner, bears), (false, false));
}
