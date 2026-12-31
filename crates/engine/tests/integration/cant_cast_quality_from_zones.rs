//! "Players can't cast noncreature spells from graveyards or exile." (Soulless Jailer): the
//! quality of the spell and the zone it is cast from both count.

use engine::game::scenario::{GameScenario, P0, P1};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard, ManaType, ManaUnit};
use engine::types::phase::Phase;

use crate::support::deck_play::can_cast;

const SOULLESS_JAILER: &str = "Permanent cards in graveyards can't enter the battlefield.\nPlayers can't cast noncreature spells from graveyards or exile.";
const THINK_TWICE: &str = "Draw a card.\nFlashback {2}{U} (You may cast this card from your graveyard for its flashback cost. Then exile it.)";
const GRAVECRAWLER: &str = "This creature can't block.\nYou may cast this card from your graveyard as long as you control a Zombie.";

#[test]
fn soulless_jailer_stops_only_noncreature_spells_outside_the_hand() {
    for jailer in [false, true] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        if jailer {
            scenario.add_creature_from_oracle(P1, "Soulless Jailer", 0, 4, SOULLESS_JAILER);
        }
        let blue = ManaCost::Cost {
            shards: vec![ManaCostShard::Blue],
            generic: 1,
        };
        let in_hand = scenario
            .add_spell_to_hand_from_oracle(P0, "Think Twice", true, THINK_TWICE)
            .with_mana_cost(blue.clone())
            .id();
        let flashback = scenario
            .add_spell_to_graveyard(P0, "Think Twice", true)
            .from_oracle_text(THINK_TWICE)
            .with_mana_cost(blue)
            .id();
        scenario
            .add_creature(P0, "Walking Corpse", 2, 2)
            .with_subtypes(vec!["Zombie"]);
        let crawler = scenario
            .add_creature_to_graveyard(P0, "Gravecrawler", 2, 1)
            .from_oracle_text(GRAVECRAWLER)
            .with_mana_cost(ManaCost::Cost {
                shards: vec![ManaCostShard::Black],
                generic: 0,
            })
            .with_color(vec![ManaColor::Black])
            .id();
        let mut pool = vec![ManaUnit::new(ManaType::Blue, ObjectId(0), false, vec![]); 3];
        pool.push(ManaUnit::new(ManaType::Black, ObjectId(0), false, vec![]));
        scenario.with_mana_pool(P0, pool);
        let runner = scenario.build();

        assert!(can_cast(&runner, in_hand));
        assert!(can_cast(&runner, crawler));
        assert_eq!(can_cast(&runner, flashback), !jailer);
    }
}
