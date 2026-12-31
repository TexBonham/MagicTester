//! The cards exiled for an escape cost stay in exile. An Aura that was cast that way gave the last
//! of them back to its owner's hand when it left the battlefield; nothing on the card says so.

use engine::game::scenario::{GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::types::mana::{ManaColor, ManaCost};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{cast, power_toughness, zone, Answers};
use crate::support::shared_card_db;

const DEMYSTIFY: &str = "Destroy target enchantment.";
const UNSUMMON: &str = "Return target creature to its owner's hand.";

#[test]
fn sentinels_eyes_give_back_no_card_when_they_leave() {
    // The Aura is destroyed, or put into the graveyard because its creature is gone.
    for destroyed in [true, false] {
        let db = shared_card_db().expect("card fixture");
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        scenario.add_basic_land(P0, ManaColor::White);
        let bear = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
        let eyes = scenario.add_real_card(P0, "Sentinel's Eyes", Zone::Graveyard, db);
        let exiled = [
            scenario
                .add_creature_to_graveyard(P0, "Hill Giant", 3, 3)
                .id(),
            scenario.add_spell_to_graveyard(P0, "Shock", true).id(),
        ];
        let (name, text) = if destroyed {
            ("Demystify", DEMYSTIFY)
        } else {
            ("Unsummon", UNSUMMON)
        };
        let answer = scenario
            .add_spell_to_hand_from_oracle(P0, name, true, text)
            .with_mana_cost(ManaCost::zero())
            .id();
        let mut runner = scenario.build();

        let mut answers = Answers::targeting(&[bear]);
        answers.picks = exiled.to_vec();
        cast(&mut runner, eyes, &mut answers);
        assert_eq!(zone(&runner, eyes), Zone::Battlefield);
        assert_eq!(power_toughness(&runner, bear), (3, 3));
        assert_eq!(exiled.map(|id| zone(&runner, id)), [Zone::Exile; 2]);

        let target = if destroyed { eyes } else { bear };
        cast(&mut runner, answer, &mut Answers::targeting(&[target]));
        assert_eq!(zone(&runner, eyes), Zone::Graveyard);
        assert_eq!(exiled.map(|id| zone(&runner, id)), [Zone::Exile; 2]);
        assert!(runner.state().players[0].hand.is_empty());
    }
}
