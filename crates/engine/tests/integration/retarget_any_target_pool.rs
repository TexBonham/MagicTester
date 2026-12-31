//! CR 115.4 + CR 115.7: a spell or ability that deals damage to "any target" can only be changed to
//! a player, a creature, a planeswalker or a battle. The prompt of a card that changes targets
//! offers those and takes nothing else.

use engine::game::effects::change_targets::legal_new_targets_for_stack_entry;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaType, ManaUnit};
use engine::types::phase::Phase;

const SHOCK: &str = "Shock deals 2 damage to any target.";
const ROD_OF_RUIN: &str = "{3}, {T}: This artifact deals 1 damage to any target.";
const VINDICATE: &str = "Destroy target permanent.";
const BOLT_BEND: &str = "This spell costs {3} less to cast if you control a creature with power 4 or greater.\nChange the target of target spell or ability with a single target.";
const DEFLECTING_SWAT: &str = "If you control a commander, you may cast this spell without paying its mana cost.\nYou may choose new targets for target spell or ability.";
const MISDIRECTION: &str = "You may exile a blue card from your hand rather than pay this spell's mana cost.\nChange the target of target spell with a single target.";

/// What stands on the table while player 0 aims at a creature of player 1.
struct Board {
    runner: GameRunner,
    aimed_at: ObjectId,
    their_creature: ObjectId,
    walker: ObjectId,
    land: ObjectId,
    artifact: ObjectId,
    answer: ObjectId,
}

fn board(answer: &str, answer_text: &str) -> Board {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let aimed_at = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let their_creature = scenario.add_creature(P0, "Eager Cadet", 1, 1).id();
    let walker = scenario
        .add_planeswalker_from_oracle(P0, "Gideon Jura", "Gideon", 6, "")
        .id();
    let land = scenario.add_basic_land(P0, ManaColor::White);
    let artifact = scenario
        .add_artifact_from_oracle(P0, "Rod of Ruin", ROD_OF_RUIN)
        .id();
    let answer = scenario
        .add_spell_to_hand_from_oracle(P1, answer, true, answer_text)
        .id();
    scenario.add_spell_to_hand_from_oracle(P0, "Shock", true, SHOCK);
    scenario.add_spell_to_hand_from_oracle(P0, "Vindicate", false, VINDICATE);
    scenario.with_mana_pool(
        P0,
        vec![ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]); 3],
    );
    Board {
        runner: scenario.build(),
        aimed_at,
        their_creature,
        walker,
        land,
        artifact,
        answer,
    }
}

impl Board {
    fn in_hand(&self, name: &str) -> ObjectId {
        let hand = &self.runner.state().players[0].hand;
        *hand
            .iter()
            .find(|id| self.runner.state().objects[id].name == name)
            .expect("the card is in hand")
    }

    /// Player 1 answers what is on top of the stack; the open choice of new targets.
    fn answer_the_top(&mut self) -> (Vec<Vec<TargetRef>>, Vec<TargetRef>) {
        let top = self.runner.state().stack.last().expect("something").id;
        self.runner.act(GameAction::PassPriority).unwrap();
        self.runner.cast(self.answer).target_object(top).commit();
        for _ in 0..8 {
            match &self.runner.state().waiting_for {
                WaitingFor::Priority { .. } => self.runner.act(GameAction::PassPriority).unwrap(),
                WaitingFor::OptionalEffectChoice { .. } => self
                    .runner
                    .act(GameAction::DecideOptionalEffect { accept: true })
                    .unwrap(),
                _ => break,
            };
        }
        let WaitingFor::RetargetChoice {
            slot_pools,
            legal_new_targets,
            ..
        } = &self.runner.state().waiting_for
        else {
            panic!(
                "new targets are asked for: {:?}",
                self.runner.state().waiting_for
            );
        };
        (slot_pools.clone(), legal_new_targets.clone())
    }

    fn change_to(&mut self, target: TargetRef) -> bool {
        self.runner
            .act(GameAction::RetargetSpell {
                new_targets: vec![Some(target)],
            })
            .is_ok()
    }

    fn assert_damage_pool(&self, pool: &[TargetRef]) {
        for target in [
            TargetRef::Player(P1),
            TargetRef::Player(P0),
            TargetRef::Object(self.their_creature),
            TargetRef::Object(self.walker),
        ] {
            assert!(pool.contains(&target), "{target:?} is missing in {pool:?}");
        }
        for id in [self.land, self.artifact] {
            assert!(
                !pool.contains(&TargetRef::Object(id)),
                "{} can't be dealt damage",
                self.runner.state().objects[&id].name
            );
        }
    }
}

#[test]
fn a_burn_spell_is_not_bent_to_a_land() {
    let mut board = board("Bolt Bend", BOLT_BEND);
    let shock = board.in_hand("Shock");
    board
        .runner
        .cast(shock)
        .target_object(board.aimed_at)
        .commit();
    let on_stack = legal_new_targets_for_stack_entry(board.runner.state(), 0);
    board.assert_damage_pool(&on_stack);

    let (pools, offered) = board.answer_the_top();
    assert_eq!(pools.len(), 1);
    board.assert_damage_pool(&pools[0]);
    board.assert_damage_pool(&offered);

    assert!(!board.change_to(TargetRef::Object(board.land)));
    assert!(board.change_to(TargetRef::Object(board.their_creature)));
    board.runner.advance_until_stack_empty();
    assert!(!board
        .runner
        .state()
        .battlefield
        .contains(&board.their_creature));
    assert!(board.runner.state().battlefield.contains(&board.aimed_at));
}

#[test]
fn the_ability_of_a_permanent_is_read_the_same_way() {
    let mut board = board("Bolt Bend", BOLT_BEND);
    board
        .runner
        .act(GameAction::ActivateAbility {
            source_id: board.artifact,
            ability_index: 0,
            payment_mode: CastPaymentMode::Auto,
        })
        .unwrap();
    board
        .runner
        .act(GameAction::ChooseTarget {
            target: Some(TargetRef::Object(board.aimed_at)),
        })
        .unwrap();
    let (pools, _) = board.answer_the_top();
    board.assert_damage_pool(&pools[0]);
    assert!(!board.change_to(TargetRef::Object(board.land)));
    assert!(board.change_to(TargetRef::Player(P0)));
    board.runner.advance_until_stack_empty();
    assert_eq!(board.runner.life(P0), 19);
}

#[test]
fn choosing_new_targets_offers_no_land_either() {
    let mut board = board("Deflecting Swat", DEFLECTING_SWAT);
    let shock = board.in_hand("Shock");
    board
        .runner
        .cast(shock)
        .target_object(board.aimed_at)
        .commit();
    let (pools, _) = board.answer_the_top();
    board.assert_damage_pool(&pools[0]);
    assert!(!board.change_to(TargetRef::Object(board.artifact)));
    assert!(board.change_to(TargetRef::Object(board.walker)));
}

/// A spell whose text says "target permanent" can still be turned to a land.
#[test]
fn a_spell_that_may_target_a_land_can_be_changed_to_one() {
    let mut board = board("Misdirection", MISDIRECTION);
    let vindicate = board.in_hand("Vindicate");
    board
        .runner
        .cast(vindicate)
        .target_object(board.aimed_at)
        .commit();
    let (pools, _) = board.answer_the_top();
    for id in [board.land, board.artifact, board.their_creature] {
        assert!(pools[0].contains(&TargetRef::Object(id)));
    }
    assert!(!pools[0].contains(&TargetRef::Player(P0)));
    assert!(board.change_to(TargetRef::Object(board.land)));
}
