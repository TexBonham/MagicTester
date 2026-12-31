//! "Target Dinosaur you control deals damage … to another target creature": another than the
//! Dinosaur. The creature with the ability may be the one or the other.

use engine::game::combat::AttackTarget;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;

const TRACKER: &str = "{1}{G}, {T}: Target creature you control fights another target creature.";
const ITZQUINTH: &str = "Haste\nWhen Itzquinth enters, you may pay {2}. When you do, target Dinosaur you control deals damage equal to its power to another target creature.";
const COMBINE_GUILDMAGE: &str = "{1}{G}, {T}: This turn, each creature you control enters with an additional +1/+1 counter on it.\n{1}{U}, {T}: Move a +1/+1 counter from target creature you control onto another target creature you control.";
const RHINO: &str = "Trample\nWhen Rhino enters, destroy target artifact or land. Distribute three +1/+1 counters among up to three other target creatures. They gain trample until end of turn.";
const BOLG: &str = "When Bolg enters, you may sacrifice another creature. When you do, Bolg deals damage equal to that creature's power to another target creature. If excess damage was dealt this way, amass Goblins X, where X is that excess damage. (Put X +1/+1 counters on an Army you control. It's also a Goblin. If you don't control an Army, create a 0/0 black Goblin Army creature token first.)";
const AMY_ROSE: &str = "Haste\nWhenever Amy Rose attacks, attach up to one target Equipment to her. Then up to one other target attacking creature gets +X/+0 until end of turn, where X is Amy Rose's power.";
const STILTZKIN: &str = "Lifelink\n{2}, {T}: Target opponent gains control of another target permanent you control. If they do, you draw a card.";

fn legal(runner: &GameRunner) -> Vec<TargetRef> {
    match &runner.state().waiting_for {
        WaitingFor::TargetSelection { selection, .. }
        | WaitingFor::TriggerTargetSelection { selection, .. } => {
            selection.current_legal_targets.clone()
        }
        other => panic!("a target is chosen, got {other:?}"),
    }
}

fn choose(runner: &mut GameRunner, target: TargetRef) {
    runner
        .act(GameAction::ChooseTarget {
            target: Some(target),
        })
        .expect("a legal target");
}

fn advance_to_the_targets(runner: &mut GameRunner) {
    for _ in 0..12 {
        match runner.state().waiting_for.clone() {
            WaitingFor::TargetSelection { .. } | WaitingFor::TriggerTargetSelection { .. } => break,
            WaitingFor::OptionalEffectChoice { .. } => {
                runner
                    .act(GameAction::DecideOptionalEffect { accept: true })
                    .unwrap();
            }
            WaitingFor::EffectZoneChoice { cards, .. } => {
                runner
                    .act(GameAction::SelectCards {
                        cards: vec![cards[0]],
                    })
                    .unwrap();
            }
            _ => {
                runner.act(GameAction::PassPriority).unwrap();
            }
        }
    }
}

#[test]
fn my_bear_fights_the_tracker_itself() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let tracker = scenario
        .add_creature_from_oracle(P0, "Ulvenwald Tracker", 1, 1, TRACKER)
        .id();
    let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    scenario.add_basic_land(P0, ManaColor::Green);
    scenario.add_basic_land(P0, ManaColor::Green);
    let mut runner = scenario.build();
    runner
        .act(GameAction::ActivateAbility {
            source_id: tracker,
            ability_index: 0,
            payment_mode: CastPaymentMode::Auto,
        })
        .unwrap();
    choose(&mut runner, TargetRef::Object(bear));
    if let WaitingFor::TargetSelection { .. } = runner.state().waiting_for {
        assert_eq!(legal(&runner), [TargetRef::Object(tracker)]);
        choose(&mut runner, TargetRef::Object(tracker));
    }
    runner.advance_until_stack_empty();
    assert!(
        !runner.state().battlefield.contains(&tracker),
        "two damage kill the Tracker"
    );
    assert_eq!(
        runner.state().objects[&bear].damage_marked(Reader::Outside),
        1
    );
}

#[test]
fn another_dinosaur_bites_itzquinth() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let itzquinth = scenario
        .add_creature_to_hand_from_oracle(P0, "Itzquinth, Firstborn of Gishath", 2, 3, ITZQUINTH)
        .with_subtypes(vec!["Dinosaur"])
        .id();
    let colossal = scenario
        .add_creature(P0, "Colossal Dreadmaw", 6, 6)
        .with_subtypes(vec!["Dinosaur"])
        .id();
    let giant = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    scenario.add_basic_land(P0, ManaColor::Red);
    scenario.add_basic_land(P0, ManaColor::Red);
    let mut runner = scenario.build();
    runner.cast(itzquinth).commit();
    advance_to_the_targets(&mut runner);
    assert_eq!(
        legal(&runner),
        [TargetRef::Object(colossal), TargetRef::Object(itzquinth)]
    );
    choose(&mut runner, TargetRef::Object(colossal));
    assert_eq!(
        legal(&runner),
        [TargetRef::Object(giant), TargetRef::Object(itzquinth)]
    );
    choose(&mut runner, TargetRef::Object(itzquinth));
    runner.advance_until_stack_empty();
    assert!(!runner.state().battlefield.contains(&itzquinth));
}

#[test]
fn a_counter_goes_from_the_guildmage_s_friend_to_the_guildmage() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let guildmage = scenario
        .add_creature_from_oracle(P0, "Combine Guildmage", 2, 2, COMBINE_GUILDMAGE)
        .id();
    let bear = scenario
        .add_creature(P0, "Grizzly Bears", 2, 2)
        .with_plus_counters(1)
        .id();
    scenario.add_basic_land(P0, ManaColor::Blue);
    scenario.add_basic_land(P0, ManaColor::Blue);
    let mut runner = scenario.build();
    let outcome = runner
        .activate(guildmage, 1)
        .target_objects(&[bear, guildmage])
        .resolve();
    outcome.assert_counters(bear, CounterType::Plus1Plus1, 0);
    outcome.assert_counters(guildmage, CounterType::Plus1Plus1, 1);
}

/// Behind "target artifact or land", the "other target creatures" are other than Rhino.
#[test]
fn rhino_gives_no_counter_to_itself() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let rhino = scenario
        .add_creature_to_hand_from_oracle(P0, "Rhino, Terrible Trampler", 7, 7, RHINO)
        .id();
    let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let land = scenario.add_basic_land(P1, ManaColor::Red);
    let mut runner = scenario.build();
    runner.cast(rhino).commit();
    advance_to_the_targets(&mut runner);
    assert_eq!(legal(&runner), [TargetRef::Object(land)]);
    choose(&mut runner, TargetRef::Object(land));
    assert_eq!(legal(&runner), [TargetRef::Object(bear)]);
}

/// An Equipment is no creature, so the "other target attacking creature" is other than Amy.
#[test]
fn amy_rose_gives_her_power_to_another_attacker() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let amy = scenario
        .add_creature_from_oracle(P0, "Amy Rose", 3, 3, AMY_ROSE)
        .id();
    let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let hammer = scenario
        .add_artifact_from_oracle(
            P0,
            "Bonesplitter",
            "Equipped creature gets +2/+0.\nEquip {1}",
        )
        .with_subtypes(vec!["Equipment"])
        .id();
    let mut runner = scenario.build();
    runner.advance_to_combat();
    runner
        .declare_attackers(&[
            (amy, AttackTarget::Player(P1)),
            (bear, AttackTarget::Player(P1)),
        ])
        .unwrap();
    advance_to_the_targets(&mut runner);
    assert_eq!(legal(&runner), [TargetRef::Object(hammer)]);
    choose(&mut runner, TargetRef::Object(hammer));
    assert_eq!(legal(&runner), [TargetRef::Object(bear)]);
}

/// The creature that was sacrificed is no target: "another target creature" is other than Bolg.
#[test]
fn bolg_doesn_t_hit_itself() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let bolg = scenario
        .add_creature_to_hand_from_oracle(P0, "Bolg of the North", 5, 5, BOLG)
        .id();
    scenario.add_creature(P0, "Grizzly Bears", 2, 2);
    let giants = [(); 2].map(|()| scenario.add_creature(P1, "Hill Giant", 3, 3).id());
    let mut runner = scenario.build();
    runner.cast(bolg).commit();
    advance_to_the_targets(&mut runner);
    assert_eq!(legal(&runner), giants.map(TargetRef::Object));
}

/// "Another" in front of the first permanent that is chosen is other than the source.
#[test]
fn stiltzkin_can_t_give_itself_away() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let stiltzkin = scenario
        .add_creature_from_oracle(P0, "Stiltzkin, Moogle Merchant", 1, 2, STILTZKIN)
        .id();
    let land = scenario.add_basic_land(P0, ManaColor::White);
    scenario.add_basic_land(P0, ManaColor::White);
    let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let mut runner = scenario.build();
    runner
        .act(GameAction::ActivateAbility {
            source_id: stiltzkin,
            ability_index: 0,
            payment_mode: CastPaymentMode::Auto,
        })
        .unwrap();
    if legal(&runner) == [TargetRef::Player(P1)] {
        choose(&mut runner, TargetRef::Player(P1));
    }
    let offered = legal(&runner);
    assert!(
        offered.contains(&TargetRef::Object(land)) && offered.contains(&TargetRef::Object(bear))
    );
    assert!(!offered.contains(&TargetRef::Object(stiltzkin)));
}
