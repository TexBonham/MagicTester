//! CR 603.4 + CR 608.2h: an "if" that stands behind the effect of a triggered ability
//! ("its controller may draw a card if its power is greater than ...") belongs to that
//! effect. The ability triggers whatever the power is, and the power is compared once, as
//! the ability resolves.

use engine::game::combat::AttackTarget;
use engine::game::keywords::has_keyword;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::parser::parse_oracle_text;
use engine::types::ability::AbilityCondition;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;
use engine::types::PlayerId;

const SELVALA: &str = "Whenever another creature enters, its controller may draw a card if its power is greater than each other creature's power.\n{G}, {T}: Add X mana in any combination of colors, where X is the greatest power among creatures you control.";
const WITCH_MAW: &str = "Whenever you cast a spell, you may put two +1/+1 counters on this creature.\nWhenever this creature attacks, it gains trample until end of turn if its power is 10 or greater.";
const THE_HIPPODROME: &str = "All creatures get -5/-0.\nWhenever chaos ensues, you may destroy target creature if its power is 0 or less.";
const GIANT_GROWTH: &str = "Target creature gets +3/+3 until end of turn.";
const LAST_GASP: &str = "Target creature gets -3/-3 until end of turn.";
const MURDER: &str = "Destroy target creature.";

fn instant(scenario: &mut GameScenario, player: PlayerId, name: &str, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(player, name, true, text)
        .with_mana_cost(ManaCost::generic(0))
        .id()
}

/// Selvala (2/3) and a 3/3 on P0's side. P0 casts a creature with the given power, and an
/// instant on it while Selvala's trigger waits on the stack. Returns who is asked to draw.
fn selvala_asks(entering_power: i32, response: Option<(&str, &str)>) -> Option<PlayerId> {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_library_top(P0, &["Top Card", "Next Card"]);
    scenario
        .add_creature_from_oracle(P0, "Selvala, Heart of the Wilds", 2, 3, SELVALA)
        .as_legendary();
    scenario.add_creature(P0, "Hill Giant", 3, 3);
    let entering = scenario
        .add_creature_to_hand(P0, "Entering Creature", entering_power, 5)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let response = response.map(|(name, text)| instant(&mut scenario, P0, name, text));
    let mut runner = scenario.build();

    runner.cast(entering).commit();
    runner.pass_both_players();
    assert_eq!(runner.state().objects[&entering].zone, Zone::Battlefield);
    assert_eq!(
        runner.state().stack.len(),
        1,
        "another creature entered: the ability triggers whatever its power is"
    );
    if let Some(response) = response {
        runner.cast(response).target_object(entering).commit();
        runner.pass_both_players();
        assert_eq!(runner.state().stack.len(), 1, "the trigger still waits");
    }
    runner.pass_both_players();
    draw_question(&runner)
}

fn draw_question(runner: &GameRunner) -> Option<PlayerId> {
    match &runner.state().waiting_for {
        WaitingFor::OptionalEffectChoice { player, .. } => Some(*player),
        WaitingFor::Priority { .. } => {
            assert!(runner.state().stack.is_empty(), "the trigger resolved");
            None
        }
        other => panic!("unexpected prompt: {other:?}"),
    }
}

/// The 2/2 is smaller than the 3/3 when it enters and bigger when the trigger resolves.
#[test]
fn selvala_counts_what_grew_before_the_trigger_resolves() {
    assert_eq!(selvala_asks(2, None), None, "a 2-power beside a 3-power");
    assert_eq!(
        selvala_asks(2, Some(("Giant Growth", GIANT_GROWTH))),
        Some(P0),
        "it has power 5 as the trigger resolves"
    );
}

/// The 4-power creature is the biggest when it enters and no longer when the trigger resolves.
#[test]
fn selvala_counts_what_shrank_before_the_trigger_resolves() {
    assert_eq!(
        selvala_asks(4, None),
        Some(P0),
        "a 4-power beside a 3-power"
    );
    assert_eq!(
        selvala_asks(4, Some(("Last Gasp", LAST_GASP))),
        None,
        "it has power 1 as the trigger resolves"
    );
}

/// Ruling: a creature that has left is compared with the power it had when it left.
#[test]
fn selvala_uses_the_last_power_of_a_creature_that_left() {
    assert_eq!(selvala_asks(4, Some(("Murder", MURDER))), Some(P0));
    assert_eq!(selvala_asks(3, Some(("Murder", MURDER))), None, "a tie");
}

/// The creature's controller is asked and draws, not Selvala's.
#[test]
fn selvala_lets_the_creatures_controller_draw() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_library_top(P1, &["Top Card", "Next Card"]);
    scenario
        .add_creature_from_oracle(P0, "Selvala, Heart of the Wilds", 2, 3, SELVALA)
        .as_legendary();
    let entering = scenario
        .add_creature_to_hand(P1, "Entering Creature", 4, 4)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    runner.state_mut().active_player = P1;
    runner.state_mut().priority_player = P1;
    runner.state_mut().waiting_for = WaitingFor::Priority { player: P1 };

    runner.cast(entering).commit();
    runner.pass_both_players();
    runner.pass_both_players();
    assert_eq!(draw_question(&runner), Some(P1));
    runner
        .act(GameAction::DecideOptionalEffect { accept: true })
        .expect("the creature's controller draws");
    assert_eq!(runner.state().players[1].hand.len(), 1);
    assert_eq!(runner.state().players[0].hand.len(), 0);
}

/// Witch-Maw Nephilim attacks with the given power and gets +3/+3 before its trigger resolves.
fn witch_maw_tramples(counters: u32, grows: bool) -> bool {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let nephilim = scenario
        .add_creature_from_oracle(P0, "Witch-Maw Nephilim", 1, 1, WITCH_MAW)
        .with_plus_counters(counters)
        .id();
    // P1 casts it, so the first ability of the Nephilim stays out of the picture.
    let growth = instant(&mut scenario, P1, "Giant Growth", GIANT_GROWTH);
    let mut runner = scenario.build();

    runner.advance_to_combat();
    runner
        .declare_attackers(&[(nephilim, AttackTarget::Player(P1))])
        .expect("the Nephilim attacks");
    assert_eq!(
        runner.state().stack.len(),
        1,
        "it attacks: the ability triggers whatever its power is"
    );
    if grows {
        runner
            .act(GameAction::PassPriority)
            .expect("P0 passes to P1");
        runner.cast(growth).target_object(nephilim).commit();
        runner.pass_both_players();
    }
    runner.pass_both_players();
    assert!(runner.state().stack.is_empty(), "the trigger resolved");
    has_keyword(&runner.state().objects[&nephilim], &Keyword::Trample)
}

#[test]
fn witch_maw_nephilim_counts_its_power_as_the_trigger_resolves() {
    assert!(!witch_maw_tramples(7, false), "power 8 is too little");
    assert!(witch_maw_tramples(9, false), "power 10 is enough");
    assert!(witch_maw_tramples(7, true), "8 and 3 more are enough");
}

/// SHAPE: behind an instruction with a target, "its power" is the target's, checked on the
/// instruction. The trigger itself has no condition.
#[test]
fn a_targets_power_behind_the_effect_stays_on_the_effect() {
    let parsed = parse_oracle_text(
        THE_HIPPODROME,
        "The Hippodrome",
        &[],
        &["Plane".to_string()],
        &[],
    );
    let trigger = &parsed.triggers[0];
    assert_eq!(trigger.condition, None, "no condition on the trigger");
    let execute = trigger.execute.as_ref().expect("the trigger has an effect");
    assert!(
        matches!(
            execute.condition,
            Some(AbilityCondition::TargetMatchesFilter { .. })
        ),
        "the target's power is compared: {:?}",
        execute.condition
    );
}
