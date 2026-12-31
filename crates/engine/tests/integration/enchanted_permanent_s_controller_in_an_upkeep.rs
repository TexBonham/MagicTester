//! Auras whose upkeep trigger speaks of the enchanted permanent and its controller: "it" is that
//! permanent (Soul Tithe), "that player" is its controller, also in my upkeep (Strangling Grasp).

use engine::game::effects::attach::attach_to;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::AbilityCost;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const SOUL_TITHE: &str = "Enchant nonland permanent\nAt the beginning of the upkeep of enchanted permanent's controller, that player sacrifices it unless they pay {X}, where X is its mana value.";
const STRANGLING_GRASP: &str = "Enchant creature or planeswalker an opponent controls\nAt the beginning of your upkeep, enchanted permanent's controller sacrifices a nonland permanent of their choice, then that player loses 1 life.";

/// My Aura on a creature of P1 with mana value 3; the upkeep of `player` begins.
fn upkeep_of(
    player: PlayerId,
    name: &str,
    text: &str,
    mana: usize,
) -> (GameRunner, ObjectId, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::Untap);
    let ogre = scenario
        .add_creature(P1, "Gray Ogre", 2, 2)
        .with_mana_cost(ManaCost::generic(3))
        .id();
    let aura = scenario
        .add_enchantment_from_oracle(P0, name, text)
        .with_subtypes(vec!["Aura"])
        .with_mana_cost(ManaCost::generic(2))
        .id();
    let colorless = ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]);
    scenario.with_mana_pool(P1, vec![colorless; mana]);
    let mut runner = scenario.build();
    attach_to(runner.state_mut(), aura, ogre);
    runner.state_mut().active_player = player;
    engine::game::triggers::process_triggers(
        runner.state_mut(),
        &[engine::types::events::GameEvent::PhaseChanged {
            phase: Phase::Upkeep,
        }],
    );
    runner.advance_until_stack_empty();
    (runner, ogre, aura)
}

#[test]
fn soul_tithe_takes_the_permanent_or_its_mana_value() {
    for pay in [false, true] {
        let (mut runner, ogre, aura) = upkeep_of(P1, "Soul Tithe", SOUL_TITHE, 3);
        let WaitingFor::UnlessPayment { player, cost, .. } = &runner.state().waiting_for else {
            panic!("P1 is asked to pay: {:?}", runner.state().waiting_for);
        };
        assert_eq!(*player, P1);
        assert_eq!(
            *cost,
            AbilityCost::Mana {
                cost: ManaCost::generic(3)
            },
            "the mana value of the enchanted permanent"
        );
        runner.act(GameAction::PayUnlessCost { pay }).unwrap();
        runner.advance_until_stack_empty();
        let zone = |id| runner.state().objects[&id].zone;
        let expected = if pay {
            Zone::Battlefield
        } else {
            Zone::Graveyard
        };
        assert_eq!([zone(ogre), zone(aura)], [expected; 2], "paid: {pay}");
    }
}

#[test]
fn strangling_grasp_strangles_the_opponent() {
    let (runner, ogre, _) = upkeep_of(P0, "Strangling Grasp", STRANGLING_GRASP, 0);
    assert_eq!(runner.state().objects[&ogre].zone, Zone::Graveyard);
    assert_eq!((runner.life(P0), runner.life(P1)), (20, 19));
}
