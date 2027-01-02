//! CR 122.1 + CR 701.10e: "Double the number of each kind of counter you have." The counters are on
//! the player (energy, poison, experience ...), and whatever changes how many counters a player gets
//! changes these, too.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::player::PlayerCounterKind;

const AETHERIC_AMPLIFIER: &str = "{T}: Add one mana of any color.\n{4}, {T}: Choose one. Activate only as a sorcery.\n• Double the number of each kind of counter on target permanent.\n• Double the number of each kind of counter you have.";
const WINDING_CONSTRICTOR: &str = "If one or more counters would be put on an artifact or creature you control, that many plus one of each of those kinds of counters are put on that permanent instead.\nIf you would get one or more counters, you get that many plus one of each of those kinds of counters instead.";
const VORINCLEX: &str = "Trample, haste\nIf you would put one or more counters on a permanent or player, put twice that many of each of those kinds of counters on that permanent or player instead.\nIf an opponent would put one or more counters on a permanent or player, they put half that many of each of those kinds of counters on that permanent or player instead, rounded down.";

/// Three energy, one experience and four poison counters are doubled; `other` is on the
/// battlefield. The answer: what P0 has afterwards, in that order.
fn doubled(other: Option<(&str, &str)>) -> [u32; 3] {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain).with_mana_pool(
        P0,
        (0..4)
            .map(|_| ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]))
            .collect(),
    );
    let amplifier = scenario
        .add_creature(P0, "Aetheric Amplifier", 0, 0)
        .as_artifact()
        .from_oracle_text(AETHERIC_AMPLIFIER)
        .id();
    if let Some((name, text)) = other {
        scenario.add_creature_from_oracle(P0, name, 2, 3, text);
    }
    let mut runner = scenario.build();
    for player in &mut runner.state_mut().players {
        player.energy = 3;
        player.add_player_counters(&PlayerCounterKind::Experience, 1);
        player.add_player_counters(&PlayerCounterKind::Poison, 4);
    }
    runner.activate(amplifier, 1).modes(&[1]).resolve();
    assert_eq!(counters(&runner, P1.0), [3, 1, 4], "the opponent's stay");
    counters(&runner, P0.0)
}

fn counters(runner: &GameRunner, player: u8) -> [u32; 3] {
    let player = &runner.state().players[usize::from(player)];
    [
        player.energy,
        player.player_counter(&PlayerCounterKind::Experience),
        player.player_counter(&PlayerCounterKind::Poison),
    ]
}

#[test]
fn every_kind_of_counter_you_have_is_doubled() {
    assert_eq!(doubled(None), [6, 2, 8]);
}

#[test]
fn what_changes_the_counters_you_get_changes_the_doubling() {
    assert_eq!(
        doubled(Some(("Winding Constrictor", WINDING_CONSTRICTOR))),
        [7, 3, 9]
    );
    assert_eq!(
        doubled(Some(("Vorinclex, Monstrous Raider", VORINCLEX))),
        [9, 3, 12]
    );
}
