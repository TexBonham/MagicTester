//! CR 608.2c: "Return target creature to its owner's hand. If that creature is attacking, you may
//! put it on top of its owner's library instead." The "may" is about the "instead": a no leaves
//! the first instruction ("If you have the city's blessing and choose not to put the target
//! nonland permanent on top of its owner's library, it's returned to its owner's hand", Expel from
//! Orazca's ruling).

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const SWEEP_AWAY: &str = "Return target creature to its owner's hand. If that creature is attacking, you may put it on top of its owner's library instead.";
const ETHER_WELL: &str = "Put target creature on top of its owner's library. If that creature is red, you may put it on the bottom of its owner's library instead.";
const EMERIA_SHEPHERD: &str = "Flying\nLandfall — Whenever a land you control enters, you may return target nonland permanent card from your graveyard to your hand. If that land is a Plains, you may return that nonland permanent card to the battlefield instead.";
const FORSAKEN_CROSSROADS: &str = "This land enters tapped. As it enters, choose a color.\nWhen this land enters, scry 1. If you weren't the starting player, you may untap this land instead.\n{T}: Add one mana of the chosen color.";
const COMPOSER_OF_SPRING: &str = "Constellation — Whenever an enchantment you control enters, you may put a land card from your hand onto the battlefield tapped. If you control six or more enchantments, instead you may put a creature or land card from your hand onto the battlefield tapped.";

/// Resolves the stack, giving `answers` to the offers in turn; every offer must have an answer
/// and the other way round. `target` is what a trigger targets.
fn settle(runner: &mut GameRunner, answers: &[bool], target: Option<ObjectId>) {
    let mut answers = answers.iter();
    for _ in 0..30 {
        let action = match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => {
                assert_eq!(answers.next(), None, "one offer less than expected");
                return;
            }
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::OptionalEffectChoice { player: P0, .. } => {
                GameAction::DecideOptionalEffect {
                    accept: *answers.next().expect("one offer more than expected"),
                }
            }
            WaitingFor::TriggerTargetSelection { .. } => GameAction::SelectTargets {
                targets: target.map(TargetRef::Object).into_iter().collect(),
            },
            other => panic!("unexpected prompt {other:?}"),
        };
        runner.act(action).unwrap();
    }
    panic!("the stack never emptied");
}

#[test]
fn sweep_away_returns_an_attacker_to_hand_after_a_no() {
    for (accept, zone) in [(true, Zone::Library), (false, Zone::Hand)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let attacker = scenario.add_creature(P0, "Bear", 2, 2).id();
        let sweep = scenario
            .add_spell_to_hand_from_oracle(P0, "Sweep Away", true, SWEEP_AWAY)
            .id();
        let mut runner = scenario.build();
        runner.advance_to_combat();
        runner
            .declare_attackers(&[(attacker, AttackTarget::Player(P1))])
            .unwrap();
        runner.cast(sweep).target_object(attacker).commit();
        settle(&mut runner, &[accept], None);
        assert_eq!(runner.state().objects[&attacker].zone, zone, "{accept}");
    }
}

#[test]
fn sweep_away_asks_nothing_about_a_creature_that_does_not_attack() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let bear = scenario.add_creature(P0, "Bear", 2, 2).id();
    let sweep = scenario
        .add_spell_to_hand_from_oracle(P0, "Sweep Away", true, SWEEP_AWAY)
        .id();
    let mut runner = scenario.build();
    runner.cast(sweep).target_object(bear).commit();
    settle(&mut runner, &[], None);
    assert_eq!(runner.state().objects[&bear].zone, Zone::Hand);
}

#[test]
fn ether_well_puts_a_red_creature_on_top_after_a_no() {
    for accept in [true, false] {
        let mut scenario = GameScenario::new();
        scenario
            .at_phase(Phase::PreCombatMain)
            .with_library_top(P1, &["Island", "Island"]);
        let goblin = scenario
            .add_creature(P1, "Goblin", 1, 1)
            .with_color(vec![ManaColor::Red])
            .id();
        let well = scenario
            .add_spell_to_hand_from_oracle(P0, "Ether Well", true, ETHER_WELL)
            .id();
        let mut runner = scenario.build();
        runner.cast(well).target_object(goblin).commit();
        settle(&mut runner, &[accept], None);
        let library = &runner.state().players[1].library;
        assert_eq!(library.len(), 3);
        let end = if accept {
            library.last()
        } else {
            library.iter().next()
        };
        assert_eq!(end.copied(), Some(goblin), "{accept}");
    }
}

/// The instruction is a "may" of its own, so the hand is offered after the battlefield.
#[test]
fn emeria_shepherd_offers_the_hand_after_a_no_to_the_battlefield() {
    for (land, answers, zone) in [
        ("Plains", &[true][..], Zone::Battlefield),
        ("Plains", &[false, true][..], Zone::Hand),
        ("Plains", &[false, false][..], Zone::Graveyard),
        ("Island", &[true][..], Zone::Hand),
    ] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        scenario.add_creature_from_oracle(P0, "Emeria Shepherd", 4, 4, EMERIA_SHEPHERD);
        let bear = scenario.add_creature_to_graveyard(P0, "Bear", 2, 2).id();
        let land = scenario
            .add_land_to_hand(P0, land)
            .as_basic()
            .with_subtypes(vec![land])
            .id();
        let mut runner = scenario.build();
        let card_id = runner.state().objects[&land].card_id;
        runner
            .act(GameAction::PlayLand {
                object_id: land,
                card_id,
            })
            .unwrap();
        settle(&mut runner, answers, Some(bear));
        assert_eq!(runner.state().objects[&bear].zone, zone, "{answers:?}");
    }
}

/// An instruction without any object to share: the scry.
#[test]
fn forsaken_crossroads_scries_after_a_no_to_the_untap() {
    let mut scenario = GameScenario::new();
    scenario
        .at_phase(Phase::PreCombatMain)
        .with_library_top(P0, &["Forest", "Forest"]);
    let land = scenario
        .add_land_to_hand(P0, "Forsaken Crossroads")
        .from_oracle_text(FORSAKEN_CROSSROADS)
        .id();
    let mut runner = scenario.build();
    runner.state_mut().current_starting_player = P1;
    let card_id = runner.state().objects[&land].card_id;
    runner
        .act(GameAction::PlayLand {
            object_id: land,
            card_id,
        })
        .unwrap();
    let mut scried = false;
    for _ in 0..12 {
        let action = match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => break,
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::NamedChoice { options, .. } => GameAction::ChooseOption {
                choice: options[0].clone(),
            },
            WaitingFor::OptionalEffectChoice { .. } => {
                GameAction::DecideOptionalEffect { accept: false }
            }
            WaitingFor::ScryChoice { cards, .. } => {
                scried = true;
                GameAction::SelectCards { cards }
            }
            other => panic!("unexpected prompt {other:?}"),
        };
        runner.act(action).unwrap();
    }
    assert!(scried, "a no leaves the scry");
    assert!(runner.state().objects[&land].tapped);
}

/// "instead you may put a creature or land card": the replacement is the whole offer, so its no
/// isn't followed by a second one for the land.
#[test]
fn composer_of_spring_offers_once() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario
        .add_creature(P0, "Composer of Spring", 1, 3)
        .as_enchantment()
        .from_oracle_text(COMPOSER_OF_SPRING);
    for _ in 0..5 {
        scenario.add_enchantment_from_oracle(P0, "Shrine", "");
    }
    let land = scenario.add_land_to_hand(P0, "Desert").id();
    scenario.add_creature_to_hand(P0, "Bear", 2, 2);
    let shrine = scenario
        .add_enchantment_to_hand_from_oracle(P0, "Shrine", "")
        .id();
    let mut runner = scenario.build();
    runner.cast(shrine).commit();
    settle(&mut runner, &[false], None);
    assert_eq!(runner.state().objects[&land].zone, Zone::Hand);
}
