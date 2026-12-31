//! CR 611.2a: what an object gains without a stated duration, it keeps as long as it is that
//! object: Gisa's creatures stay decayed, Fated Return's indestructible, Vraska's Treasure stays a
//! Treasure without her. A stated duration still ends (Besmirch).

use engine::game::keywords::has_keyword;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::card_type::CoreType;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{settle, Answers};

const GISA: &str = "If a creature an opponent controls would die, exile it instead.\nAt the beginning of your upkeep, put all creature cards exiled with Gisa onto the battlefield under your control. They gain decayed. (A creature with decayed can't block. When it attacks, sacrifice it at end of combat.)";
const FATED_RETURN: &str = "Put target creature card from a graveyard onto the battlefield under your control. It gains indestructible. If it's your turn, scry 2.";
const BESMIRCH: &str = "Until end of turn, gain control of target creature and it gains haste. Untap and goad that creature.";
const VRASKA: &str = "Deathtouch\nWhenever a nontoken creature an opponent controls dies, you may pay {1}. If you do, return that card to the battlefield tapped under your control. It's a Treasure artifact with \"{T}, Sacrifice this artifact: Add one mana of any color,\" and it loses all other card types.";
const MURDER: &str = "Destroy target creature.";

fn board() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Library Card"; 8]);
    }
    scenario
}

fn spell(scenario: &mut GameScenario, name: &str, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, name, true, text)
        .with_mana_cost(ManaCost::generic(0))
        .id()
}

/// Goes on without attacks to the main phase of the next turn.
fn next_turn(runner: &mut GameRunner) {
    let turn = runner.state().turn_number;
    for _ in 0..80 {
        if runner.state().turn_number > turn && runner.state().phase == Phase::PreCombatMain {
            return;
        }
        let action = match runner.state().waiting_for {
            WaitingFor::DeclareAttackers { .. } => GameAction::DeclareAttackers {
                attacks: vec![],
                bands: vec![],
            },
            _ => GameAction::PassPriority,
        };
        runner.act(action).expect("the turn goes on");
    }
    panic!("no next turn: {:?}", runner.state().waiting_for);
}

fn has(runner: &GameRunner, id: ObjectId, keyword: &Keyword) -> bool {
    has_keyword(&runner.state().objects[&id], keyword)
}

#[test]
fn gisas_creatures_stay_decayed() {
    let mut scenario = board();
    scenario.add_creature_from_oracle(P0, "Gisa, Glorious Resurrector", 4, 4, GISA);
    let giant = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let murder = spell(&mut scenario, "Murder", MURDER);
    let mut runner = scenario.build();
    runner.cast(murder).target_object(giant).resolve();
    assert_eq!(runner.state().objects[&giant].zone, Zone::Exile);
    next_turn(&mut runner);
    next_turn(&mut runner);
    assert_eq!(runner.state().active_player, P0);
    assert_eq!(runner.state().objects[&giant].zone, Zone::Battlefield);
    assert!(has(&runner, giant, &Keyword::Decayed));
    next_turn(&mut runner);
    assert!(has(&runner, giant, &Keyword::Decayed), "it can't block");
}

#[test]
fn fated_returns_creature_stays_indestructible_until_it_leaves() {
    // Without a library P0 has nothing to scry.
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_library_top(P1, &["Library Card"; 8]);
    let giant = scenario
        .add_creature_to_graveyard(P1, "Hill Giant", 3, 3)
        .id();
    let fated_return = spell(&mut scenario, "Fated Return", FATED_RETURN);
    let mut runner = scenario.build();
    runner.cast(fated_return).target_object(giant).commit();
    settle(&mut runner, &mut Answers::default());
    assert!(has(&runner, giant, &Keyword::Indestructible));
    next_turn(&mut runner);
    assert!(has(&runner, giant, &Keyword::Indestructible));
    // CR 400.7: a new object has nothing of it.
    let events = &mut Vec::new();
    engine::game::zones::move_to_zone(runner.state_mut(), giant, Zone::Hand, events);
    engine::game::zones::move_to_zone(runner.state_mut(), giant, Zone::Battlefield, events);
    engine::game::layers::evaluate_layers(runner.state_mut());
    assert!(!has(&runner, giant, &Keyword::Indestructible));
}

#[test]
fn besmirchs_haste_ends_with_the_turn() {
    let mut scenario = board();
    // The goaded Giant can't attack anymore, so nothing has to.
    scenario.at_phase(Phase::PostCombatMain);
    let giant = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let besmirch = spell(&mut scenario, "Besmirch", BESMIRCH);
    let mut runner = scenario.build();
    runner.cast(besmirch).target_object(giant).resolve();
    assert!(has(&runner, giant, &Keyword::Haste));
    assert_eq!(runner.state().objects[&giant].controller, P0);
    next_turn(&mut runner);
    assert!(!has(&runner, giant, &Keyword::Haste));
    assert_eq!(runner.state().objects[&giant].controller, P1);
}

#[test]
fn vraskas_treasure_stays_a_treasure_without_her() {
    let mut scenario = board();
    let vraska = scenario
        .add_creature_from_oracle(P0, "Vraska, the Silencer", 3, 3, VRASKA)
        .id();
    let giant = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let murders = [(); 2].map(|()| spell(&mut scenario, "Murder", MURDER));
    scenario.with_mana_pool(
        P0,
        vec![ManaUnit::new(
            ManaType::Colorless,
            ObjectId(0),
            false,
            vec![],
        )],
    );
    let mut runner = scenario.build();
    let types = |runner: &GameRunner| runner.state().objects[&giant].card_types.clone();
    for (murder, target) in murders.into_iter().zip([giant, vraska]) {
        let mut answers = Answers {
            targets: vec![TargetRef::Object(target)],
            ..Answers::yes()
        };
        runner.cast(murder).target_object(target).commit();
        settle(&mut runner, &mut answers);
        assert_eq!(runner.state().objects[&giant].zone, Zone::Battlefield);
        assert_eq!(types(&runner).core_types, [CoreType::Artifact]);
        assert_eq!(types(&runner).subtypes, ["Treasure"]);
    }
    assert_eq!(runner.state().objects[&vraska].zone, Zone::Graveyard);
}
