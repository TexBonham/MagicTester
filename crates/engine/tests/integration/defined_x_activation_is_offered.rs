//! "... where X is ... as you activate this ability": the number of targets hangs on an X that
//! the card defines, and the ability is offered (Lukka, Bound to Ruin; Agility Bobblehead).

use engine::ai_support::legal_actions;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::{ManaType, ManaUnit};
use engine::types::phase::Phase;

use crate::support::deck_play::{activate, activate_until, settle, Answers};

const LUKKA: &str = "[+1]: Add {R}{G}. Spend this mana only to cast creature spells or activate abilities of creatures.\n[−1]: Create a 3/3 green Phyrexian Beast creature token with toxic 1.\n[−4]: Lukka deals X damage divided as you choose among any number of target creatures and/or planeswalkers, where X is the greatest power among creatures you control as you activate this ability.";
const AGILITY_BOBBLEHEAD: &str = "{T}: Add one mana of any color.\n{3}, {T}: Up to X target creatures you control each gain haste until end of turn and can't be blocked this turn except by creatures with haste, where X is the number of Bobbleheads you control as you activate this ability.";

fn is_offered(runner: &GameRunner, source: ObjectId, index: usize) -> bool {
    legal_actions(runner.state()).iter().any(|action| {
        matches!(
            action,
            GameAction::ActivateAbility { source_id, ability_index, .. }
                if *source_id == source && *ability_index == index
        )
    })
}

#[test]
fn lukkas_last_ability_divides_the_greatest_power() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_vanilla(P0, 3, 3);
    let first = scenario.add_vanilla(P1, 4, 4);
    let second = scenario.add_vanilla(P1, 4, 4);
    let lukka = scenario
        .add_planeswalker_from_oracle(P0, "Lukka, Bound to Ruin", "Lukka", 5, LUKKA)
        .id();
    let mut runner = scenario.build();

    assert!(is_offered(&runner, lukka, 2));
    let mut answers = Answers::targeting(&[first, second]);
    activate_until(&mut runner, lukka, 2, "DistributeAmong", &mut answers);
    assert!(matches!(
        &runner.state().waiting_for,
        WaitingFor::DistributeAmong { total: 3, .. }
    ));
    runner
        .act(GameAction::DistributeAmong {
            distribution: vec![
                (TargetRef::Object(first), 1),
                (TargetRef::Object(second), 2),
            ],
        })
        .expect("three damage is divided");
    settle(&mut runner, &mut answers);
    let damage = |id| runner.state().objects[&id].damage_marked(Reader::Outside);
    assert_eq!((damage(first), damage(second)), (1, 2));
}

#[test]
fn agility_bobblehead_reaches_a_creature_for_each_bobblehead() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let bobbleheads = [(); 2].map(|()| {
        scenario
            .add_artifact_from_oracle(P0, "Agility Bobblehead", AGILITY_BOBBLEHEAD)
            .with_subtypes(vec!["Bobblehead"])
            .id()
    });
    let creatures = [(); 3].map(|()| scenario.add_vanilla(P0, 2, 2));
    scenario.with_mana_pool(
        P0,
        vec![ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]); 3],
    );
    let mut runner = scenario.build();

    assert!(is_offered(&runner, bobbleheads[0], 1));
    let [first, second, third] = creatures;
    let mut answers = Answers::targeting(&[first, second]);
    activate(&mut runner, bobbleheads[0], 1, &mut answers);
    assert!(answers.count("TargetSelection") >= 2);
    let has_haste = [first, second, third].map(|id| {
        runner.state().objects[&id]
            .keywords
            .contains(&Keyword::Haste)
    });
    assert_eq!(has_haste, [true, true, false]);
}
