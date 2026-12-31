//! CR 400.7 + CR 607.2a: "return them to their owners' graveyards". The graveyard is where the
//! exiled cards go; they come out of exile.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const MNEMONIC_BETRAYAL: &str = "Exile all opponents' graveyards. You may cast spells from among those cards this turn, and mana of any type can be spent to cast them. At the beginning of the next end step, if any of those cards remain exiled, return them to their owners' graveyards.\nExile Mnemonic Betrayal.";
const HOFRI: &str = "Spirits you control get +1/+1 and have trample and haste.\nWhenever another nontoken creature you control dies, exile it. If you do, create a token that's a copy of that creature, except it's a Spirit in addition to its other types and it has \"When this token leaves the battlefield, return the exiled card to its owner's graveyard.\"";
const GRAVEGOUGER: &str = "When this creature enters, exile up to two target cards from a single graveyard.\nWhen this creature leaves the battlefield, return the exiled cards to their owner's graveyard.";
const ALTAR: &str = "{0}: Destroy target creature.";

/// Passes priority and aims a trigger at `targets` until the stack is empty.
fn settle(runner: &mut GameRunner, targets: &[ObjectId]) {
    for _ in 0..32 {
        match runner.state().waiting_for.clone() {
            WaitingFor::TriggerTargetSelection { .. } => {
                runner
                    .act(GameAction::SelectTargets {
                        targets: targets.iter().copied().map(TargetRef::Object).collect(),
                    })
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

fn zones<const N: usize>(runner: &GameRunner, cards: [ObjectId; N]) -> [Zone; N] {
    cards.map(|id| runner.state().objects[&id].zone)
}

fn graveyard(runner: &GameRunner, player: PlayerId) -> Vec<ObjectId> {
    runner.state().players[player.0 as usize]
        .graveyard
        .iter()
        .copied()
        .collect()
}

#[test]
fn borrowed_cards_that_were_not_cast_go_back_to_their_graveyard() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_library_top(P0, &["Forest", "Forest"]);
    let fountain = scenario
        .add_artifact_to_graveyard(P1, "Fountain of Youth")
        .with_mana_cost(ManaCost::zero())
        .id();
    let giant = scenario
        .add_creature_to_graveyard(P1, "Hill Giant", 3, 3)
        .with_mana_cost(ManaCost::generic(4))
        .id();
    let forest = scenario.add_land_to_graveyard(P1, "Forest").id();
    let mine = scenario
        .add_creature_to_graveyard(P0, "Grizzly Bears", 2, 2)
        .id();
    let elsewhere = scenario
        .add_creature_to_exile(P1, "Runeclaw Bear", 2, 2)
        .id();
    let betrayal = scenario
        .add_spell_to_hand_from_oracle(P0, "Mnemonic Betrayal", false, MNEMONIC_BETRAYAL)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.cast(betrayal).commit();
    settle(&mut runner, &[]);
    assert_eq!(zones(&runner, [fountain, giant, forest]), [Zone::Exile; 3]);
    runner.cast(fountain).commit();
    settle(&mut runner, &[]);
    assert_eq!(zones(&runner, [fountain]), [Zone::Battlefield]);

    runner.advance_to_end_step();
    settle(&mut runner, &[]);
    assert_eq!(
        zones(
            &runner,
            [fountain, giant, forest, betrayal, elsewhere, mine]
        ),
        [
            Zone::Battlefield,
            Zone::Graveyard,
            Zone::Graveyard,
            Zone::Exile,
            Zone::Exile,
            Zone::Graveyard
        ]
    );
    assert_eq!(graveyard(&runner, P0), [mine]);
    let mut back = graveyard(&runner, P1);
    back.sort();
    assert_eq!(back, [giant, forest]);
}

/// A card that was cast and exiled again is a new object (Mnemonic Betrayal's ruling): it stays.
#[test]
fn a_card_cast_and_exiled_again_stays_in_exile() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_library_top(P0, &["Forest", "Forest"]);
    let fountain = scenario
        .add_artifact_to_graveyard(P1, "Fountain of Youth")
        .with_mana_cost(ManaCost::zero())
        .id();
    let forest = scenario.add_land_to_graveyard(P1, "Forest").id();
    let betrayal = scenario
        .add_spell_to_hand_from_oracle(P0, "Mnemonic Betrayal", false, MNEMONIC_BETRAYAL)
        .with_mana_cost(ManaCost::zero())
        .id();
    let shrine = scenario
        .add_artifact_from_oracle(P0, "Shrine", "{0}: Exile target artifact.")
        .id();
    let mut runner = scenario.build();
    runner.cast(betrayal).commit();
    settle(&mut runner, &[]);
    runner.cast(fountain).commit();
    settle(&mut runner, &[]);
    runner.activate(shrine, 0).target_object(fountain).resolve();
    settle(&mut runner, &[]);
    assert_eq!(zones(&runner, [fountain, forest]), [Zone::Exile; 2]);
    runner.advance_to_end_step();
    settle(&mut runner, &[]);
    assert_eq!(
        zones(&runner, [fountain, forest]),
        [Zone::Exile, Zone::Graveyard]
    );
}

fn tokens(runner: &GameRunner) -> Vec<ObjectId> {
    let state = runner.state();
    let mut ids: Vec<ObjectId> = state
        .battlefield
        .iter()
        .copied()
        .filter(|id| state.objects[id].is_token)
        .collect();
    ids.sort();
    ids
}

/// Each token returns only the card it was made from (Hofri's ruling).
#[test]
fn a_ghost_that_leaves_puts_its_own_card_into_the_graveyard() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_creature_from_oracle(P0, "Hofri Ghostforge", 4, 5, HOFRI);
    let altar = scenario.add_artifact_from_oracle(P0, "Altar", ALTAR).id();
    let giant = scenario.add_creature(P0, "Hill Giant", 3, 3).id();
    let bears = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let mut runner = scenario.build();

    runner.activate(altar, 0).target_object(giant).resolve();
    settle(&mut runner, &[]);
    let first = tokens(&runner);
    let [ghost] = first[..] else {
        panic!("one token: {first:?}");
    };
    assert_eq!(runner.state().objects[&ghost].name, "Hill Giant");
    assert_eq!(
        runner.state().objects[&ghost].power(Reader::Outside),
        Some(4)
    );
    runner.activate(altar, 0).target_object(bears).resolve();
    settle(&mut runner, &[]);
    assert_eq!(tokens(&runner).len(), 2);
    assert_eq!(zones(&runner, [giant, bears]), [Zone::Exile; 2]);

    runner.activate(altar, 0).target_object(ghost).resolve();
    settle(&mut runner, &[]);
    assert_eq!(
        zones(&runner, [giant, bears]),
        [Zone::Graveyard, Zone::Exile]
    );
    assert_eq!(graveyard(&runner, P0), [giant]);
}

#[test]
fn gravegouger_gives_both_cards_back() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let altar = scenario.add_artifact_from_oracle(P0, "Altar", ALTAR).id();
    let buried = ["Hill Giant", "Grizzly Bears"]
        .map(|name| scenario.add_creature_to_graveyard(P1, name, 2, 2).id());
    let gravegouger = scenario
        .add_creature_to_hand_from_oracle(P0, "Gravegouger", 2, 2, GRAVEGOUGER)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.cast(gravegouger).commit();
    settle(&mut runner, &buried);
    assert_eq!(zones(&runner, buried), [Zone::Exile; 2]);
    runner
        .activate(altar, 0)
        .target_object(gravegouger)
        .resolve();
    settle(&mut runner, &[]);
    assert_eq!(zones(&runner, buried), [Zone::Graveyard; 2]);
    assert_eq!(graveyard(&runner, P1).len(), 2);
}
