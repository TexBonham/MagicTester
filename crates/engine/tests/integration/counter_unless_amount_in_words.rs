//! "Counter target spell unless its controller pays ...", where the amount is stated in words:
//! "mana equal to the greatest power among creatures you control" (Repulsive Mutation) and
//! "twice {X}" (Thassa's Intervention).

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::AbilityCost;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCostShard::{self, Blue, Green, X};
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

use crate::support::deck_play::{cast, power_toughness, settle, settle_until, zone, Answers};

const REPULSIVE_MUTATION: &str = "Put X +1/+1 counters on target creature you control. Then counter up to one target spell unless its controller pays mana equal to the greatest power among creatures you control.";
const THASSAS_INTERVENTION: &str = "Choose one —\n• Look at the top X cards of your library. Put up to two of them into your hand and the rest on the bottom of your library in a random order.\n• Counter target spell unless its controller pays twice {X}.";

fn cost(shards: &[ManaCostShard]) -> ManaCost {
    ManaCost::Cost {
        shards: shards.to_vec(),
        generic: 0,
    }
}

fn mana(kind: ManaType, count: usize) -> Vec<ManaUnit> {
    vec![ManaUnit::new(kind, ObjectId(0), false, vec![]); count]
}

struct Board {
    runner: GameRunner,
    answer: ObjectId,
    creature: ObjectId,
    spell: ObjectId,
}

/// Player 0 holds the instant and has a 3/3; player 1 holds a free instant and has `floating` mana.
fn board(name: &str, text: &str, shards: &[ManaCostShard], floating: usize) -> Board {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let creature = scenario.add_vanilla(P0, 3, 3);
    let answer = scenario
        .add_spell_to_hand_from_oracle(P0, name, true, text)
        .with_mana_cost(cost(shards))
        .id();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P1, "Angel's Mercy", true, "You gain 7 life.")
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut pool = mana(ManaType::Blue, 4);
    pool.extend(mana(ManaType::Green, 1));
    scenario.with_mana_pool(P0, pool);
    scenario.with_mana_pool(P1, mana(ManaType::Colorless, floating));
    Board {
        runner: scenario.build(),
        answer,
        creature,
        spell,
    }
}

fn announce(runner: &mut GameRunner, spell: ObjectId) {
    let card_id = runner.state().objects[&spell].card_id;
    runner
        .act(GameAction::CastSpell {
            object_id: spell,
            card_id,
            targets: vec![],
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("the spell is cast");
}

/// Player 1's spell is on the stack and player 0 has priority.
fn respond_to(runner: &mut GameRunner, spell: ObjectId) {
    runner
        .act(GameAction::PassPriority)
        .expect("player 1 may act");
    announce(runner, spell);
    while runner.state().waiting_for.acting_player() != Some(P0) {
        runner
            .act(GameAction::PassPriority)
            .expect("player 0 may answer");
    }
}

/// The generic mana that `player` is asked for.
fn asked_for(runner: &GameRunner, player: PlayerId) -> u32 {
    match &runner.state().waiting_for {
        WaitingFor::UnlessPayment {
            player: payer,
            cost: AbilityCost::Mana { cost },
            ..
        } => {
            assert_eq!(*payer, player);
            cost.mana_value()
        }
        other => panic!("nobody is asked to pay: {other:?}"),
    }
}

/// The counters come first, so the 3/3 is a 5/5 when the amount is counted.
#[test]
fn repulsive_mutation_asks_for_the_greatest_power() {
    for pays in [true, false] {
        let Board {
            mut runner,
            answer,
            creature,
            spell,
        } = board(
            "Repulsive Mutation",
            REPULSIVE_MUTATION,
            &[X, Green, Blue],
            5,
        );
        respond_to(&mut runner, spell);
        let life = runner.life(P1);
        let mut answers = Answers {
            x: 2,
            accept: pays,
            ..Answers::targeting(&[creature, spell])
        };
        announce(&mut runner, answer);
        settle_until(&mut runner, "UnlessPayment", &mut answers);
        assert_eq!(power_toughness(&runner, creature), (5, 5));
        assert_eq!(asked_for(&runner, P1), 5);
        settle(&mut runner, &mut answers);
        assert_eq!(runner.life(P1), life + if pays { 7 } else { 0 });
        assert_eq!(zone(&runner, spell), Zone::Graveyard);
    }
}

/// "Up to one target spell": without a spell on the stack it is two counters.
#[test]
fn repulsive_mutation_needs_no_spell() {
    let Board {
        mut runner,
        answer,
        creature,
        ..
    } = board(
        "Repulsive Mutation",
        REPULSIVE_MUTATION,
        &[X, Green, Blue],
        0,
    );
    let mut answers = Answers {
        x: 2,
        ..Answers::targeting(&[creature])
    };
    cast(&mut runner, answer, &mut answers);
    assert_eq!(power_toughness(&runner, creature), (5, 5));
    assert_eq!(answers.count("UnlessPayment"), 0);
}

#[test]
fn thassas_intervention_asks_for_twice_x() {
    let Board {
        mut runner,
        answer,
        spell,
        ..
    } = board(
        "Thassa's Intervention",
        THASSAS_INTERVENTION,
        &[X, Blue, Blue],
        3,
    );
    respond_to(&mut runner, spell);
    let life = runner.life(P1);
    let mut answers = Answers {
        x: 2,
        modes: vec![1],
        ..Answers::targeting(&[spell])
    };
    announce(&mut runner, answer);
    settle_until(&mut runner, "UnlessPayment", &mut answers);
    assert_eq!(asked_for(&runner, P1), 4);
    settle(&mut runner, &mut answers);
    assert_eq!(runner.life(P1), life);
    assert_eq!(zone(&runner, spell), Zone::Graveyard);
}
