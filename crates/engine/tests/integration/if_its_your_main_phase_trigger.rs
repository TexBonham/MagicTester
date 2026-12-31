//! CR 603.4 + CR 505.1: "When ~ enters, if it's your main phase, there is an additional combat
//! phase ..." doesn't trigger in any other phase, so nothing of it happens, the sentences behind
//! the first one included (All-Out Assault).

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const ALL_OUT_ASSAULT: &str = "Creatures you control get +1/+1 and have deathtouch.\nWhen this enchantment enters, if it's your main phase, there is an additional combat phase after this phase followed by an additional main phase. When you next attack this turn, untap each creature you control.";
/// No printed card: the "if" behind another event, with a second sentence.
const WATCHER: &str = "Whenever another creature you control enters, if it's your main phase, you gain 1 life. You gain 2 life.";
const LEYLINE_OF_ANTICIPATION: &str = "If this card is in your opening hand, you may begin the game with it on the battlefield.\nYou may cast spells as though they had flash.";

/// P0's spell resolves; how many abilities trigger.
fn resolve_spell(runner: &mut GameRunner, spell: ObjectId) -> usize {
    runner.cast(spell).commit();
    runner.pass_both_players();
    assert_eq!(runner.state().objects[&spell].zone, Zone::Battlefield);
    runner.state().stack.len()
}

/// P0 casts All-Out Assault in `phase` and attacks with a creature in the next combat. Returns
/// how often it triggered and whether the attacker was untapped by it.
fn assault(phase: Phase) -> (usize, bool, GameRunner) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(phase);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Library Card"; 4]);
    }
    scenario.add_enchantment_from_oracle(P0, "Leyline of Anticipation", LEYLINE_OF_ANTICIPATION);
    let bears = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let assault = scenario
        .add_enchantment_to_hand_from_oracle(P0, "All-Out Assault", ALL_OUT_ASSAULT)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    let triggered = resolve_spell(&mut runner, assault);
    runner.advance_until_stack_empty();
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(bears, AttackTarget::Player(P1))])
        .expect("the Bears attack");
    runner.advance_until_stack_empty();
    let untapped = !runner.state().objects[&bears].tapped;
    (triggered, untapped, runner)
}

#[test]
fn all_out_assault_in_the_main_phase_adds_a_combat_and_untaps() {
    let (triggered, untapped, _) = assault(Phase::PreCombatMain);
    assert_eq!((triggered, untapped), (1, true));
}

#[test]
fn all_out_assault_in_the_upkeep_does_nothing() {
    let (triggered, untapped, runner) = assault(Phase::Upkeep);
    assert_eq!((triggered, untapped), (0, false));
    assert!(runner.state().extra_phases.is_empty());
}

/// P0 casts a creature in `phase` beside one that has the same "if" behind another event: how
/// often that triggers, and the life gained.
fn arrival(phase: Phase) -> (usize, usize) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(phase);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Library Card"; 4]);
    }
    scenario.add_enchantment_from_oracle(P0, "Leyline of Anticipation", LEYLINE_OF_ANTICIPATION);
    scenario.add_creature_from_oracle(P0, "Watcher", 2, 2, WATCHER);
    let bears = scenario
        .add_creature_to_hand(P0, "Grizzly Bears", 2, 2)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    let life = runner.life(P0);
    let triggered = resolve_spell(&mut runner, bears);
    runner.advance_until_stack_empty();
    (
        triggered,
        usize::try_from(runner.life(P0) - life).expect("P0 loses no life"),
    )
}

/// The sentence behind the first one belongs to the same ability.
#[test]
fn an_arrival_counts_only_in_your_main_phase() {
    assert_eq!(arrival(Phase::PreCombatMain), (1, 3));
    assert_eq!(arrival(Phase::Upkeep), (0, 0));
}
