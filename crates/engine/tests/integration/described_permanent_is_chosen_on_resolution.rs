//! "Untap a creature you control", "a token that's a copy of an enchantment you control",
//! "remove a counter from a creature you control": without the word "target" the permanent is
//! chosen as the ability resolves. Shroud doesn't matter, and nothing "becomes the target".

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;

const WHITE_PLUME: &str = "When this creature enters, you take the initiative.\nAt the beginning of each opponent's upkeep, untap a creature you control. If you've completed a dungeon, untap all creatures you control instead.";
const CALIX: &str = "Constellation — Whenever Calix or another enchantment you control enters, put a +1/+1 counter on target creature.\nWhenever Calix or an enchanted creature you control deals combat damage to a player, you may create a token that's a copy of a nonlegendary enchantment you control. Do this only once each turn.";
const TEFERI: &str = "[+1]: Draw a card. At the beginning of the next end step, untap up to two lands.\n[−3]: Put target nonland permanent into its owner's library third from the top.";
const WARDEN: &str = "Flying\nThis creature enters with two shield counters on it.\nWhenever this creature enters or attacks, you may remove a counter from a creature or planeswalker you control. If you do, draw a card and create a 1/1 green and white Citizen creature token.";
const HYDE: &str = "At the beginning of your upkeep, choose one —\n• Put a +1/+1 counter on Mister Hyde.\n• Remove a counter from a creature you control. If you do, draw a card.";
const SAHEELI: &str =
    "[+1]: Scry 1. You may tap an untapped artifact you control. If you do, draw a card.";

/// Passes priority until `stop`, answering no question on the way.
fn pass_until(runner: &mut GameRunner, stop: impl Fn(&GameRunner) -> bool) {
    for _ in 0..80 {
        if stop(runner) {
            return;
        }
        match runner.state().waiting_for {
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            WaitingFor::DeclareAttackers { .. } => {
                runner.declare_attackers(&[]).unwrap();
            }
            _ => panic!("an unexpected question: {:?}", runner.state().waiting_for),
        }
    }
    panic!("never reached: {:?}", runner.state().waiting_for);
}

fn libraries(scenario: &mut GameScenario) {
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Plains"; 8]);
    }
}

fn tap(runner: &mut GameRunner, ids: &[ObjectId]) {
    for id in ids {
        runner.state_mut().objects.get_mut(id).unwrap().tapped = true;
    }
}

fn choice(runner: &GameRunner) -> Option<Vec<ObjectId>> {
    match &runner.state().waiting_for {
        WaitingFor::ChooseFromZoneChoice { cards, .. }
        | WaitingFor::EffectZoneChoice { cards, .. } => Some(cards.clone()),
        _ => None,
    }
}

#[test]
fn a_creature_with_shroud_is_untapped() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::End);
    libraries(&mut scenario);
    let plume = scenario
        .add_creature_from_oracle(P0, "White Plume Adventurer", 3, 3, WHITE_PLUME)
        .id();
    let shrouded = scenario
        .add_creature(P0, "Simic Sky Swallower", 6, 6)
        .with_keyword(Keyword::Shroud)
        .id();
    let mut runner = scenario.build();
    tap(&mut runner, &[shrouded]);
    pass_until(&mut runner, |runner| {
        runner.state().phase == Phase::Draw && runner.state().active_player == P1
    });
    assert!(!runner.state().objects[&shrouded].tapped);
    assert!(!runner.state().objects[&plume].tapped);
}

#[test]
fn the_creature_is_chosen_as_the_ability_resolves() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::End);
    libraries(&mut scenario);
    let plume = scenario
        .add_creature_from_oracle(P0, "White Plume Adventurer", 3, 3, WHITE_PLUME)
        .id();
    let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let mut runner = scenario.build();
    tap(&mut runner, &[plume, bear]);
    pass_until(&mut runner, |runner| choice(runner).is_some());
    assert!(
        runner.state().stack.is_empty() || runner.state().resolving_stack_entry.is_some(),
        "the ability is resolving"
    );
    assert_eq!(choice(&runner), Some(vec![plume, bear]));
    runner
        .act(GameAction::SelectCards { cards: vec![bear] })
        .unwrap();
    assert!(!runner.state().objects[&bear].tapped);
    assert!(runner.state().objects[&plume].tapped);
}

#[test]
fn the_enchantment_to_copy_is_chosen_on_resolution() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::BeginCombat);
    libraries(&mut scenario);
    let calix = scenario
        .add_creature_from_oracle(P0, "Calix, Guided by Fate", 2, 3, CALIX)
        .as_legendary()
        .id();
    for name in ["Glorious Anthem", "Intangible Virtue"] {
        scenario.add_enchantment_from_oracle(P0, name, "");
    }
    let mut runner = scenario.build();
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(calix, engine::game::combat::AttackTarget::Player(P1))])
        .unwrap();
    for _ in 0..12 {
        match runner.state().waiting_for {
            WaitingFor::OptionalEffectChoice { .. } => {
                runner
                    .act(GameAction::DecideOptionalEffect { accept: true })
                    .unwrap();
                break;
            }
            WaitingFor::DeclareBlockers { .. } => {
                runner.declare_blockers(&[]).unwrap();
            }
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            _ => panic!("a target was asked for: {:?}", runner.state().waiting_for),
        }
    }
    let offered = choice(&runner).expect("the enchantment is chosen now");
    assert_eq!(offered.len(), 2);
    runner
        .act(GameAction::SelectCards {
            cards: vec![offered[1]],
        })
        .unwrap();
    let state = runner.state();
    assert!(state.battlefield.iter().any(|id| {
        state.objects[id].is_token && state.objects[id].name == state.objects[&offered[1]].name
    }));
}

#[test]
fn teferi_s_lands_are_chosen_at_the_end_step_on_resolution() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    libraries(&mut scenario);
    let teferi = scenario
        .add_planeswalker_from_oracle(P0, "Teferi, Hero of Dominaria", "Teferi", 4, TEFERI)
        .id();
    let lands = [0, 1, 2].map(|_| scenario.add_basic_land(P0, ManaColor::Blue));
    let mut runner = scenario.build();
    tap(&mut runner, &lands);
    runner
        .act(GameAction::ActivateAbility {
            source_id: teferi,
            ability_index: 0,
            payment_mode: CastPaymentMode::Auto,
        })
        .unwrap();
    pass_until(&mut runner, |runner| runner.state().phase == Phase::End);
    pass_until(&mut runner, |runner| choice(runner).is_some());
    assert_eq!(choice(&runner), Some(lands.to_vec()));
    runner
        .act(GameAction::SelectCards {
            cards: vec![lands[0], lands[2]],
        })
        .unwrap();
    assert_eq!(
        lands.map(|land| runner.state().objects[&land].tapped),
        [false, true, false]
    );
}

#[test]
fn a_counter_is_removed_from_the_creature_chosen_on_resolution() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    libraries(&mut scenario);
    let warden = scenario
        .add_creature_to_hand_from_oracle(P0, "Sanctuary Warden", 5, 5, WARDEN)
        .id();
    let bear = scenario
        .add_creature(P0, "Grizzly Bears", 2, 2)
        .with_plus_counters(1)
        .id();
    scenario.add_creature(P0, "Hill Giant", 3, 3);
    let mut runner = scenario.build();
    runner.cast(warden).commit();
    for _ in 0..8 {
        match runner.state().waiting_for {
            WaitingFor::OptionalEffectChoice { .. } => {
                runner
                    .act(GameAction::DecideOptionalEffect { accept: true })
                    .unwrap();
                break;
            }
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            _ => panic!("a target was asked for: {:?}", runner.state().waiting_for),
        }
    }
    let mut offered = choice(&runner).expect("the creature is chosen now");
    offered.sort();
    let mut expected = vec![warden, bear];
    expected.sort();
    assert_eq!(offered, expected, "the Giant has no counter");
    runner
        .act(GameAction::SelectCards { cards: vec![bear] })
        .unwrap();
    runner.advance_until_stack_empty();
    let state = runner.state();
    assert_eq!(
        state.objects[&bear]
            .counters(engine::game::object_reads::Reader::Outside)
            .get(&CounterType::Plus1Plus1)
            .copied()
            .unwrap_or(0),
        0
    );
    assert_eq!(state.players[0].hand.len(), 1);
}

#[test]
fn without_a_counter_there_is_no_card() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    libraries(&mut scenario);
    scenario.add_creature_from_oracle(P0, "Mister Hyde, Monster Within", 2, 2, HYDE);
    let mut runner = scenario.build();
    pass_until(&mut runner, |runner| {
        matches!(runner.state().waiting_for, WaitingFor::ModeChoice { .. })
            || (runner.state().active_player == P0 && runner.state().phase == Phase::Upkeep)
    });
    if let WaitingFor::ModeChoice { .. } = runner.state().waiting_for {
        runner
            .act(GameAction::SelectModes { indices: vec![1] })
            .unwrap();
    }
    let hand = runner.state().players[0].hand.len();
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().players[0].hand.len(), hand);
}

#[test]
fn saheeli_can_be_activated_without_an_artifact() {
    for (artifact, cards) in [(false, 0), (true, 1)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        libraries(&mut scenario);
        let saheeli = scenario
            .add_planeswalker_from_oracle(P0, "Saheeli, Filigree Master", "Saheeli", 3, SAHEELI)
            .id();
        if artifact {
            scenario.add_artifact_from_oracle(P0, "Ornament", "");
        }
        let mut runner = scenario.build();
        runner
            .act(GameAction::ActivateAbility {
                source_id: saheeli,
                ability_index: 0,
                payment_mode: CastPaymentMode::Auto,
            })
            .expect("nothing is targeted");
        for _ in 0..8 {
            match runner.state().waiting_for.clone() {
                WaitingFor::OptionalEffectChoice { .. } => {
                    assert!(artifact, "there is nothing to tap");
                    runner
                        .act(GameAction::DecideOptionalEffect { accept: true })
                        .unwrap();
                }
                WaitingFor::ScryChoice { cards, .. } => {
                    runner.act(GameAction::SelectCards { cards }).unwrap();
                }
                WaitingFor::Priority { .. } if runner.state().stack.is_empty() => break,
                WaitingFor::Priority { .. } => {
                    runner.act(GameAction::PassPriority).unwrap();
                }
                other => panic!("a target was asked for: {other:?}"),
            }
        }
        assert_eq!(runner.state().players[0].hand.len(), cards);
    }
}
