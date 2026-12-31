//! "Equipped creature has "{T}, Unattach Heartseeker: Destroy target creature"": the Equipment comes
//! off as a cost and stays on the battlefield, and where it is named (or is "it") it is the source of
//! the damage, not the creature (rulings on Heartseeker, Razor Boomerang, Blazing Torch).

use engine::game::effects::attach::attach_to;
use engine::game::layers::flush_layers;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{activate, tapped, zone, Answers};

const TORALFS_HAMMER: &str = "Equipped creature has \"{1}{R}, {T}, Unattach Toralf's Hammer: It deals 3 damage to any target. Return Toralf's Hammer to its owner's hand.\"\nEquipped creature gets +3/+0 as long as it's legendary.\nEquip {1}{R}";
const HEARTSEEKER: &str = "Equipped creature gets +2/+1 and has \"{T}, Unattach Heartseeker: Destroy target creature.\"\nEquip {5} ({5}: Attach to target creature you control. Equip only as a sorcery.)";
const LEONIN_BOLA: &str = "Equipped creature has \"{T}, Unattach Leonin Bola: Tap target creature.\"\nEquip {1} ({1}: Attach to target creature you control. Equip only as a sorcery.)";
const BLAZING_TORCH: &str = "Equipped creature can't be blocked by Vampires or Zombies.\nEquipped creature has \"{T}, Sacrifice Blazing Torch: Blazing Torch deals 2 damage to any target.\"\nEquip {1} ({1}: Attach to target creature you control. Equip only as a sorcery.)";
const RAZOR_BOOMERANG: &str = "Equipped creature has \"{T}, Unattach Razor Boomerang: It deals 1 damage to any target. Return Razor Boomerang to its owner's hand.\"\nEquip {2}";
const SURESTRIKE_TRIDENT: &str = "Equipped creature has first strike and \"{T}, Unattach Surestrike Trident: This creature deals damage equal to its power to target player or planeswalker.\"\nEquip {4} ({4}: Attach to target creature you control. Equip only as a sorcery.)";

struct Board {
    runner: GameRunner,
    equipment: ObjectId,
    host: ObjectId,
    theirs: ObjectId,
}

/// The Equipment is on a 2/2 with lifelink: damage that the creature deals would gain life.
fn equipped(name: &str, text: &str) -> Board {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for _ in 0..2 {
        scenario.add_basic_land(P0, ManaColor::Red);
    }
    let host = scenario
        .add_creature_from_oracle(P0, "Ajani's Sunstriker", 2, 2, "Lifelink")
        .id();
    let theirs = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let equipment = scenario
        .add_artifact_from_oracle(P0, name, text)
        .with_subtypes(vec!["Equipment"])
        .id();
    let mut runner = scenario.build();
    attach_to(runner.state_mut(), equipment, host);
    flush_layers(runner.state_mut());
    Board {
        runner,
        equipment,
        host,
        theirs,
    }
}

impl Board {
    /// Activates the only ability of the creature.
    fn use_on(&mut self, target: TargetRef) {
        let mut answers = Answers {
            targets: vec![target],
            // Blazing Torch asks what to sacrifice.
            picks: vec![self.equipment],
            ..Answers::default()
        };
        activate(&mut self.runner, self.host, 0, &mut answers);
        assert!(tapped(&self.runner, self.host));
    }

    fn unattached_on_the_battlefield(&self) -> bool {
        let object = &self.runner.state().objects[&self.equipment];
        object.zone == Zone::Battlefield && object.attached_to.is_none()
    }
}

#[test]
fn heartseeker_and_leonin_bola_come_off() {
    let mut board = equipped("Heartseeker", HEARTSEEKER);
    board.use_on(TargetRef::Object(board.theirs));
    assert_eq!(zone(&board.runner, board.theirs), Zone::Graveyard);
    assert!(board.unattached_on_the_battlefield());

    let mut board = equipped("Leonin Bola", LEONIN_BOLA);
    board.use_on(TargetRef::Object(board.theirs));
    assert!(tapped(&board.runner, board.theirs));
    assert!(board.unattached_on_the_battlefield());
}

#[test]
fn the_equipment_deals_the_damage_and_goes_where_it_says() {
    for (name, text, damage, to) in [
        ("Toralf's Hammer", TORALFS_HAMMER, 3, Zone::Hand),
        ("Razor Boomerang", RAZOR_BOOMERANG, 1, Zone::Hand),
        ("Blazing Torch", BLAZING_TORCH, 2, Zone::Graveyard),
    ] {
        let mut board = equipped(name, text);
        board.use_on(TargetRef::Player(P1));
        assert_eq!(board.runner.life(P1), 20 - damage, "{name}");
        assert_eq!(board.runner.life(P0), 20, "{name}: not the creature");
        assert_eq!(zone(&board.runner, board.equipment), to, "{name}");
    }
}

#[test]
fn the_creature_with_surestrike_trident_deals_the_damage_itself() {
    let mut board = equipped("Surestrike Trident", SURESTRIKE_TRIDENT);
    board.use_on(TargetRef::Player(P1));
    assert_eq!(board.runner.life(P1), 18);
    assert_eq!(board.runner.life(P0), 22);
    assert!(board.unattached_on_the_battlefield());
}
