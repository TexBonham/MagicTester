//! "Protection from spells and from permanents that were cast this turn" (Emrakul, the World
//! Anew) and "from instant spells and from sorcery spells" (Devoted Caretaker).

use engine::ai_support::legal_actions;
use engine::game::combat::AttackTarget;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{activate, can_cast, cast, zone, Answers};

const EMRAKUL: &str = "When you cast this spell, gain control of all creatures target player controls.\nFlying, protection from spells and from permanents that were cast this turn\nWhen Emrakul leaves the battlefield, sacrifice all creatures you control.";
const EMRAKUL_KEYWORDS: &[&str] = &["flying", "protection"];
const DEVOTED_CARETAKER: &str = "{W}, {T}: Target permanent you control gains protection from instant spells and from sorcery spells until end of turn.";
const COLOSSAL_SKYTURTLE: &str = "Flying, ward {2}\nChannel — {2}{G}, Discard this card: Return target card from your graveyard to your hand.\nChannel — {1}{U}, Discard this card: Return target creature to its owner's hand.";
const PRODIGAL_SORCERER: &str = "{T}: This creature deals 1 damage to any target.";
const SHOCK: &str = "Shock deals 2 damage to any target.";
const REND_FLESH: &str = "Destroy target non-Spirit creature.";
const PYROCLASM: &str = "Pyroclasm deals 2 damage to each creature.";

fn may_target(runner: &GameRunner, target: ObjectId) -> bool {
    match &runner.state().waiting_for {
        WaitingFor::TargetSelection {
            target_slots,
            selection,
            ..
        } => target_slots[selection.current_slot]
            .legal_targets
            .contains(&TargetRef::Object(target)),
        other => panic!("nothing asks for a target: {other:?}"),
    }
}

/// Whether the spell (cast for nothing) or the ability of player 0 may target this.
fn aim(runner: &GameRunner, source: ObjectId, target: ObjectId) -> bool {
    let object = &runner.state().objects[&source];
    let action = if object.zone == Zone::Battlefield {
        GameAction::ActivateAbility {
            source_id: source,
            ability_index: 0,
            payment_mode: CastPaymentMode::Auto,
        }
    } else {
        GameAction::CastSpell {
            object_id: source,
            card_id: object.card_id,
            targets: vec![],
            payment_mode: CastPaymentMode::Auto,
        }
    };
    let mut trial = GameRunner::from_state(runner.state().clone());
    trial.act(action).expect("there is another target");
    may_target(&trial, target)
}

fn spell(scenario: &mut GameScenario, name: &str, instant: bool, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, name, instant, text)
        .with_mana_cost(ManaCost::zero())
        .id()
}

/// CR 702.16b + CR 702.16e: spells neither target nor damage her; an older permanent does both.
#[test]
fn spells_dont_touch_emrakul() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let emrakul = scenario
        .add_creature(P1, "Emrakul, the World Anew", 12, 12)
        .from_oracle_text_with_keywords(EMRAKUL_KEYWORDS, EMRAKUL)
        .id();
    let sorcerer = scenario
        .add_creature_from_oracle(P0, "Prodigal Sorcerer", 1, 1, PRODIGAL_SORCERER)
        .id();
    let shock = spell(&mut scenario, "Shock", true, SHOCK);
    let pyroclasm = spell(&mut scenario, "Pyroclasm", false, PYROCLASM);
    let mut runner = scenario.build();

    assert!(!aim(&runner, shock, emrakul));
    assert!(aim(&runner, sorcerer, emrakul));
    cast(&mut runner, pyroclasm, &mut Answers::default());
    assert_eq!(zone(&runner, sorcerer), Zone::Graveyard);
    assert_eq!(
        runner.state().objects[&emrakul].damage_marked(Reader::Outside),
        0
    );
}

/// A removal spell with nothing else to hit can't be cast, and isn't offered.
#[test]
fn a_spell_that_could_only_target_emrakul_isnt_offered() {
    for (protected, offered) in [(true, false), (false, true)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let mut emrakul = scenario.add_creature(P1, "Emrakul, the World Anew", 12, 12);
        if protected {
            emrakul.from_oracle_text_with_keywords(EMRAKUL_KEYWORDS, EMRAKUL);
        }
        let rend = spell(&mut scenario, "Rend Flesh", true, REND_FLESH);
        assert_eq!(can_cast(&scenario.build(), rend), offered);
    }
}

/// CR 113.7: an ability of a card in hand is no spell, so it may target her, and it is offered
/// though nothing else is there.
#[test]
fn an_ability_of_a_card_in_hand_may_target_only_emrakul() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let emrakul = scenario
        .add_creature(P1, "Emrakul, the World Anew", 12, 12)
        .from_oracle_text_with_keywords(EMRAKUL_KEYWORDS, EMRAKUL)
        .id();
    let skyturtle = scenario
        .add_creature_to_hand(P0, "Colossal Skyturtle", 6, 5)
        .from_oracle_text_with_keywords(&["Flying", "Ward", "Channel"], COLOSSAL_SKYTURTLE)
        .id();
    scenario.with_mana_pool(
        P0,
        vec![ManaUnit::new(ManaType::Blue, ObjectId(0), false, vec![]); 2],
    );
    let mut runner = scenario.build();
    let offered = legal_actions(runner.state()).iter().any(|action| {
        matches!(action, GameAction::ActivateAbility { source_id, ability_index: 1, .. }
            if *source_id == skyturtle)
    });
    assert!(offered);
    let mut answers = Answers::targeting(&[emrakul]);
    activate(&mut runner, skyturtle, 1, &mut answers);
    assert_eq!(zone(&runner, emrakul), Zone::Hand);
}

/// CR 702.16f: a creature that was cast this turn can't block her, an older one can.
#[test]
fn a_creature_cast_this_turn_cant_block_emrakul() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let emrakul = scenario
        .add_creature(P0, "Emrakul, the World Anew", 12, 12)
        .from_oracle_text_with_keywords(EMRAKUL_KEYWORDS, EMRAKUL)
        .id();
    let old = scenario
        .add_creature_from_oracle(P1, "Air Elemental", 4, 4, "Flying")
        .id();
    let new = scenario
        .add_creature_to_hand_from_oracle(P1, "Spire Monitor", 3, 3, "Flash\nFlying")
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.act(GameAction::PassPriority).expect("a pass");
    cast(&mut runner, new, &mut Answers::default());
    assert_eq!(zone(&runner, new), Zone::Battlefield);

    runner.advance_to_combat();
    runner
        .declare_attackers(&[(emrakul, AttackTarget::Player(P1))])
        .expect("Emrakul attacks");
    runner.pass_both_players();
    let block = |blocker| GameAction::DeclareBlockers {
        assignments: vec![(blocker, emrakul)],
    };
    assert!(runner.act(block(new)).is_err());
    runner.act(block(old)).expect("an older creature blocks");
}

/// The quality is that of a spell: an instant or sorcery card is meant, not an ability.
#[test]
fn devoted_caretaker_protects_from_instants_and_sorceries() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let caretaker = scenario
        .add_creature_from_oracle(P0, "Devoted Caretaker", 1, 2, DEVOTED_CARETAKER)
        .id();
    let bear = scenario.add_vanilla(P0, 2, 2);
    let sorcerer = scenario
        .add_creature_from_oracle(P0, "Prodigal Sorcerer", 1, 1, PRODIGAL_SORCERER)
        .id();
    let shock = spell(&mut scenario, "Shock", true, SHOCK);
    scenario.with_mana_pool(
        P0,
        vec![ManaUnit::new(ManaType::White, ObjectId(0), false, vec![])],
    );
    let mut runner = scenario.build();
    assert!(aim(&runner, shock, bear));
    activate(&mut runner, caretaker, 0, &mut Answers::targeting(&[bear]));
    assert!(runner.state().objects[&caretaker].tapped);
    assert!(!aim(&runner, shock, bear));
    assert!(aim(&runner, sorcerer, bear));
}
