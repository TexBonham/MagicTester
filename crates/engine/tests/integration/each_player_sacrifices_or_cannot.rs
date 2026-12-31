//! CR 101.4: "Each player sacrifices a creature or planeswalker of their choice. Each player who
//! can't discards a card." Every player chooses first, then everything is sacrificed at once, and
//! only then come the players who couldn't (Plaguecrafter's ruling).

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const PLAGUECRAFTER: &str = "When this creature enters, each player sacrifices a creature or planeswalker of their choice. Each player who can't discards a card.";
const SKULL_STORM: &str = "When you cast this spell, copy it for each time you've cast your commander from the command zone this game.\nEach opponent sacrifices a creature of their choice. Each opponent who can't loses half their life, rounded up.";
const BLOOD_ARTIST: &str =
    "Whenever this creature or another creature dies, target player loses 1 life and you gain 1 life.";

/// Passes priority until somebody is asked something else than a trigger's target (P1 is always
/// targeted); `None` when the stack is empty.
fn next_question(runner: &mut GameRunner) -> Option<WaitingFor> {
    for _ in 0..40 {
        let action = match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return None,
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::TriggerTargetSelection { .. } => GameAction::SelectTargets {
                targets: vec![TargetRef::Player(P1)],
            },
            WaitingFor::OrderTriggers { triggers, .. } => GameAction::OrderTriggers {
                order: (0..triggers.len()).collect(),
            },
            other => return Some(other),
        };
        runner.act(action).unwrap();
    }
    panic!("the stack never emptied");
}

fn pick(runner: &mut GameRunner, card: ObjectId) {
    runner
        .act(GameAction::SelectCards { cards: vec![card] })
        .unwrap();
}

fn assert_sacrifice_question(question: Option<WaitingFor>, asked: PlayerId, offered: &[ObjectId]) {
    let Some(WaitingFor::EffectZoneChoice {
        player, mut cards, ..
    }) = question
    else {
        panic!("{asked:?} chooses what to sacrifice: {question:?}");
    };
    cards.sort();
    let mut offered = offered.to_vec();
    offered.sort();
    assert_eq!((player, cards), (asked, offered));
}

#[test]
fn the_chosen_creatures_die_together() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let [mine, theirs] = [P0, P1].map(|player| {
        scenario
            .add_creature_from_oracle(player, "Blood Artist", 0, 1, BLOOD_ARTIST)
            .id()
    });
    let bear = scenario.add_creature(P1, "Bear", 2, 2).id();
    let crafter = scenario
        .add_creature_to_hand_from_oracle(P0, "Plaguecrafter", 3, 2, PLAGUECRAFTER)
        .id();
    let mut runner = scenario.build();
    runner.cast(crafter).commit();

    assert_sacrifice_question(next_question(&mut runner), P0, &[mine, crafter]);
    pick(&mut runner, mine);
    assert_eq!(
        runner.state().objects[&mine].zone,
        Zone::Battlefield,
        "nothing dies before everybody has chosen"
    );
    assert_sacrifice_question(next_question(&mut runner), P1, &[theirs, bear]);
    pick(&mut runner, theirs);
    for artist in [mine, theirs] {
        assert_eq!(runner.state().objects[&artist].zone, Zone::Graveyard);
    }
    assert!(next_question(&mut runner).is_none());
    // Both Artists saw both deaths: four times one life from P1, two of them back to P1.
    assert_eq!((runner.life(P0), runner.life(P1)), (22, 18));
}

#[test]
fn whoever_cannot_discards_after_the_sacrifices() {
    let mut scenario = GameScenario::new();
    scenario
        .at_phase(Phase::PreCombatMain)
        .with_cards_in_hand(P0, &["Held", "Held"])
        .with_cards_in_hand(P1, &["Held", "Held"]);
    let bear = scenario.add_creature(P0, "Bear", 2, 2).id();
    let crafter = scenario
        .add_creature_to_hand_from_oracle(P0, "Plaguecrafter", 3, 2, PLAGUECRAFTER)
        .id();
    let mut runner = scenario.build();
    runner.cast(crafter).commit();

    assert_sacrifice_question(next_question(&mut runner), P0, &[bear, crafter]);
    pick(&mut runner, bear);
    assert_eq!(runner.state().objects[&bear].zone, Zone::Graveyard);
    match next_question(&mut runner) {
        Some(WaitingFor::DiscardChoice { player, cards, .. }) => {
            assert_eq!((player, cards.len()), (P1, 2));
            pick(&mut runner, cards[0]);
        }
        other => panic!("P1 discards: {other:?}"),
    }
    assert!(next_question(&mut runner).is_none());
    let hands = [0, 1].map(|seat| runner.state().players[seat].hand.len());
    assert_eq!(hands, [2, 1]);
}

#[test]
fn skull_storm_takes_a_creature_or_half_the_life() {
    for creatures in [0, 1, 2] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let bears: Vec<ObjectId> = (0..creatures)
            .map(|_| scenario.add_creature(P1, "Bear", 2, 2).id())
            .collect();
        let mine = scenario.add_creature(P0, "Elk", 3, 3).id();
        let storm = scenario
            .add_spell_to_hand_from_oracle(P0, "Skull Storm", false, SKULL_STORM)
            .id();
        let mut runner = scenario.build();
        runner.cast(storm).commit();
        let question = next_question(&mut runner);
        if creatures == 2 {
            assert_sacrifice_question(question, P1, &bears);
            pick(&mut runner, bears[0]);
            assert!(next_question(&mut runner).is_none());
        } else {
            assert!(question.is_none(), "{question:?}");
        }
        let left = bears
            .iter()
            .filter(|id| runner.state().objects[id].zone == Zone::Battlefield)
            .count();
        assert_eq!(left, bears.len().saturating_sub(1));
        assert_eq!(runner.life(P1), if creatures == 0 { 10 } else { 20 });
        assert_eq!(runner.life(P0), 20);
        assert_eq!(runner.state().objects[&mine].zone, Zone::Battlefield);
    }
}
