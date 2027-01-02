//! CR 608.2c: "For each creature card exiled this way, create a token that's a copy of it." Every
//! repetition copies the one card it is for, not all the exiled cards again.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;
use engine::types::TargetRef;

const FOGGY_SWAMP_VISIONS: &str = "As an additional cost to cast this spell, waterbend {X}. (While paying a waterbend cost, you can tap your artifacts and creatures to help. Each one pays for {1}.)\nExile X target creature cards from graveyards. For each creature card exiled this way, create a token that's a copy of it. At the beginning of your next end step, sacrifice those tokens.";
const HOUR_OF_ETERNITY: &str = "Exile X target creature cards from your graveyard. For each card exiled this way, create a token that's a copy of that card, except it's a 4/4 black Zombie.";

/// Casts `spell` with X as the number of `targets` and resolves it.
fn cast_for(runner: &mut GameRunner, spell: ObjectId, targets: &[ObjectId]) {
    runner
        .act(GameAction::CastSpell {
            object_id: spell,
            card_id: runner.state().objects[&spell].card_id,
            targets: vec![],
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("begin the cast");
    for _ in 0..8 {
        let action = match &runner.state().waiting_for {
            WaitingFor::ChooseXValue { .. } => GameAction::ChooseX {
                value: targets.len() as u32,
            },
            WaitingFor::TargetSelection { .. } => GameAction::SelectTargets {
                targets: targets.iter().map(|id| TargetRef::Object(*id)).collect(),
            },
            WaitingFor::ManaPayment { .. } => GameAction::PassPriority,
            WaitingFor::Priority { .. } => break,
            other => panic!("unexpected prompt {other:?}"),
        };
        runner.act(action).unwrap();
    }
    assert_eq!(runner.state().stack.len(), 1, "the spell is cast");
    runner.advance_until_stack_empty();
    for id in targets {
        assert_eq!(runner.state().objects[id].zone, Zone::Exile);
    }
}

/// The names of P0's tokens, in order.
fn tokens(runner: &GameRunner) -> Vec<String> {
    let state = runner.state();
    let mut names: Vec<_> = state
        .battlefield
        .iter()
        .map(|id| &state.objects[id])
        .filter(|object| object.is_token && object.controller == P0)
        .map(|object| object.name.clone())
        .collect();
    names.sort();
    names
}

fn mana(count: usize) -> Vec<ManaUnit> {
    vec![ManaUnit::new(ManaType::Black, ObjectId(0), false, vec![]); count]
}

#[test]
fn two_exiled_cards_make_two_tokens_and_both_go() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let giant = scenario
        .add_creature_to_graveyard(P0, "Hill Giant", 3, 3)
        .id();
    let elk = scenario.add_creature_to_graveyard(P1, "Elk", 3, 3).id();
    let left = scenario.add_creature_to_graveyard(P1, "Ox", 2, 4).id();
    let visions = scenario
        .add_spell_to_hand(P0, "Foggy Swamp Visions", false)
        .with_mana_cost(ManaCost::Cost {
            shards: vec![ManaCostShard::Black],
            generic: 0,
        })
        .from_oracle_text_with_keywords(&["Waterbend"], FOGGY_SWAMP_VISIONS)
        .id();
    scenario.with_mana_pool(P0, mana(3));
    let mut runner = scenario.build();
    cast_for(&mut runner, visions, &[giant, elk]);
    assert_eq!(tokens(&runner), ["Elk", "Hill Giant"]);
    assert_eq!(runner.state().objects[&left].zone, Zone::Graveyard);
    for _ in 0..40 {
        if runner.state().phase == Phase::End && runner.state().stack.is_empty() {
            break;
        }
        match runner.state().waiting_for {
            WaitingFor::DeclareAttackers { .. } => {
                runner.declare_attackers(&[]).unwrap();
            }
            _ => {
                runner.act(GameAction::PassPriority).unwrap();
            }
        }
    }
    assert_eq!(tokens(&runner), Vec::<String>::new());
}

#[test]
fn three_exiled_cards_make_three_zombies() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let dead =
        ["Bear", "Elk", "Wurm"].map(|name| scenario.add_creature_to_graveyard(P0, name, 2, 2).id());
    let hour = scenario
        .add_spell_to_hand_from_oracle(P0, "Hour of Eternity", false, HOUR_OF_ETERNITY)
        .with_mana_cost(ManaCost::Cost {
            shards: vec![ManaCostShard::X, ManaCostShard::X, ManaCostShard::Black],
            generic: 0,
        })
        .id();
    scenario.with_mana_pool(P0, mana(7));
    let mut runner = scenario.build();
    cast_for(&mut runner, hour, &dead);
    assert_eq!(tokens(&runner), ["Bear", "Elk", "Wurm"]);
    let state = runner.state();
    for object in state.battlefield.iter().map(|id| &state.objects[id]) {
        assert_eq!(
            (
                object.power(Reader::Outside),
                object.toughness(Reader::Outside)
            ),
            (Some(4), Some(4))
        );
        assert_eq!(object.color, [ManaColor::Black]);
        assert_eq!(object.card_types.subtypes, ["Zombie"]);
    }
}
