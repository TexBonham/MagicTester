//! CR 107.14: "You may pay one or more {E}. If you do, ..." The amount is chosen as it is paid, at
//! least one, and nothing is offered to a player without energy.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const AETHER_REFINERY: &str = "If you would get one or more {E} (energy counters), you get twice that many {E} instead.\n{T}: You get {E}, then you may pay one or more {E}. If you do, create an X/X black Aetherborn creature token, where X is the amount of {E} paid this way.";
const TERRITORIAL_AETHERKITE: &str = "Flying, haste\nWhen this creature enters, you get {E}{E} (two energy counters). Then you may pay one or more {E}. When you do, this creature deals that much damage to each other creature.";
const PIA_NALAAR: &str = "Whenever one or more artifact creatures you control deal combat damage to a player, you get {E}{E} (two energy counters).\nAt the beginning of your end step, you may pay one or more {E}. If you do, create an X/X colorless Vehicle artifact token named Nalaar Aetherjet with flying and crew 2, where X is the amount of {E} paid this way.";
const LOCALIZED_DESTRUCTION: &str = "You get {E} (an energy counter), then you may pay one or more {E}. If you do, each creature you control with power equal to the amount of {E} paid this way gains indestructible until end of turn.\nDestroy all creatures.";

/// Passes priority until P0 is asked something; `None` when the stack is empty.
fn next_question(runner: &mut GameRunner) -> Option<WaitingFor> {
    for _ in 0..40 {
        match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return None,
            WaitingFor::Priority { .. } => runner.act(GameAction::PassPriority).unwrap(),
            other => return Some(other),
        };
    }
    panic!("the stack never emptied");
}

fn answer(runner: &mut GameRunner, accept: bool) {
    match next_question(runner) {
        Some(WaitingFor::OptionalEffectChoice { player, .. }) => assert_eq!(player, P0),
        other => panic!("P0 may pay: {other:?}"),
    }
    runner
        .act(GameAction::DecideOptionalEffect { accept })
        .unwrap();
}

/// P0 says yes and pays `amount` of the `energy` they have.
fn pay(runner: &mut GameRunner, energy: u32, amount: u32) {
    answer(runner, true);
    match next_question(runner) {
        Some(WaitingFor::PayAmountChoice {
            player, min, max, ..
        }) => assert_eq!((player, min, max), (P0, 1, energy)),
        other => panic!("P0 chooses how much to pay: {other:?}"),
    }
    assert!(
        runner
            .act(GameAction::SubmitPayAmount { amount: 0 })
            .is_err(),
        "one at least"
    );
    runner.act(GameAction::SubmitPayAmount { amount }).unwrap();
    assert_eq!(runner.state().players[0].energy, energy - amount);
}

fn tokens(runner: &GameRunner) -> Vec<(String, Option<i32>, Option<i32>)> {
    runner
        .state()
        .battlefield
        .iter()
        .map(|id| &runner.state().objects[id])
        .filter(|object| object.is_token)
        .map(|token| {
            (
                token.name.clone(),
                token.power(Reader::Outside),
                token.toughness(Reader::Outside),
            )
        })
        .collect()
}

fn refinery() -> GameRunner {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let refinery = scenario
        .add_artifact_from_oracle(P0, "Aether Refinery", AETHER_REFINERY)
        .id();
    let mut runner = scenario.build();
    runner
        .act(GameAction::ActivateAbility {
            source_id: refinery,
            ability_index: 0,
            payment_mode: Default::default(),
        })
        .unwrap();
    runner
}

#[test]
fn the_refinery_makes_a_creature_as_big_as_the_payment() {
    let mut runner = refinery();
    pay(&mut runner, 2, 2);
    assert!(next_question(&mut runner).is_none());
    assert_eq!(
        tokens(&runner),
        [("Aetherborn".to_string(), Some(2), Some(2))]
    );

    let mut runner = refinery();
    answer(&mut runner, false);
    assert!(next_question(&mut runner).is_none());
    assert_eq!(tokens(&runner), []);
    assert_eq!(runner.state().players[0].energy, 2);
}

#[test]
fn the_kite_deals_that_much_to_every_other_creature() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let [bear, giant] = [("Bear", 3), ("Giant", 4)]
        .map(|(name, size)| scenario.add_creature(P1, name, 2, size).id());
    let kite = scenario
        .add_creature_to_hand_from_oracle(
            P0,
            "Territorial Aetherkite",
            6,
            5,
            TERRITORIAL_AETHERKITE,
        )
        .id();
    let mut runner = scenario.build();
    runner.state_mut().players[0].energy = 1;
    runner.cast(kite).commit();
    pay(&mut runner, 3, 3);
    assert!(next_question(&mut runner).is_none());
    let zones = [bear, giant, kite].map(|id| runner.state().objects[&id].zone);
    assert_eq!(
        zones,
        [Zone::Graveyard, Zone::Battlefield, Zone::Battlefield]
    );
}

#[test]
fn pia_asks_only_with_energy() {
    for energy in [0, 3] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PostCombatMain);
        scenario.add_creature_from_oracle(P0, "Pia Nalaar, Chief Mechanic", 2, 4, PIA_NALAAR);
        let mut runner = scenario.build();
        runner.state_mut().players[0].energy = energy;
        runner.advance_to_phase(Phase::End);
        if energy == 0 {
            let question = next_question(&mut runner);
            assert!(question.is_none(), "nothing can be paid: {question:?}");
            assert_eq!(tokens(&runner), []);
        } else {
            pay(&mut runner, energy, 2);
            assert!(next_question(&mut runner).is_none());
            assert_eq!(
                tokens(&runner),
                [("Nalaar Aetherjet".to_string(), Some(2), Some(2))]
            );
        }
    }
}

#[test]
fn localized_destruction_spares_the_creatures_of_that_power() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let mine: Vec<ObjectId> = [1, 2, 3]
        .map(|power| scenario.add_creature(P0, "Ally", power, 3).id())
        .to_vec();
    let theirs = scenario.add_creature(P1, "Bear", 2, 2).id();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Localized Destruction", false, LOCALIZED_DESTRUCTION)
        .id();
    let mut runner = scenario.build();
    runner.state_mut().players[0].energy = 3;
    runner.cast(spell).commit();
    pay(&mut runner, 4, 2);
    assert!(next_question(&mut runner).is_none());
    let left: Vec<bool> = mine
        .iter()
        .chain([&theirs])
        .map(|id| runner.state().objects[id].zone == Zone::Battlefield)
        .collect();
    assert_eq!(left, [false, true, false, false]);
}
