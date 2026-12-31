//! "Madness—{2}{B}, Pay 8 life." (Shadowgrange Archfiend): the life is paid with the mana, and
//! without that much life the card can only go to the graveyard.

use engine::ai_support::legal_actions;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::{AbilityCost, QuantityExpr};
use engine::types::actions::GameAction;
use engine::types::game_state::{CastOfferKind, CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCostShard::Black;
use engine::types::mana::{ManaColor, ManaCost};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{activate_until, settle, tapped, zone, Answers};

const SHADOWGRANGE_ARCHFIEND: &str = "When this creature enters, each opponent sacrifices a creature with the greatest power among creatures they control. You gain life equal to the greatest power among creatures sacrificed this way.\nMadness—{2}{B}, Pay 8 life. (If you discard this card, discard it into exile. When you do, cast it for its madness cost or put it into your graveyard.)";
const PUTRID_IMP: &str = "Discard a card: This creature gains flying until end of turn.\nThreshold — As long as there are seven or more cards in your graveyard, this creature gets +1/+1 and can't block.";

struct Discarded {
    runner: GameRunner,
    archfiend: ObjectId,
    lands: Vec<ObjectId>,
    theirs: ObjectId,
    cast: GameAction,
}

/// Player 0 has discarded the Archfiend and is asked about madness.
fn discard_with_life(life: i32) -> Discarded {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_life(P0, life);
    let lands = (0..4)
        .map(|_| scenario.add_basic_land(P0, ManaColor::Black))
        .collect();
    let imp = scenario
        .add_creature_from_oracle(P0, "Putrid Imp", 1, 1, PUTRID_IMP)
        .id();
    let archfiend = scenario
        .add_creature_to_hand(P0, "Shadowgrange Archfiend", 8, 4)
        .from_oracle_text_with_keywords(&["Madness"], SHADOWGRANGE_ARCHFIEND)
        .with_mana_cost(ManaCost::Cost {
            shards: vec![Black],
            generic: 6,
        })
        .id();
    let theirs = scenario.add_vanilla(P1, 4, 4);
    let mut runner = scenario.build();
    let mut answers = Answers::picking(&[archfiend]);
    activate_until(&mut runner, imp, 0, "MadnessCastOffer", &mut answers);
    assert_eq!(zone(&runner, archfiend), Zone::Exile);
    let cast = GameAction::CastSpellAsMadness {
        object_id: archfiend,
        card_id: runner.state().objects[&archfiend].card_id,
        payment_mode: CastPaymentMode::Auto,
    };
    Discarded {
        runner,
        archfiend,
        lands,
        theirs,
        cast,
    }
}

#[test]
fn shadowgrange_archfiend_costs_mana_and_life() {
    let mut game = discard_with_life(20);
    let WaitingFor::CastOffer {
        kind: CastOfferKind::Madness {
            cost, other_cost, ..
        },
        ..
    } = &game.runner.state().waiting_for
    else {
        unreachable!("madness is offered");
    };
    assert_eq!(
        *cost,
        ManaCost::Cost {
            shards: vec![Black],
            generic: 2
        }
    );
    assert_eq!(
        other_cost.as_deref(),
        Some(&AbilityCost::PayLife {
            amount: QuantityExpr::Fixed { value: 8 }
        })
    );
    assert!(legal_actions(game.runner.state()).contains(&game.cast));

    game.runner.act(game.cast).expect("it can be paid");
    settle(&mut game.runner, &mut Answers::default());
    assert_eq!(zone(&game.runner, game.archfiend), Zone::Battlefield);
    let paid = game.lands.iter().filter(|id| tapped(&game.runner, **id));
    assert_eq!(paid.count(), 3);
    assert_eq!(zone(&game.runner, game.theirs), Zone::Graveyard);
    assert_eq!(game.runner.life(P0), 20 - 8 + 4);
}

#[test]
fn with_seven_life_it_goes_to_the_graveyard() {
    let mut game = discard_with_life(7);
    assert!(!legal_actions(game.runner.state()).contains(&game.cast));
    assert!(game.runner.act(game.cast).is_err());
    game.runner
        .act(GameAction::DecideOptionalEffect { accept: false })
        .expect("it is declined");
    assert_eq!(zone(&game.runner, game.archfiend), Zone::Graveyard);
    assert_eq!(game.runner.life(P0), 7);
}
