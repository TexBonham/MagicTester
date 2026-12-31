//! "Target activated or triggered ability … from an enchantment source": only the abilities of
//! such a source can be taken, read as the source last existed when it is gone.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaType, ManaUnit};
use engine::types::phase::Phase;

const WEAVER_OF_HARMONY: &str = "Other enchantment creatures you control get +1/+1.\n{G}, {T}: Copy target activated or triggered ability you control from an enchantment source. You may choose new targets for the copy. (Mana abilities can't be targeted.)";
const ABSTRUSE_ARCHAIC: &str = "Vigilance\n{1}, {T}: Copy target activated or triggered ability you control from a colorless source. You may choose new targets for the copy. (Mana abilities can't be targeted.)";
const GREEN_SLIME: &str = "Flash\nWhen this creature enters, counter target activated or triggered ability from an artifact or enchantment source. If a permanent's ability is countered this way, destroy that permanent.\nForetell {G} (During your turn, you may pay {2} and exile this card from your hand face down. Cast it on a later turn for its foretell cost.)";
const RUST: &str =
    "Counter target activated ability from an artifact source. (Mana abilities can't be targeted.)";
const ROD_OF_RUIN: &str = "{3}, {T}: This artifact deals 1 damage to any target.";
const PRODIGAL_SORCERER: &str = "{T}: This creature deals 1 damage to any target.";
const SEAL_OF_FIRE: &str = "Sacrifice this enchantment: It deals 2 damage to any target.";
const AEOLIPILE: &str = "{1}, {T}, Sacrifice this artifact: It deals 2 damage to any target.";

struct Table {
    runner: GameRunner,
    /// Rod of Ruin, Prodigal Sorcerer, Seal of Fire and Aeolipile, with their ability on the stack.
    entries: [ObjectId; 4],
    sources: [ObjectId; 4],
}

/// Player 0 activates four abilities, one of each kind of source; two are sacrificed for theirs.
fn abilities_on_the_stack(extra: impl FnOnce(&mut GameScenario) -> ObjectId) -> (Table, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let sources = [
        scenario
            .add_artifact_from_oracle(P0, "Rod of Ruin", ROD_OF_RUIN)
            .id(),
        scenario
            .add_creature_from_oracle(P0, "Prodigal Sorcerer", 1, 1, PRODIGAL_SORCERER)
            .with_color(vec![engine::types::mana::ManaColor::Blue])
            .id(),
        scenario
            .add_enchantment_from_oracle(P0, "Seal of Fire", SEAL_OF_FIRE)
            .with_color(vec![engine::types::mana::ManaColor::Red])
            .id(),
        scenario
            .add_artifact_from_oracle(P0, "Aeolipile", AEOLIPILE)
            .id(),
    ];
    let extra = extra(&mut scenario);
    for player in [P0, P1] {
        scenario.with_mana_pool(
            player,
            vec![ManaUnit::new(ManaType::Green, ObjectId(0), false, vec![]); 8],
        );
    }
    let mut runner = scenario.build();
    let entries = sources.map(|source_id| {
        runner
            .act(GameAction::ActivateAbility {
                source_id,
                ability_index: 0,
                payment_mode: CastPaymentMode::Auto,
            })
            .unwrap();
        runner
            .act(GameAction::ChooseTarget {
                target: Some(TargetRef::Player(P1)),
            })
            .unwrap();
        runner.state().stack.last().unwrap().id
    });
    (
        Table {
            runner,
            entries,
            sources,
        },
        extra,
    )
}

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
        } => target_slots[selection.current_slot].legal_targets.clone(),
        other => panic!("a target is asked for: {other:?}"),
    }
}

fn refs<const N: usize>(ids: [ObjectId; N]) -> Vec<TargetRef> {
    ids.map(TargetRef::Object).to_vec()
}

#[test]
fn only_the_ability_of_an_enchantment_is_copied() {
    let (mut table, weaver) = abilities_on_the_stack(|scenario| {
        scenario
            .add_creature_from_oracle(P0, "Weaver of Harmony", 2, 2, WEAVER_OF_HARMONY)
            .id()
    });
    let [_, _, seal, _] = table.entries;
    table
        .runner
        .act(GameAction::ActivateAbility {
            source_id: weaver,
            ability_index: 0,
            payment_mode: CastPaymentMode::Auto,
        })
        .unwrap();
    // One legal target alone is taken without a question.
    if table.runner.waiting_for_kind() == "TargetSelection" {
        assert_eq!(offered(&table.runner), refs([seal]));
        table
            .runner
            .act(GameAction::ChooseTarget {
                target: Some(TargetRef::Object(seal)),
            })
            .unwrap();
    }
    let copying = table.runner.state().stack.last().unwrap();
    assert_eq!(copying.ability().unwrap().targets, refs([seal]));
}

#[test]
fn a_colorless_source_is_no_colored_one() {
    let (mut table, archaic) = abilities_on_the_stack(|scenario| {
        scenario
            .add_creature_from_oracle(P0, "Abstruse Archaic", 3, 4, ABSTRUSE_ARCHAIC)
            .id()
    });
    let [rod, _, _, aeolipile] = table.entries;
    table
        .runner
        .act(GameAction::ActivateAbility {
            source_id: archaic,
            ability_index: 0,
            payment_mode: CastPaymentMode::Auto,
        })
        .unwrap();
    assert_eq!(offered(&table.runner), refs([rod, aeolipile]));
}

#[test]
fn green_slime_answers_an_artifact_or_an_enchantment() {
    let (mut table, slime) = abilities_on_the_stack(|scenario| {
        scenario
            .add_creature_to_hand_from_oracle(P1, "Green Slime", 2, 2, GREEN_SLIME)
            .flash()
            .id()
    });
    let [rod, _, seal, aeolipile] = table.entries;
    table.runner.act(GameAction::PassPriority).unwrap();
    table.runner.cast(slime).commit();
    for _ in 0..4 {
        if table.runner.waiting_for_kind() == "TriggerTargetSelection" {
            break;
        }
        table.runner.act(GameAction::PassPriority).unwrap();
    }
    assert_eq!(offered(&table.runner), refs([rod, seal, aeolipile]));
    table
        .runner
        .act(GameAction::ChooseTarget {
            target: Some(TargetRef::Object(rod)),
        })
        .unwrap();
    table.runner.act(GameAction::PassPriority).unwrap();
    table.runner.act(GameAction::PassPriority).unwrap();
    assert!(!table.runner.state().stack.iter().any(|e| e.id == rod));
    assert!(!table.runner.state().battlefield.contains(&table.sources[0]));
}

/// The artifact was sacrificed for its ability; it still was an artifact.
#[test]
fn a_sacrificed_artifact_is_still_the_source() {
    let (mut table, rust) = abilities_on_the_stack(|scenario| {
        scenario
            .add_spell_to_hand_from_oracle(P1, "Rust", true, RUST)
            .id()
    });
    let [_, _, _, aeolipile] = table.entries;
    table.runner.act(GameAction::PassPriority).unwrap();
    let outcome = table.runner.cast(rust).target_object(aeolipile).resolve();
    assert_eq!(outcome.life_delta(P1), -4, "Rod, Sorcerer and Seal remain");
}
