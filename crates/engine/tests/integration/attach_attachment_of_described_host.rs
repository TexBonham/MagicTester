//! "Attach target Aura or Equipment attached to a creature you control to …": only an attachment
//! that is on such a creature can be taken.

use engine::game::ability_utils::declared_targets_in_chain;
use engine::game::casting::can_cast_object_now;
use engine::game::effects::attach::attach_to;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::{ManaColor, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

const HALVAR: &str = "Creatures you control that are enchanted or equipped have double strike.\nAt the beginning of each combat, you may attach target Aura or Equipment attached to a creature you control to target creature you control.";
const AUTUMN_TAIL: &str = "{1}: Attach target Aura attached to a creature to another creature.";
const HOLY_STRENGTH: &str = "Enchant creature\nEnchanted creature gets +1/+2.";
const CONTAMINATED_GROUND: &str = "Enchant land\nEnchanted land is a Swamp.\nWhenever enchanted land becomes tapped, its controller loses 2 life.";
const BONESPLITTER: &str = "Equipped creature gets +2/+0.\nEquip {1}";

fn aura(scenario: &mut GameScenario, player: PlayerId, name: &str, text: &str) -> ObjectId {
    scenario
        .add_creature(player, name, 0, 0)
        .as_enchantment()
        .with_subtypes(vec!["Aura"])
        .from_oracle_text(text)
        .id()
}

fn equipment(scenario: &mut GameScenario, player: PlayerId) -> ObjectId {
    scenario
        .add_creature(player, "Bonesplitter", 0, 0)
        .as_artifact()
        .with_subtypes(vec!["Equipment"])
        .from_oracle_text(BONESPLITTER)
        .id()
}

/// The legal targets of the slot that is asked now.
fn offered(runner: &GameRunner) -> Vec<TargetRef> {
    match &runner.state().waiting_for {
        WaitingFor::TargetSelection {
            target_slots,
            selection,
            ..
        }
        | WaitingFor::TriggerTargetSelection {
            target_slots,
            selection,
            ..
        } => {
            if selection.current_legal_targets.is_empty() {
                target_slots[selection.current_slot].legal_targets.clone()
            } else {
                selection.current_legal_targets.clone()
            }
        }
        other => panic!("a target is asked for: {other:?}"),
    }
}

fn choose(runner: &mut GameRunner, target: ObjectId) {
    runner
        .act(GameAction::ChooseTarget {
            target: Some(TargetRef::Object(target)),
        })
        .unwrap();
}

fn refs(ids: &[ObjectId]) -> Vec<TargetRef> {
    ids.iter().copied().map(TargetRef::Object).collect()
}

#[test]
fn only_what_is_on_my_creature_can_be_moved() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let halvar = scenario
        .add_creature_from_oracle(P0, "Halvar, God of Battle", 4, 4, HALVAR)
        .id();
    let cadet = scenario.add_creature(P0, "Eager Cadet", 1, 1).id();
    let theirs = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let mine = aura(&mut scenario, P0, "Holy Strength", HOLY_STRENGTH);
    let their_aura_on_mine = aura(&mut scenario, P1, "Holy Strength", HOLY_STRENGTH);
    let splitter = equipment(&mut scenario, P0);
    let _unattached = equipment(&mut scenario, P0);
    let on_theirs = aura(&mut scenario, P1, "Holy Strength", HOLY_STRENGTH);
    let mut runner = scenario.build();
    for (attachment, host) in [
        (mine, cadet),
        (their_aura_on_mine, cadet),
        (splitter, halvar),
        (on_theirs, theirs),
    ] {
        attach_to(runner.state_mut(), attachment, host);
    }
    for _ in 0..6 {
        if runner.waiting_for_kind() == "TriggerTargetSelection" {
            break;
        }
        runner.act(GameAction::PassPriority).unwrap();
    }
    assert_eq!(
        offered(&runner),
        refs(&[mine, their_aura_on_mine, splitter])
    );
    choose(&mut runner, mine);
    assert_eq!(offered(&runner), refs(&[halvar, cadet]));
    choose(&mut runner, halvar);
    for _ in 0..4 {
        let action = match runner.state().waiting_for {
            WaitingFor::OptionalEffectChoice { .. } => {
                GameAction::DecideOptionalEffect { accept: true }
            }
            _ if runner.state().stack.is_empty() => break,
            _ => GameAction::PassPriority,
        };
        runner.act(action).unwrap();
    }
    assert!(runner.state().objects[&halvar].attachments.contains(&mine));
}

/// Only the Aura is a target. The new host is chosen on resolution: another creature than the one
/// the Aura is on, also the source itself, and also one that can't be targeted.
#[test]
fn the_new_host_is_chosen_on_resolution() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let autumn_tail = scenario
        .add_creature_from_oracle(P0, "Autumn-Tail, Kitsune Sage", 4, 5, AUTUMN_TAIL)
        .id();
    let changeling = scenario.add_creature(P1, "Woodland Changeling", 2, 2).id();
    let untargetable = scenario
        .add_creature(P1, "Bristling Boar", 4, 3)
        .with_keyword(Keyword::Shroud)
        .id();
    let on_creature = aura(&mut scenario, P0, "Holy Strength", HOLY_STRENGTH);
    let land = scenario.add_basic_land(P0, ManaColor::White);
    let on_land = aura(
        &mut scenario,
        P0,
        "Contaminated Ground",
        CONTAMINATED_GROUND,
    );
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
    attach_to(runner.state_mut(), on_creature, changeling);
    attach_to(runner.state_mut(), on_land, land);
    runner
        .act(GameAction::ActivateAbility {
            source_id: autumn_tail,
            ability_index: 0,
            payment_mode: CastPaymentMode::Auto,
        })
        .unwrap();
    // The Aura on the creature is the only choice, so it may be taken without a question.
    if runner.waiting_for_kind() == "TargetSelection" {
        assert_eq!(offered(&runner), refs(&[on_creature]));
        choose(&mut runner, on_creature);
    }
    let entry = runner.state().stack.last().expect("the ability is there");
    assert_eq!(
        declared_targets_in_chain(entry.ability().unwrap()),
        refs(&[on_creature]),
        "the new host is no target"
    );
    runner.advance_until_stack_empty();
    let WaitingFor::EffectZoneChoice { cards, .. } = &runner.state().waiting_for else {
        panic!("a host is chosen: {:?}", runner.state().waiting_for);
    };
    let mut hosts = cards.clone();
    hosts.sort();
    assert_eq!(hosts, [autumn_tail, untargetable], "not the present host");
    runner
        .act(GameAction::SelectCards {
            cards: vec![autumn_tail],
        })
        .unwrap();
    runner.advance_until_stack_empty();
    assert!(runner.state().objects[&autumn_tail]
        .attachments
        .contains(&on_creature));
}

/// "A creature or land" isn't read as a host yet; the spell can be cast and moves the Aura.
#[test]
fn enchantment_alteration_can_be_cast() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let giant = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let strength = aura(&mut scenario, P0, "Holy Strength", HOLY_STRENGTH);
    let alteration = scenario
        .add_spell_to_hand_from_oracle(
            P0,
            "Enchantment Alteration",
            true,
            "Attach target Aura attached to a creature or land to another permanent of that type.",
        )
        .id();
    let mut runner = scenario.build();
    attach_to(runner.state_mut(), strength, bear);
    assert!(can_cast_object_now(runner.state(), P0, alteration));
    runner
        .cast(alteration)
        .target_objects(&[strength, giant])
        .resolve();
    assert!(runner.state().objects[&giant]
        .attachments
        .contains(&strength));
}
