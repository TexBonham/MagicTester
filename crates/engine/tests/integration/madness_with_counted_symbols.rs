//! "Madness—Pay six {C}." (Emrakul, the World Anew): the cost is six colorless mana.

use engine::game::scenario::{GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastOfferKind, CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaCostShard, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{activate_until, mana_pool, settle, zone, Answers};

const EMRAKUL: &str = "When you cast this spell, gain control of all creatures target player controls.\nFlying, protection from spells and from permanents that were cast this turn\nWhen Emrakul leaves the battlefield, sacrifice all creatures you control.\nMadness—Pay six {C}.";
const PUTRID_IMP: &str = "Discard a card: This creature gains flying until end of turn.\nThreshold — As long as there are seven or more cards in your graveyard, this creature gets +1/+1 and can't block.";

#[test]
fn a_discarded_emrakul_is_cast_for_six_colorless_mana() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let imp = scenario
        .add_creature_from_oracle(P0, "Putrid Imp", 1, 1, PUTRID_IMP)
        .id();
    let emrakul = scenario
        .add_creature_to_hand(P0, "Emrakul, the World Anew", 12, 12)
        .from_oracle_text_with_keywords(&["flying", "madness", "protection"], EMRAKUL)
        .with_mana_cost(ManaCost::generic(12))
        .id();
    let theirs = scenario.add_vanilla(P1, 2, 2);
    scenario.with_mana_pool(
        P0,
        vec![ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]); 7],
    );
    let mut runner = scenario.build();

    let mut answers = Answers {
        targets: vec![TargetRef::Player(P1)],
        ..Answers::picking(&[emrakul])
    };
    activate_until(&mut runner, imp, 0, "MadnessCastOffer", &mut answers);
    assert_eq!(zone(&runner, emrakul), Zone::Exile);
    match &runner.state().waiting_for {
        WaitingFor::CastOffer {
            kind: CastOfferKind::Madness {
                object_id, cost, ..
            },
            ..
        } => {
            assert_eq!(*object_id, emrakul);
            assert_eq!(
                *cost,
                ManaCost::Cost {
                    shards: vec![ManaCostShard::Colorless; 6],
                    generic: 0
                }
            );
        }
        other => panic!("madness isn't offered: {other:?}"),
    }
    let card_id = runner.state().objects[&emrakul].card_id;
    runner
        .act(GameAction::CastSpellAsMadness {
            object_id: emrakul,
            card_id,
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("six colorless mana are there");
    settle(&mut runner, &mut answers);
    assert_eq!(zone(&runner, emrakul), Zone::Battlefield);
    assert_eq!(runner.state().objects[&theirs].controller, P0);
    assert_eq!(mana_pool(&runner, P0).get(&ManaType::Colorless), Some(&1));
}
