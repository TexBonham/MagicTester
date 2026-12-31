//! CR 505.1a: "At the beginning of your second main phase" is one phase of the turn. Ruling for
//! every survival card: "They won't trigger during your third, fourth, or other additional main
//! phases in a single turn" (Kona, Ninja Pizza). "Each of your postcombat main phases" (Neheb)
//! triggers in all of them.

use std::collections::BTreeSet;

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::events::GameEvent;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const NINJA_PIZZA: &str = "Foods you control have \"{T}, Sacrifice this artifact: Add one mana of any color.\"\nAt the beginning of your second main phase, create a Food token. (It's an artifact with \"{2}, {T}, Sacrifice this token: You gain 3 life.\")";
const KONA: &str = "Survival — At the beginning of your second main phase, if Kona is tapped, you may put a permanent card from your hand onto the battlefield.";
const NEHEB: &str = "Afflict 3 (Whenever this creature becomes blocked, defending player loses 3 life.)\nAt the beginning of each of your postcombat main phases, add {R} for each 1 life your opponents have lost this turn.";
const RELENTLESS_ASSAULT: &str = "Untap all creatures that attacked this turn. After this main phase, there is an additional combat phase followed by an additional main phase.";

/// P0's turn from its first main phase to its end, with `assaults` additional combat and main
/// phases and `source` tapped or not. Returns how often the ability of `source` came onto the
/// stack, and the number of main phases.
fn play_the_turn(
    mut scenario: GameScenario,
    source: ObjectId,
    tapped: bool,
    assaults: usize,
) -> (usize, usize, GameRunner) {
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Library Card"; 4]);
    }
    let assaults: Vec<ObjectId> = (0..assaults)
        .map(|_| {
            scenario
                .add_spell_to_hand_from_oracle(P0, "Relentless Assault", false, RELENTLESS_ASSAULT)
                .with_mana_cost(ManaCost::generic(0))
                .id()
        })
        .collect();
    let mut runner = scenario.build();
    for assault in assaults {
        runner.cast(assault).resolve();
    }
    let object = runner.state_mut().objects.get_mut(&source);
    object.expect("the source").tapped = tapped;

    let mut triggers = BTreeSet::new();
    let mut main_phases = 1;
    for _ in 0..300 {
        if runner.state().active_player == P1 {
            return (triggers.len(), main_phases, runner);
        }
        let stack = &runner.state().stack;
        let of_source = stack.iter().filter(|entry| entry.source_id == source);
        triggers.extend(of_source.map(|entry| entry.id));
        let action = match runner.state().waiting_for.clone() {
            WaitingFor::DeclareAttackers { .. } => GameAction::DeclareAttackers {
                attacks: vec![],
                bands: vec![],
            },
            WaitingFor::OptionalEffectChoice { .. } => {
                GameAction::DecideOptionalEffect { accept: true }
            }
            WaitingFor::EffectZoneChoice { cards, .. } => GameAction::SelectCards {
                cards: vec![cards[0]],
            },
            _ => GameAction::PassPriority,
        };
        let result = runner.act(action).expect("the turn goes on");
        main_phases += result
            .events
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    GameEvent::PhaseChanged {
                        phase: Phase::PostCombatMain
                    }
                )
            })
            .count();
    }
    panic!("the turn didn't end: {:?}", runner.state().waiting_for);
}

fn board() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario
}

fn foods(runner: &GameRunner) -> usize {
    let state = runner.state();
    state
        .battlefield
        .iter()
        .filter(|id| state.objects[*id].name == "Food")
        .count()
}

#[test]
fn ninja_pizza_makes_one_food_a_turn() {
    for assaults in [0, 1, 2] {
        let mut scenario = board();
        let pizza = scenario
            .add_enchantment_from_oracle(P0, "Ninja Pizza", NINJA_PIZZA)
            .id();
        let (triggers, main_phases, runner) = play_the_turn(scenario, pizza, false, assaults);
        assert_eq!(main_phases, assaults + 2);
        assert_eq!((triggers, foods(&runner)), (1, 1), "{assaults} assaults");
    }
}

#[test]
fn kona_puts_one_permanent_a_turn() {
    let mut scenario = board();
    let kona = scenario
        .add_creature_from_oracle(P0, "Kona, Rescue Beastie", 4, 3, KONA)
        .id();
    let hand: Vec<ObjectId> = (0..2)
        .map(|_| {
            scenario
                .add_creature_to_hand(P0, "Grizzly Bears", 2, 2)
                .id()
        })
        .collect();
    let (triggers, main_phases, runner) = play_the_turn(scenario, kona, true, 1);
    assert_eq!((triggers, main_phases), (1, 3));
    let entered = hand
        .iter()
        .filter(|card| runner.state().objects[*card].zone == Zone::Battlefield)
        .count();
    assert_eq!(entered, 1);
}

#[test]
fn neheb_triggers_in_every_postcombat_main_phase() {
    let mut scenario = board();
    let neheb = scenario
        .add_creature_from_oracle(P0, "Neheb, the Eternal", 4, 6, NEHEB)
        .id();
    let (triggers, main_phases, _) = play_the_turn(scenario, neheb, false, 1);
    assert_eq!((triggers, main_phases), (2, 3));
}
