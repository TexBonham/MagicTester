//! "Remove one or more counters" as a cost removes one at least; without a counter the ability can't
//! be activated (Ooze Flux, Arcee, Rasputin, Simic Manipulator, Jetfire).

use engine::ai_support::legal_actions;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;

use crate::support::deck_play::{activate_until, Answers};

const OOZE_FLUX: &str = "{1}{G}, Remove one or more +1/+1 counters from among creatures you control: Create an X/X green Ooze creature token, where X is the number of +1/+1 counters removed this way.";
const ARCEE: &str = "First strike\n{1}, Remove one or more +1/+1 counters from Arcee: It deals that much damage to target creature.";
const RASPUTIN: &str = "{T}, Remove one or more dream counters from Rasputin: Add that much {C}.";

fn table() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for _ in 0..2 {
        scenario.add_basic_land(P0, ManaColor::Green);
    }
    scenario.add_creature(P1, "Hill Giant", 3, 3);
    scenario
}

fn offered(runner: &GameRunner, source: ObjectId) -> bool {
    legal_actions(runner.state()).iter().any(|action| {
        matches!(action, GameAction::ActivateAbility { source_id, .. } if *source_id == source)
    })
}

#[test]
fn an_x_of_counters_starts_at_one() {
    for (name, text) in [("Ooze Flux", OOZE_FLUX), ("Arcee, Sharpshooter", ARCEE)] {
        for counters in [0, 3] {
            let mut scenario = table();
            let source = scenario
                .add_creature_from_oracle(P0, name, 2, 2, text)
                .with_plus_counters(counters)
                .id();
            let mut runner = scenario.build();
            assert_eq!(offered(&runner, source), counters > 0, "{name}");
            if counters == 0 {
                continue;
            }
            let mut answers = Answers::default();
            activate_until(&mut runner, source, 0, "ChooseXValue", &mut answers);
            let WaitingFor::ChooseXValue { min, max, .. } = runner.state().waiting_for else {
                unreachable!("the prompt is open");
            };
            assert_eq!((min, max), (1, counters), "{name}");
        }
    }
}

#[test]
fn rasputin_adds_mana_for_one_counter_at_least() {
    for counters in [0, 2] {
        let mut scenario = table();
        let rasputin = scenario
            .add_creature_from_oracle(P0, "Rasputin, the Oneiromancer", 2, 4, RASPUTIN)
            .id();
        if counters > 0 {
            scenario.with_counter(
                rasputin,
                CounterType::Generic("dream".to_string()),
                counters,
            );
        }
        let mut runner = scenario.build();
        let action = GameAction::ActivateAbility {
            source_id: rasputin,
            ability_index: 0,
            payment_mode: CastPaymentMode::Auto,
        };
        assert_eq!(runner.act(action).is_ok(), counters > 0);
        if counters > 0 {
            let WaitingFor::PayAmountChoice { min, max, .. } = runner.state().waiting_for else {
                panic!("not {:?}", runner.state().waiting_for);
            };
            assert_eq!((min, max), (1, counters));
        }
    }
}
