//! CR 608.2c: "Sacrifice this artifact" behind an instruction with a target sacrifices the
//! artifact, not the target (Goblin Cannon).

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameScenario, P0, P1};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const GOBLIN_CANNON: &str =
    "{2}: This artifact deals 1 damage to any target. Sacrifice this artifact.";

#[test]
fn goblin_cannon_sacrifices_itself_and_not_its_target() {
    for owner in [P0, P1] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let cannon = scenario
            .add_artifact_from_oracle(P0, "Goblin Cannon", GOBLIN_CANNON)
            .id();
        let creature = scenario.add_creature(owner, "Grizzly Bears", 2, 2).id();
        let mana = (0..2)
            .map(|_| ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]))
            .collect();
        scenario.with_mana_pool(P0, mana);
        let mut runner = scenario.build();
        runner.activate(cannon, 0).target_object(creature).resolve();
        assert_eq!(runner.state().objects[&cannon].zone, Zone::Graveyard);
        assert_eq!(runner.state().objects[&creature].zone, Zone::Battlefield);
        assert_eq!(
            runner.state().objects[&creature].damage_marked(Reader::Outside),
            1
        );
    }
}
