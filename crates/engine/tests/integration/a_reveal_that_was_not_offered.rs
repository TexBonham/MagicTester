//! CR 608.2c: "you may look at the top card … If it shares a creature type with this creature, you
//! may reveal it. If you do, …": the "if you do" asks for the reveal. When the reveal wasn't
//! offered, the yes to the look doesn't stand in for it.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const SHAMAN: &str = "Kinship — At the beginning of your upkeep, you may look at the top card of your library. If it shares a creature type with this creature, you may reveal it. If you do, create a 2/2 green Wolf creature token.";
const MERGE_ELF: &str = "Landship — At the beginning of your upkeep, you may look at the top card of your library. If it's a land, you may reveal it. If you do, create a 1/1 green Elf Warrior creature token.\nKinfall — Whenever a creature enters the battlefield under your control, if it shares a creature type with Plane-Merge Elf, creatures you control get +1/+1 until end of turn.";
const TRASH: &str = "Take Out the Trash deals 3 damage to target creature or planeswalker. If you control a Raccoon, you may discard a card. If you do, draw a card.";
const JOURNEY: &str = "You may put any number of land cards from your hand onto the battlefield. Then if you control eight or more lands, you may discard a card. If you do, return Journey to the Oracle to its owner's hand.";

/// P0's upkeep with this creature and that card on top of the library.
fn upkeep(name: &str, text: &str, elf_on_top: bool) -> GameRunner {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::Untap);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Library Card"; 6]);
    }
    scenario
        .add_creature_from_oracle(P0, name, 2, 2, text)
        .with_subtypes(vec!["Elf", "Shaman"]);
    if elf_on_top {
        scenario
            .add_creature_to_library_top(P0, "Elvish Warrior", 2, 3)
            .with_subtypes(vec!["Elf", "Warrior"]);
    } else {
        scenario.add_land_to_library_top(P0, "Test Land");
    }
    let mut runner = scenario.build();
    runner.state_mut().all_creature_types = ["Elf", "Shaman", "Warrior"].map(String::from).to_vec();
    runner.advance_to_upkeep();
    runner
}

/// Answers the offers in this order until the stack is empty: how many were made.
fn answer(runner: &mut GameRunner, answers: &[bool]) -> usize {
    let mut offers = 0;
    for _ in 0..40 {
        match runner.state().waiting_for.clone() {
            WaitingFor::OptionalEffectChoice { .. } => {
                let accept = *answers.get(offers).expect("no further offer");
                offers += 1;
                runner
                    .act(GameAction::DecideOptionalEffect { accept })
                    .expect("the answer");
            }
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return offers,
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).expect("pass");
            }
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    panic!("the ability never resolved");
}

fn tokens(runner: &GameRunner, name: &str) -> usize {
    let names = runner.battlefield_names();
    names.iter().filter(|found| *found == name).count()
}

#[test]
fn wolf_skull_shaman_makes_a_wolf_only_for_a_reveal() {
    for (elf_on_top, answers, wolves) in [
        (true, &[true, true][..], 1),
        (true, &[true, false][..], 0),
        (true, &[false][..], 0),
        (false, &[true][..], 0),
        (false, &[false][..], 0),
    ] {
        let mut runner = upkeep("Wolf-Skull Shaman", SHAMAN, elf_on_top);
        assert_eq!(runner.state().stack.len(), 1);
        assert_eq!(answer(&mut runner, answers), answers.len());
        assert_eq!(
            tokens(&runner, "Wolf"),
            wolves,
            "an Elf on top: {elf_on_top}, answers {answers:?}"
        );
    }
}

#[test]
fn plane_merge_elf_makes_a_token_only_for_a_land() {
    for (elf_on_top, answers, warriors) in [(true, &[true][..], 0), (false, &[true, true][..], 1)] {
        let mut runner = upkeep("Plane-Merge Elf", MERGE_ELF, elf_on_top);
        assert_eq!(answer(&mut runner, answers), answers.len());
        assert_eq!(tokens(&runner, "Elf Warrior"), warriors);
    }
}

/// P0 has six or seven lands and puts one more onto the battlefield from the hand.
#[test]
fn journey_to_the_oracle_comes_back_only_for_a_discard() {
    for (lands, back) in [(6, false), (7, true)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        for _ in 0..lands {
            scenario.add_land(P0, "Test Land");
        }
        let land = scenario.add_land_to_hand(P0, "Test Land").id();
        let spare = scenario.add_card_to_hand(P0, "Spare Card");
        let journey = scenario
            .add_spell_to_hand_from_oracle(P0, "Journey to the Oracle", false, JOURNEY)
            .id();
        let mut runner = scenario.build();
        let outcome = runner
            .cast(journey)
            .accept_optional()
            .effect_zone(&[land])
            .resolve();
        let zone = |id: ObjectId| outcome.state().objects[&id].zone;
        assert_eq!(zone(land), Zone::Battlefield);
        let (spell, card) = if back {
            (Zone::Hand, Zone::Graveyard)
        } else {
            (Zone::Graveyard, Zone::Hand)
        };
        assert_eq!((zone(journey), zone(spare)), (spell, card), "{lands} lands");
    }
}

/// The instruction before the offer needn't be a "may": the damage is done, the discard isn't
/// offered without a Raccoon, and nothing is drawn.
#[test]
fn take_out_the_trash_draws_only_for_a_discard() {
    for (raccoon, drawn) in [(false, 0), (true, 1)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        scenario.with_library_top(P0, &["Library Card"; 6]);
        let mut mine = scenario.add_creature(P0, "Test Beast", 2, 2);
        if raccoon {
            mine.with_subtypes(vec!["Raccoon"]);
        }
        let victim = scenario.add_creature(P1, "Test Victim", 3, 3).id();
        let spare = scenario.add_card_to_hand(P0, "Spare Card");
        let trash = scenario
            .add_spell_to_hand_from_oracle(P0, "Take Out the Trash", true, TRASH)
            .id();
        let mut runner = scenario.build();
        let library = runner.state().players[0].library.len();
        let outcome = runner
            .cast(trash)
            .target_object(victim)
            .accept_optional()
            .resolve();
        let state = outcome.state();
        assert_eq!(state.objects[&victim].zone, Zone::Graveyard);
        assert_eq!(state.objects[&spare].zone == Zone::Graveyard, raccoon);
        assert_eq!(library - state.players[0].library.len(), drawn);
    }
}
