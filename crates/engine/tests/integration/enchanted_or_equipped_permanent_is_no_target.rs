//! "Create a token that's a copy of equipped creature. That token gains haste", "tap enchanted
//! creature and you become the monarch": the permanent that the Aura or Equipment is attached to
//! isn't a target, whatever other instructions stand beside it. Shroud doesn't matter, and ward
//! asks only for the Aura spell.

use engine::game::game_object::AttachTarget;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::{CastPaymentMode, StackEntryKind, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::{Keyword, WardCost};
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const HELM: &str = "At the beginning of combat on your turn, create a token that's a copy of equipped creature, except the token isn't legendary. That token gains haste.\nEquip {5}";
const MECHANIZED: &str = "Enchant artifact you control\nAt the beginning of your upkeep, create a token that's a copy of enchanted artifact. Then if you control eight or more artifacts with the same name as one another, you win the game.";
const T_45: &str = "When this Equipment enters, you get {E}{E} (two energy counters).\nEquipped creature gets +3/+3 and doesn't untap during its controller's untap step.\nAt the beginning of your upkeep, you may pay {E}. If you do, untap equipped creature, then put your choice of a menace, trample, or lifelink counter on it.\nEquip {3}";
const FALL_FROM_FAVOR: &str = "Enchant creature\nWhen this Aura enters, tap enchanted creature and you become the monarch.\nEnchanted creature doesn't untap during its controller's untap step unless that player is the monarch.";
const SUBJUGATION: &str = "Enchant artifact or creature\nWhen this Aura enters, you may pay {3}. If you do, tap enchanted permanent.\nEnchanted permanent doesn't untap during its controller's untap step.";
const QUIET_DISREPAIR: &str = "Enchant artifact or enchantment\nAt the beginning of your upkeep, choose one —\n• Destroy enchanted permanent.\n• You gain 2 life.";
const JITTE: &str = "Whenever equipped creature deals combat damage, put two charge counters on Umezawa's Jitte.\nRemove a charge counter from Umezawa's Jitte: Choose one —\n• Equipped creature gets +2/+2 until end of turn.\n• Target creature gets -1/-1 until end of turn.\n• You gain 2 life.\nEquip {2}";
const CAPTIVATING_GLANCE: &str = "Enchant creature\nAt the beginning of your end step, clash with an opponent. If you win, gain control of enchanted creature. Otherwise, that player gains control of enchanted creature. (Each clashing player reveals the top card of their library, then puts that card on their choice of the top or bottom. A player wins if their card had a greater mana value.)";
const DISAPPEAR: &str =
    "Enchant creature\n{U}: Return enchanted creature and this Aura to their owners' hands.";
const SWORD_OF_THE_PARUNS: &str = "As long as equipped creature is tapped, tapped creatures you control get +2/+0.\nAs long as equipped creature is untapped, untapped creatures you control get +0/+2.\n{3}: You may tap or untap equipped creature.\nEquip {3}";
const BIND_THE_MONSTER: &str = "Enchant creature\nWhen this Aura enters, tap enchanted creature. It deals damage to you equal to its power.\nEnchanted creature doesn't untap during its controller's untap step.";
const TAMIYOS_COMPLEATION: &str = "Flash\nEnchant artifact, creature, or planeswalker\nWhen this Aura enters, tap enchanted permanent. If it's an Equipment, unattach it.\nEnchanted permanent loses all abilities and doesn't untap during its controller's untap step.";

fn mana(kind: ManaType, count: usize) -> Vec<ManaUnit> {
    vec![ManaUnit::new(kind, ObjectId(0), false, vec![]); count]
}

fn libraries(scenario: &mut GameScenario) {
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Plains"; 8]);
    }
}

fn equipment(scenario: &mut GameScenario, name: &str, text: &str) -> ObjectId {
    scenario
        .add_artifact_from_oracle(P0, name, text)
        .with_subtypes(vec!["Equipment"])
        .id()
}

fn aura(scenario: &mut GameScenario, name: &str, text: &str) -> ObjectId {
    scenario
        .add_creature(P0, name, 0, 0)
        .as_enchantment()
        .with_subtypes(vec!["Aura"])
        .from_oracle_text_with_keywords(&["enchant"], text)
        .id()
}

fn aura_in_hand(scenario: &mut GameScenario, name: &str, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand(P0, name, false)
        .as_enchantment()
        .with_subtypes(vec!["Aura"])
        .with_mana_cost(ManaCost::generic(0))
        .from_oracle_text_with_keywords(&["enchant"], text)
        .id()
}

fn attach(runner: &mut GameRunner, attachment: ObjectId, host: ObjectId) {
    let state = runner.state_mut();
    state.objects.get_mut(&attachment).unwrap().attached_to = Some(AttachTarget::Object(host));
    state
        .objects
        .get_mut(&host)
        .unwrap()
        .attachments
        .push(attachment);
    state.layers_dirty.mark_full();
}

/// Runs the game until `stop`, saying yes to every offer; a question for a target fails.
/// Returns how many ward triggers of `warded` went on the stack.
fn run_until(
    runner: &mut GameRunner,
    warded: Option<ObjectId>,
    stop: impl Fn(&GameRunner) -> bool,
) -> usize {
    let mut ward = std::collections::HashSet::new();
    for _ in 0..120 {
        ward.extend(runner.state().stack.iter().filter_map(|entry| {
            matches!(&entry.kind, StackEntryKind::TriggeredAbility { source_id, .. }
                    if Some(*source_id) == warded)
            .then_some(entry.id)
        }));
        if stop(runner) {
            return ward.len();
        }
        let action = match &runner.state().waiting_for {
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::OptionalEffectChoice { .. } => {
                GameAction::DecideOptionalEffect { accept: true }
            }
            WaitingFor::UnlessPayment { .. } => GameAction::PayUnlessCost { pay: true },
            WaitingFor::ClashCardPlacement { .. } => GameAction::ChooseTopOrBottom { top: true },
            WaitingFor::DeclareAttackers { .. } => {
                runner.declare_attackers(&[]).unwrap();
                continue;
            }
            other => panic!("an unexpected question: {other:?}"),
        };
        runner.act(action).unwrap();
    }
    panic!("never reached: {:?}", runner.state().waiting_for);
}

fn idle_in(phase: Phase) -> impl Fn(&GameRunner) -> bool {
    move |runner| {
        runner.state().phase == phase
            && runner.state().stack.is_empty()
            && matches!(runner.state().waiting_for, WaitingFor::Priority { .. })
    }
}

fn idle(runner: &GameRunner) -> bool {
    runner.state().stack.is_empty()
        && matches!(runner.state().waiting_for, WaitingFor::Priority { .. })
}

fn tokens(runner: &GameRunner, name: &str) -> Vec<ObjectId> {
    let state = runner.state();
    state
        .battlefield
        .iter()
        .copied()
        .filter(|id| state.objects[id].is_token && state.objects[id].name == name)
        .collect()
}

#[test]
fn helm_of_the_host_copies_a_creature_with_shroud() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    libraries(&mut scenario);
    let bears = scenario
        .add_creature(P0, "Grizzly Bears", 2, 2)
        .with_keyword(Keyword::Shroud)
        .id();
    let helm = equipment(&mut scenario, "Helm of the Host", HELM);
    let mut runner = scenario.build();
    attach(&mut runner, helm, bears);
    run_until(&mut runner, None, idle_in(Phase::BeginCombat));
    let made = tokens(&runner, "Grizzly Bears");
    assert_eq!(made.len(), 1, "one copy of the equipped creature");
    assert!(runner.state().objects[&made[0]].has_keyword(&Keyword::Haste));
    assert!(
        !runner.state().objects[&bears].has_keyword(&Keyword::Haste),
        "only the token gains haste"
    );
}

#[test]
fn an_unattached_helm_makes_nothing() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    libraries(&mut scenario);
    let bears = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let sword = equipment(
        &mut scenario,
        "Bonesplitter",
        "Equipped creature gets +2/+0.",
    );
    equipment(&mut scenario, "Helm of the Host", HELM);
    let mut runner = scenario.build();
    attach(&mut runner, sword, bears);
    run_until(&mut runner, None, idle_in(Phase::BeginCombat));
    assert!(tokens(&runner, "Grizzly Bears").is_empty());
}

/// Mechanized Production on an artifact with shroud, `others` more of the same name beside it.
fn mechanized_production(others: usize) -> GameRunner {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::Untap);
    libraries(&mut scenario);
    let bell = scenario
        .add_artifact_from_oracle(P0, "Darksteel Relic", "")
        .with_keyword(Keyword::Shroud)
        .id();
    for _ in 0..others {
        scenario.add_artifact_from_oracle(P0, "Darksteel Relic", "");
    }
    let production = aura(&mut scenario, "Mechanized Production", MECHANIZED);
    let mut runner = scenario.build();
    attach(&mut runner, production, bell);
    run_until(&mut runner, None, |runner| {
        matches!(runner.state().waiting_for, WaitingFor::GameOver { .. })
            || idle_in(Phase::Draw)(runner)
    });
    runner
}

#[test]
fn mechanized_production_copies_an_artifact_with_shroud() {
    let runner = mechanized_production(0);
    assert_eq!(tokens(&runner, "Darksteel Relic").len(), 1);
    assert!(matches!(
        runner.state().waiting_for,
        WaitingFor::Priority { .. }
    ));
}

#[test]
fn mechanized_production_still_wins_with_eight() {
    let runner = mechanized_production(6);
    assert!(
        matches!(
            runner.state().waiting_for,
            WaitingFor::GameOver {
                winner: Some(P0),
                ..
            }
        ),
        "seven and the copy are eight: {:?}",
        runner.state().waiting_for
    );
}

#[test]
fn t_45_untaps_and_marks_a_creature_with_shroud() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::Untap);
    libraries(&mut scenario);
    let soldier = scenario
        .add_creature(P0, "Paladin Danse", 3, 3)
        .with_keyword(Keyword::Shroud)
        .id();
    let armor = equipment(&mut scenario, "T-45 Power Armor", T_45);
    let mut runner = scenario.build();
    attach(&mut runner, armor, soldier);
    runner.state_mut().objects.get_mut(&soldier).unwrap().tapped = true;
    runner.state_mut().players[0].energy = 1;
    run_until(&mut runner, None, |runner| {
        matches!(
            runner.state().waiting_for,
            WaitingFor::ChooseOneOfBranch { .. }
        ) || idle_in(Phase::Draw)(runner)
    });
    runner
        .act(GameAction::ChooseBranch { index: 1 })
        .expect("menace, trample or lifelink is asked for");
    run_until(&mut runner, None, idle);
    let soldier = &runner.state().objects[&soldier];
    assert!(!soldier.tapped);
    assert_eq!(runner.state().players[0].energy, 0);
    assert!(soldier.has_keyword(&Keyword::Trample));
}

/// P0 casts the Aura (free here) at P1's 3/3 with ward {2} and has `spare` mana for the rest.
/// Returns the game, the creature and how often ward triggered.
fn cast_at_a_warded_creature(
    name: &str,
    text: &str,
    spare: usize,
) -> (GameRunner, ObjectId, usize) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    libraries(&mut scenario);
    let host = scenario
        .add_creature(P1, "Patchwork Automaton", 3, 3)
        .with_keyword(Keyword::Ward(WardCost::Mana(ManaCost::generic(2))))
        .id();
    let spell = aura_in_hand(&mut scenario, name, text);
    scenario.with_mana_pool(P0, mana(ManaType::Colorless, spare));
    let mut runner = scenario.build();
    let commit = runner.cast(spell).target_object(host).commit();
    drop(commit);
    let ward = run_until(&mut runner, Some(host), idle);
    assert_eq!(
        runner.state().objects[&spell].attached_to,
        Some(AttachTarget::Object(host)),
        "the Aura is on the creature"
    );
    (runner, host, ward)
}

#[test]
fn ward_asks_once_for_fall_from_favor() {
    let (runner, host, ward) = cast_at_a_warded_creature("Fall from Favor", FALL_FROM_FAVOR, 2);
    assert_eq!(ward, 1);
    assert!(runner.state().objects[&host].tapped);
    assert_eq!(runner.state().monarch, Some(P0));
}

#[test]
fn ward_asks_once_for_bind_the_monster() {
    let (runner, host, ward) = cast_at_a_warded_creature("Bind the Monster", BIND_THE_MONSTER, 2);
    assert_eq!(ward, 1);
    assert!(runner.state().objects[&host].tapped);
    assert_eq!(runner.life(P0), 17, "it deals damage equal to its power");
}

#[test]
fn a_payment_before_it_makes_no_target_either() {
    let (runner, host, ward) = cast_at_a_warded_creature("Weakstone's Subjugation", SUBJUGATION, 5);
    assert_eq!(ward, 1);
    assert!(runner.state().objects[&host].tapped);
}

#[test]
fn tamiyos_compleation_unattaches_the_equipment_it_enchants() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    libraries(&mut scenario);
    let bears = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
    let sword = scenario
        .add_artifact_from_oracle(P1, "Bonesplitter", "Equipped creature gets +2/+0.")
        .with_subtypes(vec!["Equipment"])
        .with_keyword(Keyword::Ward(WardCost::Mana(ManaCost::generic(2))))
        .id();
    let spell = aura_in_hand(&mut scenario, "Tamiyo's Compleation", TAMIYOS_COMPLEATION);
    scenario.with_mana_pool(P0, mana(ManaType::Colorless, 2));
    let mut runner = scenario.build();
    attach(&mut runner, sword, bears);
    let commit = runner.cast(spell).target_object(sword).commit();
    drop(commit);
    let ward = run_until(&mut runner, Some(sword), idle);
    assert_eq!(ward, 1);
    assert!(runner.state().objects[&sword].tapped);
    assert_eq!(runner.state().objects[&sword].attached_to, None);
}

#[test]
fn a_mode_destroys_the_enchanted_permanent_with_shroud() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::Untap);
    libraries(&mut scenario);
    let relic = scenario
        .add_artifact_from_oracle(P1, "Darksteel Relic", "")
        .with_keyword(Keyword::Shroud)
        .id();
    let disrepair = aura(&mut scenario, "Quiet Disrepair", QUIET_DISREPAIR);
    let mut runner = scenario.build();
    attach(&mut runner, disrepair, relic);
    run_until(&mut runner, None, |runner| {
        matches!(
            runner.state().waiting_for,
            WaitingFor::AbilityModeChoice { .. }
        )
    });
    runner
        .act(GameAction::SelectModes { indices: vec![0] })
        .expect("the first mode can be chosen");
    run_until(&mut runner, None, idle);
    assert_eq!(runner.state().objects[&relic].zone, Zone::Graveyard);
    assert_eq!(runner.life(P0), 20);
}

#[test]
fn jitte_pumps_an_equipped_creature_with_shroud() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let bears = scenario
        .add_creature(P0, "Grizzly Bears", 2, 2)
        .with_keyword(Keyword::Shroud)
        .id();
    let ogre = scenario.add_creature(P1, "Gray Ogre", 2, 2).id();
    let jitte = equipment(&mut scenario, "Umezawa's Jitte", JITTE);
    scenario.with_counter(jitte, CounterType::Generic("charge".to_string()), 1);
    let mut runner = scenario.build();
    attach(&mut runner, jitte, bears);
    runner.activate(jitte, 0).modes(&[0]).resolve();
    let state = runner.state();
    assert_eq!(state.objects[&bears].power(Reader::Outside), Some(4));
    assert_eq!(state.objects[&bears].toughness(Reader::Outside), Some(4));
    assert_eq!(state.objects[&ogre].power(Reader::Outside), Some(2));
}

/// The control of a creature of P1's with shroud after the clash of Captivating Glance.
fn glance(top_of_mine: u32, top_of_theirs: u32) -> PlayerId {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PostCombatMain);
    libraries(&mut scenario);
    let prize = scenario
        .add_creature(P1, "Simic Sky Swallower", 6, 6)
        .with_keyword(Keyword::Shroud)
        .id();
    for (player, value) in [(P0, top_of_mine), (P1, top_of_theirs)] {
        scenario
            .add_creature_to_library_top(player, "Hill Giant", 3, 3)
            .with_mana_cost(ManaCost::generic(value));
    }
    let glance = aura(&mut scenario, "Captivating Glance", CAPTIVATING_GLANCE);
    let mut runner = scenario.build();
    attach(&mut runner, glance, prize);
    run_until(&mut runner, None, |runner| {
        runner.state().active_player == P1
    });
    runner.state().objects[&prize].controller
}

#[test]
fn captivating_glance_moves_a_creature_with_shroud() {
    assert_eq!(glance(6, 1), P0, "I win the clash");
}

#[test]
fn disappear_returns_a_creature_with_shroud_and_itself() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let host = scenario
        .add_creature(P1, "Simic Sky Swallower", 6, 6)
        .with_keyword(Keyword::Shroud)
        .id();
    let disappear = aura(&mut scenario, "Disappear", DISAPPEAR);
    scenario.with_mana_pool(P0, mana(ManaType::Blue, 1));
    let mut runner = scenario.build();
    attach(&mut runner, disappear, host);
    runner.activate(disappear, 0).resolve();
    assert_eq!(runner.state().objects[&host].zone, Zone::Hand);
    assert_eq!(runner.state().objects[&disappear].zone, Zone::Hand);
}

#[test]
fn sword_of_the_paruns_untaps_a_creature_with_shroud() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let bears = scenario
        .add_creature(P0, "Grizzly Bears", 2, 2)
        .with_keyword(Keyword::Shroud)
        .id();
    let sword = equipment(&mut scenario, "Sword of the Paruns", SWORD_OF_THE_PARUNS);
    scenario.with_mana_pool(P0, mana(ManaType::Colorless, 3));
    let mut runner = scenario.build();
    attach(&mut runner, sword, bears);
    runner.state_mut().objects.get_mut(&bears).unwrap().tapped = true;
    runner
        .act(GameAction::ActivateAbility {
            source_id: sword,
            ability_index: 0,
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("the ability has no target");
    run_until(&mut runner, None, |runner| {
        matches!(
            runner.state().waiting_for,
            WaitingFor::ChooseOneOfBranch { .. }
        ) || idle(runner)
    });
    runner
        .act(GameAction::ChooseBranch { index: 1 })
        .expect("tap or untap is asked for");
    assert!(!runner.state().objects[&bears].tapped);
}
