//! "Protection from the card type of your choice" (Pippin, Guard of the Citadel) and "from the
//! color of its controller's choice" (Wishmonger): somebody is asked, and the answer protects.

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::{ChoiceType, TargetRef};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::{Keyword, ProtectionTarget};
use engine::types::mana::{ManaColor, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

use crate::support::deck_play::{activate_until, settle, Answers};

const PIPPIN: &str = "Vigilance, ward {1}\n{T}: Another target creature you control gains protection from the card type of your choice until end of turn. (It can't be blocked, targeted, dealt damage, enchanted, or equipped by anything of that type.)";
const WISHMONGER: &str = "{2}: Target creature gains protection from the color of its controller's choice until end of turn. Any player may activate this ability.";

fn answer(runner: &mut GameRunner, player: PlayerId, choice: &str) {
    match &runner.state().waiting_for {
        WaitingFor::NamedChoice {
            player: asked,
            options,
            ..
        } => {
            assert_eq!(*asked, player);
            assert!(options.iter().any(|option| option == choice), "{options:?}");
        }
        other => panic!("nobody chooses: {other:?}"),
    }
    runner
        .act(GameAction::ChooseOption {
            choice: choice.to_string(),
        })
        .expect("the choice is accepted");
    settle(runner, &mut Answers::default());
}

fn protections(runner: &GameRunner, id: ObjectId) -> Vec<ProtectionTarget> {
    runner.state().objects[&id]
        .keywords
        .iter()
        .filter_map(|keyword| match keyword {
            Keyword::Protection(quality) => Some(quality.clone()),
            _ => None,
        })
        .collect()
}

/// CR 702.16f: protected from creatures, it can't be blocked by them; the next turn's choice is a
/// new one and doesn't change this one.
#[test]
fn pippin_protects_from_the_chosen_card_type() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let pippin = scenario
        .add_creature(P0, "Pippin, Guard of the Citadel", 2, 2)
        .from_oracle_text_with_keywords(&["vigilance", "ward"], PIPPIN)
        .id();
    let attacker = scenario.add_vanilla(P0, 3, 3);
    let other = scenario.add_vanilla(P0, 2, 2);
    let blocker = scenario.add_vanilla(P1, 2, 2);
    let mut runner = scenario.build();

    let mut answers = Answers::targeting(&[attacker]);
    activate_until(&mut runner, pippin, 0, "NamedChoice", &mut answers);
    assert!(matches!(
        &runner.state().waiting_for,
        WaitingFor::NamedChoice {
            choice_type: ChoiceType::CardType { .. },
            ..
        }
    ));
    answer(&mut runner, P0, "Creature");
    assert_eq!(
        protections(&runner, attacker),
        [ProtectionTarget::CardType("creature".to_string())]
    );

    // A second activation in the same turn, on another creature.
    runner.state_mut().objects.get_mut(&pippin).unwrap().tapped = false;
    let mut answers = Answers::targeting(&[other]);
    activate_until(&mut runner, pippin, 0, "NamedChoice", &mut answers);
    answer(&mut runner, P0, "Instant");
    assert_eq!(
        protections(&runner, other),
        [ProtectionTarget::CardType("instant".to_string())]
    );
    assert_eq!(
        protections(&runner, attacker),
        [ProtectionTarget::CardType("creature".to_string())]
    );

    runner.advance_to_combat();
    runner
        .declare_attackers(&[
            (attacker, AttackTarget::Player(P1)),
            (other, AttackTarget::Player(P1)),
        ])
        .expect("both attack");
    runner.pass_both_players();
    let block = |attacker| GameAction::DeclareBlockers {
        assignments: vec![(blocker, attacker)],
    };
    assert!(runner.act(block(attacker)).is_err());
    runner.act(block(other)).expect("an instant is no blocker");
}

/// The controller of the creature chooses, whoever activates the ability.
#[test]
fn the_creatures_controller_chooses_for_wishmonger() {
    for owner in [P0, P1] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let wishmonger = scenario
            .add_creature_from_oracle(P0, "Wishmonger", 3, 3, WISHMONGER)
            .id();
        let creature = scenario.add_vanilla(owner, 2, 2);
        scenario.with_mana_pool(
            P0,
            vec![ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]); 2],
        );
        let mut runner = scenario.build();
        let mut answers = Answers {
            targets: vec![TargetRef::Object(creature)],
            ..Answers::default()
        };
        activate_until(&mut runner, wishmonger, 0, "NamedChoice", &mut answers);
        answer(&mut runner, owner, "Red");
        assert_eq!(
            protections(&runner, creature),
            [ProtectionTarget::Color(ManaColor::Red)]
        );
        assert!(protections(&runner, wishmonger).is_empty());
    }
}
