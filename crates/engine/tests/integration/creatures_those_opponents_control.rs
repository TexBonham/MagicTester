//! "Choose any number of target opponents. … X is the number of creatures those opponents
//! control": the creatures of all chosen players together.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::card_type::CoreType;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaCostShard, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

use crate::support::deck_play::{cast, Answers};

const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);
const COPPERCOATS: &str = "Strive — This spell costs {1}{W} more to cast for each target beyond the first.\nChoose any number of target opponents. Create X 1/1 white Human Soldier creature tokens, where X is the number of creatures those opponents control.";
const INTERROGATION: &str = "This spell costs {W}{U} more to cast for each target beyond the first.\nChoose any number of target players. Investigate X times, where X is the total number of creatures those players control.";

/// Four players with one, two, three and four creatures, the spell in the first one's hand with
/// just the mana for it.
fn table(name: &str, text: &str, cost: ManaCost, mana: &[ManaType]) -> (GameRunner, ObjectId) {
    let mut scenario = GameScenario::new_n_player(4, 42);
    scenario.at_phase(Phase::PreCombatMain);
    for (player, count) in [(P0, 1), (P1, 2), (P2, 3), (P3, 4)] {
        for _ in 0..count {
            scenario.add_creature(player, "Grizzly Bears", 2, 2);
        }
    }
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, name, true, text)
        .with_mana_cost(cost)
        .id();
    let pool = mana
        .iter()
        .map(|kind| ManaUnit::new(*kind, ObjectId(0), false, vec![]))
        .collect();
    scenario.with_mana_pool(P0, pool);
    (scenario.build(), spell)
}

fn cast_at(runner: &mut GameRunner, spell: ObjectId, players: &[PlayerId]) {
    let mut answers = Answers {
        targets: players.iter().copied().map(TargetRef::Player).collect(),
        ..Answers::default()
    };
    cast(runner, spell, &mut answers);
}

fn mine(runner: &GameRunner, name: &str) -> usize {
    let state = runner.state();
    state
        .battlefield
        .iter()
        .map(|id| &state.objects[id])
        .filter(|object| object.controller == P0 && object.name == name)
        .count()
}

#[test]
fn coppercoats_counts_the_creatures_of_both_chosen_opponents() {
    let cost = || ManaCost::Cost {
        shards: vec![ManaCostShard::White],
        generic: 2,
    };
    for (targets, mana, soldiers) in [
        (vec![P1, P2], 5, 5),
        (vec![P3], 3, 4),
        (vec![P1, P2, P3], 7, 9),
        (vec![], 3, 0),
    ] {
        let (mut runner, spell) = table(
            "Call the Coppercoats",
            COPPERCOATS,
            cost(),
            &vec![ManaType::White; mana],
        );
        cast_at(&mut runner, spell, &targets);
        assert_eq!(
            mine(&runner, "Human Soldier"),
            soldiers,
            "chosen: {targets:?}"
        );
        assert_eq!(runner.state().players[0].mana_pool.total(), 0);
    }
}

#[test]
fn officious_interrogation_investigates_for_the_creatures_of_all_chosen_players() {
    let (mut runner, spell) = table(
        "Officious Interrogation",
        INTERROGATION,
        ManaCost::Cost {
            shards: vec![ManaCostShard::White, ManaCostShard::Blue],
            generic: 0,
        },
        &[
            ManaType::White,
            ManaType::Blue,
            ManaType::White,
            ManaType::Blue,
        ],
    );
    cast_at(&mut runner, spell, &[P0, P2]);
    assert_eq!(mine(&runner, "Clue"), 4);
    let state = runner.state();
    assert!(state
        .battlefield
        .iter()
        .map(|id| &state.objects[id])
        .filter(|object| object.name == "Clue")
        .all(|object| object.card_types.core_types == [CoreType::Artifact]));
}
