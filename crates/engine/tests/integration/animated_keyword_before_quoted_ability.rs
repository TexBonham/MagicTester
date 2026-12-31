//! "Becomes a creature with haste and \"...\"": the keyword right before the quoted ability is
//! granted too (Druid Class, Hive of the Eye Tyrant, Iron Man Armor).

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::card_type::CoreType;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::ManaColor;
use engine::types::mana::ManaType::{self, Black, Colorless, Green};
use engine::types::mana::ManaUnit;
use engine::types::phase::Phase;

use crate::support::deck_play::{activate, power_toughness, Answers};

const DRUID_CLASS: &str = "(Gain the next level as a sorcery to add its ability.)\nLandfall — Whenever a land you control enters, you gain 1 life.\n{2}{G}: Level 2\nYou may play an additional land on each of your turns.\n{4}{G}: Level 3\nWhen this Class becomes level 3, target land you control becomes a creature with haste and \"This creature's power and toughness are each equal to the number of lands you control.\" It's still a land.";
const HIVE_OF_THE_EYE_TYRANT: &str = "If you control two or more other lands, this land enters tapped.\n{T}: Add {B}.\n{3}{B}: Until end of turn, this land becomes a 3/3 black Beholder creature with menace and \"Whenever this creature attacks, exile target card from defending player's graveyard.\" It's still a land.";
const IRON_MAN_ARMOR: &str = "When this Equipment enters, attach it to target creature you control.\nEquipped creature gets +2/+1 and has flying.\n{2}: If this Equipment isn't a creature, it becomes a 0/0 Construct Hero artifact creature with flying and \"This creature gets +1/+1 for each artifact you control\" until end of turn.\nEquip {2}";

fn mana(kinds: &[(ManaType, usize)]) -> Vec<ManaUnit> {
    kinds
        .iter()
        .flat_map(|&(kind, count)| std::iter::repeat_n(kind, count))
        .map(|kind| ManaUnit::new(kind, ObjectId(0), false, vec![]))
        .collect()
}

fn attacks(runner: &mut GameRunner, attacker: ObjectId) -> bool {
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(attacker, AttackTarget::Player(P1))])
        .is_ok()
}

/// CR 702.10b: the land came this turn and attacks at once, because it has haste.
#[test]
fn the_land_of_druid_class_attacks_in_the_turn_it_came() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let class = scenario
        .add_enchantment_from_oracle(P0, "Druid Class", DRUID_CLASS)
        .with_subtypes(vec!["Class"])
        .from_oracle_text(DRUID_CLASS)
        .id();
    scenario.add_basic_land(P0, ManaColor::Green);
    scenario.add_basic_land(P0, ManaColor::Green);
    let new_land = scenario
        .add_land(P0, "Plains")
        .with_summoning_sickness()
        .id();
    scenario.with_mana_pool(P0, mana(&[(Green, 2), (Colorless, 6)]));
    let mut runner = scenario.build();
    runner
        .state_mut()
        .objects
        .get_mut(&class)
        .unwrap()
        .class_level = Some(1);

    activate(&mut runner, class, 0, &mut Answers::default());
    activate(&mut runner, class, 1, &mut Answers::targeting(&[new_land]));

    let land = &runner.state().objects[&new_land];
    assert!(land.card_types.core_types.contains(&CoreType::Creature));
    assert!(land.card_types.core_types.contains(&CoreType::Land));
    assert!(land.has_keyword(&Keyword::Haste));
    assert_eq!(power_toughness(&runner, new_land), (3, 3));
    assert!(attacks(&mut runner, new_land));
}

/// CR 702.111b: a creature with menace can't be blocked by one creature alone.
#[test]
fn one_creature_cant_block_hive_of_the_eye_tyrant() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let hive = scenario
        .add_land_from_oracle(P0, "Hive of the Eye Tyrant", HIVE_OF_THE_EYE_TYRANT)
        .id();
    let blockers = [
        scenario.add_vanilla(P1, 2, 2),
        scenario.add_vanilla(P1, 2, 2),
    ];
    scenario.with_mana_pool(P0, mana(&[(Black, 4)]));
    let mut runner = scenario.build();

    activate(&mut runner, hive, 1, &mut Answers::default());
    assert_eq!(power_toughness(&runner, hive), (3, 3));
    assert!(attacks(&mut runner, hive));
    runner.pass_both_players();
    let block = |with: &[ObjectId]| GameAction::DeclareBlockers {
        assignments: with.iter().map(|&blocker| (blocker, hive)).collect(),
    };
    assert!(runner.act(block(&blockers[..1])).is_err());
    runner
        .act(block(&blockers))
        .expect("two creatures block it");
}

#[test]
fn iron_man_armor_flies_as_a_creature() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let armor = scenario
        .add_artifact_from_oracle(P0, "Iron Man Armor", IRON_MAN_ARMOR)
        .with_subtypes(vec!["Equipment"])
        .id();
    let ground = scenario.add_vanilla(P1, 2, 2);
    scenario.with_mana_pool(P0, mana(&[(Colorless, 2)]));
    let mut runner = scenario.build();

    activate(&mut runner, armor, 0, &mut Answers::default());
    assert_eq!(power_toughness(&runner, armor), (1, 1));
    assert!(runner.state().objects[&armor].has_keyword(&Keyword::Flying));
    assert!(attacks(&mut runner, armor));
    runner.pass_both_players();
    assert!(runner
        .act(GameAction::DeclareBlockers {
            assignments: vec![(ground, armor)],
        })
        .is_err());
}
