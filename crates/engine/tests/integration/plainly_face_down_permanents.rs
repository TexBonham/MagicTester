//! CR 708.2a + CR 701.40b: a card an effect puts or turns face down in so many words (Cybership,
//! Yedora, Grave Gardener, Cyber Conversion) isn't manifested, so its controller can't turn it face
//! up for its mana cost. A morph cost still works; so does a manifested creature's mana cost.

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

const CYBERSHIP: &str = "Flying\nWhenever this Vehicle deals combat damage to a player, put the top two cards of that player's library onto the battlefield face down under your control. They're 2/2 Cyberman artifact creatures.\nCrew 4";
const CYBER_CONVERSION: &str =
    "Turn target creature face down. It's a 2/2 Cyberman artifact creature.";
const YEDORA: &str = "Whenever another nontoken creature you control dies, you may return it to the battlefield face down under its owner's control. It's a Forest land. (It has no other types or abilities.)";
const MURDER: &str = "Destroy target creature.";
const MANIFEST: &str = "Manifest the top card of your library.";

/// {3}{R}, as printed on Hill Giant.
fn giant_cost() -> ManaCost {
    ManaCost::Cost {
        generic: 3,
        shards: vec![ManaCostShard::Red],
    }
}

fn mountains(scenario: &mut GameScenario, player: PlayerId) {
    for _ in 0..4 {
        scenario.add_basic_land(player, ManaColor::Red);
    }
}

/// Passes priority and says yes until the stack is empty.
fn settle(runner: &mut GameRunner) {
    for _ in 0..24 {
        match runner.state().waiting_for.clone() {
            WaitingFor::OptionalEffectChoice { .. } => {
                runner
                    .act(GameAction::DecideOptionalEffect { accept: true })
                    .unwrap();
            }
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return,
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    panic!("the stack never emptied");
}

/// Whether the player who has priority can turn `card`, which is face down, face up.
fn turns_up(runner: &mut GameRunner, card: ObjectId) -> bool {
    assert!(runner.state().objects[&card].face_down, "reach guard");
    let answer = runner.act(GameAction::TurnFaceUp {
        object_id: card,
        x: Some(0),
    });
    let up = !runner.state().objects[&card].face_down;
    assert_eq!(answer.is_ok(), up, "{answer:?}");
    up
}

#[test]
fn cards_cybership_puts_face_down_turn_up_only_for_a_morph_cost() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    mountains(&mut scenario, P0);
    scenario.add_card_to_library_top(P1, "Forest");
    let giant = scenario
        .add_creature_to_library_top(P1, "Hill Giant", 3, 3)
        .with_mana_cost(giant_cost())
        .id();
    let morph = scenario
        .add_creature_to_library_top(P1, "Battering Craghorn", 3, 1)
        .from_oracle_text("First strike\nMorph {1}{R}")
        .with_mana_cost(giant_cost())
        .id();
    let ship = scenario
        .add_creature_from_oracle(P0, "Cybership", 8, 8, CYBERSHIP)
        .as_artifact_creature()
        .id();
    let mut runner = scenario.build();
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(ship, AttackTarget::Player(P1))])
        .unwrap();
    runner.combat_damage();
    for card in [giant, morph] {
        assert_eq!(runner.state().objects[&card].controller, P0);
    }
    assert!(!turns_up(&mut runner, giant));
    assert!(turns_up(&mut runner, morph));
}

#[test]
fn a_creature_turned_face_down_stays_so_without_a_morph_cost() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    mountains(&mut scenario, P0);
    let giant = scenario
        .add_creature(P0, "Hill Giant", 3, 3)
        .with_mana_cost(giant_cost())
        .id();
    let conversion = scenario
        .add_spell_to_hand_from_oracle(P0, "Cyber Conversion", true, CYBER_CONVERSION)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.cast(conversion).target_object(giant).resolve();
    settle(&mut runner);
    assert!(!turns_up(&mut runner, giant));
}

#[test]
fn yedoras_forests_do_not_turn_up_for_their_mana_cost() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    mountains(&mut scenario, P0);
    scenario.add_creature_from_oracle(P0, "Yedora, Grave Gardener", 5, 5, YEDORA);
    let giant = scenario
        .add_creature(P0, "Hill Giant", 3, 3)
        .with_mana_cost(giant_cost())
        .id();
    let murder = scenario
        .add_spell_to_hand_from_oracle(P0, "Murder", true, MURDER)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.cast(murder).target_object(giant).commit();
    settle(&mut runner);
    assert!(!turns_up(&mut runner, giant));
}

/// The counterpart: "manifest" is what allows the mana cost.
#[test]
fn a_manifested_creature_turns_up_for_its_mana_cost() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    mountains(&mut scenario, P0);
    let giant = scenario
        .add_creature_to_library_top(P0, "Hill Giant", 3, 3)
        .with_mana_cost(giant_cost())
        .id();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Soul Summons", false, MANIFEST)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.cast(spell).commit();
    settle(&mut runner);
    assert!(turns_up(&mut runner, giant));
}
