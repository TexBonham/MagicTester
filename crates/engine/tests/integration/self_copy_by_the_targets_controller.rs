//! CR 707.10: "they may copy this spell and may choose a new target for that copy". The copied
//! spell is the resolving spell itself, whatever that spell targeted, and the player who may copy
//! it (that permanent's controller) puts the copy onto the stack and chooses its target.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const CHAIN_OF_VAPOR: &str = "Return target nonland permanent to its owner's hand. Then that permanent's controller may sacrifice a land of their choice. If the player does, they may copy this spell and may choose a new target for that copy.";
const CHAIN_LIGHTNING: &str = "Chain Lightning deals 3 damage to any target. Then that player or that permanent's controller may pay {R}{R}. If the player does, they may copy this spell and may choose a new target for that copy.";
const STRING_OF_DISAPPEARANCES: &str = "Return target creature to its owner's hand. Then that creature's controller may pay {U}{U}. If the player does, they may copy this spell and may choose a new target for that copy.";
const CHAIN_STASIS: &str = "You may tap or untap target creature. Then that creature's controller may pay {2}{U}. If the player does, they may copy this spell and may choose a new target for that copy.";
const BARROOM_BRAWL: &str = "Target creature you control fights target creature the opponent to your left controls. Then that player may copy this spell and may choose new targets for the copy.";
const CHAIN_OF_ACID: &str = "Destroy target noncreature permanent. Then that permanent's controller may copy this spell and may choose a new target for that copy.";

fn mana(kind: ManaType, amount: usize) -> Vec<ManaUnit> {
    vec![ManaUnit::new(kind, ObjectId(0), false, vec![]); amount]
}

/// Answers a "may" that must be open for `player` with yes.
fn accept(runner: &mut GameRunner, player: PlayerId) {
    assert!(
        matches!(
            runner.state().waiting_for,
            WaitingFor::OptionalEffectChoice { player: asked, .. } if asked == player
        ),
        "{player:?} is asked: {:?}",
        runner.state().waiting_for
    );
    runner
        .act(GameAction::DecideOptionalEffect { accept: true })
        .unwrap();
}

/// `player` controls the one copy on the stack and gives it `target`.
fn retarget_the_copy(runner: &mut GameRunner, player: PlayerId, target: TargetRef) {
    assert!(
        matches!(
            runner.state().waiting_for,
            WaitingFor::CopyRetarget { player: asked, .. } if asked == player
        ),
        "{player:?} chooses the copy's target: {:?}",
        runner.state().waiting_for
    );
    runner
        .act(GameAction::ChooseTarget {
            target: Some(target),
        })
        .unwrap();
    assert!(matches!(
        runner.state().waiting_for,
        WaitingFor::Priority { .. }
    ));
    assert_eq!(runner.state().stack.len(), 1, "the copy is on the stack");
    assert_eq!(runner.state().stack[0].controller, player);
}

#[test]
fn chain_of_vapor_is_copied_by_the_returned_permanents_controller() {
    let mut scenario = GameScenario::new();
    scenario
        .at_phase(Phase::PreCombatMain)
        .with_mana_pool(P0, mana(ManaType::Blue, 1));
    let giant = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let lands = [ManaColor::White, ManaColor::Blue].map(|c| scenario.add_basic_land(P1, c));
    let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let chain = scenario
        .add_spell_to_hand_from_oracle(P0, "Chain of Vapor", true, CHAIN_OF_VAPOR)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();

    runner.cast(chain).target_object(giant).commit();
    runner.pass_both_players();
    assert_eq!(runner.state().objects[&giant].zone, Zone::Hand);
    accept(&mut runner, P1);
    assert!(
        matches!(
            runner.state().waiting_for,
            WaitingFor::EffectZoneChoice { player: P1, .. }
        ),
        "{:?}",
        runner.state().waiting_for
    );
    runner
        .act(GameAction::SelectCards {
            cards: vec![lands[0]],
        })
        .unwrap();
    assert_eq!(runner.state().objects[&lands[0]].zone, Zone::Graveyard);
    accept(&mut runner, P1);
    retarget_the_copy(&mut runner, P1, TargetRef::Object(bear));

    runner.pass_both_players();
    assert_eq!(runner.state().objects[&bear].zone, Zone::Hand);
    assert_eq!(runner.state().objects[&lands[1]].zone, Zone::Battlefield);
    // P0, whose permanent the copy returned, controls no land to sacrifice.
    assert!(matches!(
        runner.state().waiting_for,
        WaitingFor::Priority { .. }
    ));
    assert!(runner.state().stack.is_empty());
}

#[test]
fn chain_lightning_goes_back_and_forth() {
    let mut scenario = GameScenario::new();
    scenario
        .at_phase(Phase::PreCombatMain)
        .with_mana_pool(P0, mana(ManaType::Red, 2))
        .with_mana_pool(P1, mana(ManaType::Red, 2));
    let elemental = scenario.add_creature(P1, "Air Elemental", 4, 4).id();
    let chain = scenario
        .add_spell_to_hand_from_oracle(P0, "Chain Lightning", false, CHAIN_LIGHTNING)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();

    runner.cast(chain).target_object(elemental).commit();
    runner.pass_both_players();
    assert_eq!(
        runner.state().objects[&elemental].damage_marked(Reader::Outside),
        3
    );
    accept(&mut runner, P1); // pays {R}{R}
    accept(&mut runner, P1); // copies
    retarget_the_copy(&mut runner, P1, TargetRef::Player(P0));
    runner.pass_both_players();
    assert_eq!(runner.life(P0), 17);

    // The copy hit P0, who may answer it with a copy of the copy.
    accept(&mut runner, P0);
    accept(&mut runner, P0);
    retarget_the_copy(&mut runner, P0, TargetRef::Player(P1));
    runner.pass_both_players();
    assert_eq!(runner.life(P1), 17);
    assert!(runner.state().stack.is_empty());
}

#[test]
fn string_of_disappearances_and_chain_of_acid_are_copied_too() {
    for (name, text, mana_kind, noncreature) in [
        (
            "String of Disappearances",
            STRING_OF_DISAPPEARANCES,
            ManaType::Blue,
            false,
        ),
        ("Chain of Acid", CHAIN_OF_ACID, ManaType::Green, true),
    ] {
        let mut scenario = GameScenario::new();
        scenario
            .at_phase(Phase::PreCombatMain)
            .with_mana_pool(P1, mana(mana_kind, 2));
        let [theirs, mine] = [P1, P0].map(|player| {
            if noncreature {
                scenario
                    .add_artifact_from_oracle(player, "Howling Mine", "")
                    .id()
            } else {
                scenario.add_creature(player, "Grizzly Bears", 2, 2).id()
            }
        });
        let chain = scenario
            .add_spell_to_hand_from_oracle(P0, name, false, text)
            .with_mana_cost(ManaCost::zero())
            .id();
        let mut runner = scenario.build();

        runner.cast(chain).target_object(theirs).commit();
        runner.pass_both_players();
        assert_ne!(runner.state().objects[&theirs].zone, Zone::Battlefield);
        if !noncreature {
            accept(&mut runner, P1); // pays {U}{U}
        }
        accept(&mut runner, P1);
        retarget_the_copy(&mut runner, P1, TargetRef::Object(mine));
        runner.pass_both_players();
        assert_ne!(
            runner.state().objects[&mine].zone,
            Zone::Battlefield,
            "{name}"
        );
    }
}

#[test]
fn chain_stasis_is_copied_by_the_player_who_paid() {
    let mut scenario = GameScenario::new();
    scenario
        .at_phase(Phase::PreCombatMain)
        .with_mana_pool(P1, mana(ManaType::Blue, 3));
    let giant = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let chain = scenario
        .add_spell_to_hand_from_oracle(P0, "Chain Stasis", true, CHAIN_STASIS)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();

    runner.cast(chain).target_object(giant).commit();
    runner.pass_both_players();
    accept(&mut runner, P0); // taps or untaps
    runner.act(GameAction::ChooseBranch { index: 0 }).unwrap();
    assert!(runner.state().objects[&giant].tapped);
    accept(&mut runner, P1); // pays {2}{U}
    assert_eq!(runner.state().players[1].mana_pool.total(), 0);
    accept(&mut runner, P1); // copies
    retarget_the_copy(&mut runner, P1, TargetRef::Object(bear));

    runner.pass_both_players();
    accept(&mut runner, P1); // the copy is P1's, so P1 taps or untaps
    runner.act(GameAction::ChooseBranch { index: 0 }).unwrap();
    assert!(runner.state().objects[&bear].tapped);
    assert!(runner.state().stack.is_empty());
}

#[test]
fn barroom_brawl_is_copied_by_the_opponent_to_the_left() {
    let mut scenario = GameScenario::new_n_player(3, 7);
    scenario.at_phase(Phase::PreCombatMain);
    let mine = scenario.add_creature(P0, "Ox", 2, 9).id();
    let theirs = scenario.add_creature(P1, "Hill Giant", 3, 9).id();
    let brawl = scenario
        .add_spell_to_hand_from_oracle(P0, "Barroom Brawl", false, BARROOM_BRAWL)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();

    runner.cast(brawl).target_objects(&[mine, theirs]).commit();
    for _ in 0..3 {
        runner.act(GameAction::PassPriority).unwrap();
    }
    let damage = |runner: &GameRunner| {
        [mine, theirs].map(|id| runner.state().objects[&id].damage_marked(Reader::Outside))
    };
    assert_eq!(damage(&runner), [3, 2]);
    accept(&mut runner, P1);
    for target in [theirs, mine] {
        assert!(
            matches!(
                runner.state().waiting_for,
                WaitingFor::CopyRetarget { player: P1, .. }
            ),
            "{:?}",
            runner.state().waiting_for
        );
        runner
            .act(GameAction::ChooseTarget {
                target: Some(TargetRef::Object(target)),
            })
            .unwrap();
    }
    assert_eq!(runner.state().stack.len(), 1);
    assert_eq!(runner.state().stack[0].controller, P1);
}
