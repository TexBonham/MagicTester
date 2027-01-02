//! CR 400.12 + CR 601.2c: "Exile any number of target players' graveyards." Every card of each
//! targeted player's graveyard goes, and nobody's when no player is targeted ("You may choose to
//! target no players while activating the last ability if you just want to draw a card",
//! Stonespeaker Crystal's ruling).

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

const STONESPEAKER_CRYSTAL: &str = "{T}: Add {C}{C}.\n{2}, {T}, Sacrifice this artifact: Exile any number of target players' graveyards. Draw a card.";
const THRABEN_CHARM: &str = "Choose one —\n• Thraben Charm deals damage equal to twice the number of creatures you control to target creature.\n• Destroy target enchantment.\n• Exile any number of target players' graveyards.";

fn graveyards(runner: &GameRunner) -> [usize; 2] {
    [0, 1].map(|seat| runner.state().players[seat].graveyard.len())
}

#[test]
fn each_targeted_players_graveyard_goes() {
    let cases: [(&[PlayerId], [usize; 2]); 4] = [
        (&[P0, P1], [0, 0]),
        (&[P1], [3, 0]),
        (&[P0], [0, 2]),
        (&[], [3, 2]),
    ];
    for (targets, left) in cases {
        let mut scenario = GameScenario::new();
        scenario
            .at_phase(Phase::PreCombatMain)
            .with_library_top(P0, &["Drawn"])
            .with_graveyard(P0, &["Old", "Older"])
            .with_graveyard(P1, &["Theirs", "Theirs too"])
            .with_mana_pool(
                P0,
                vec![ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]); 2],
            );
        let crystal = scenario
            .add_artifact_from_oracle(P0, "Stonespeaker Crystal", STONESPEAKER_CRYSTAL)
            .id();
        let mut runner = scenario.build();
        runner
            .act(GameAction::ActivateAbility {
                source_id: crystal,
                ability_index: 1,
                payment_mode: Default::default(),
            })
            .unwrap();
        runner
            .act(GameAction::SelectTargets {
                targets: targets.iter().copied().map(TargetRef::Player).collect(),
            })
            .unwrap();
        for _ in 0..6 {
            if matches!(runner.state().waiting_for, WaitingFor::Priority { .. })
                && runner.state().stack.is_empty()
            {
                break;
            }
            runner.act(GameAction::PassPriority).unwrap();
        }
        assert_eq!(graveyards(&runner), left, "targeted: {targets:?}");
        assert_eq!(runner.state().players[0].hand.len(), 1, "one card is drawn");
    }
}

#[test]
fn a_mode_of_a_charm_does_the_same() {
    let mut scenario = GameScenario::new();
    scenario
        .at_phase(Phase::PreCombatMain)
        .with_graveyard(P0, &["Old", "Older"])
        .with_graveyard(P1, &["Theirs", "Theirs too"]);
    let charm = scenario
        .add_spell_to_hand_from_oracle(P0, "Thraben Charm", true, THRABEN_CHARM)
        .id();
    let mut runner = scenario.build();
    runner
        .cast(charm)
        .modes(&[2])
        .target_players(&[P0, P1])
        .commit();
    runner.advance_until_stack_empty();
    assert_eq!(graveyards(&runner), [1, 0], "only the Charm itself");
}
