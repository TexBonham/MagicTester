//! "… where X is the amount of damage it dealt to that player": X is the damage of the event.

use engine::game::combat::AttackTarget;
use engine::game::game_object::AttachTarget;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{settle, settle_until, zone, Answers};

const DESMOND: &str = "Menace\nDesmond Miles gets +1/+0 for each other Assassin you control and each Assassin card in your graveyard.\nWhenever Desmond Miles deals combat damage to a player, surveil X, where X is the amount of damage it dealt to that player.";
const WARSINGER: &str = "Vigilance, trample\nWhenever this creature deals combat damage to a player, you may return target creature card with mana value X or less from your graveyard to the battlefield, where X is the amount of damage this creature dealt to that player.";
const MASK: &str = "Whenever equipped creature deals combat damage to a player, it connives X, where X is the amount of damage it dealt to that player. (Draw X cards, then discard X cards. Put a +1/+1 counter on that creature for each nonland card discarded this way.)\nEquip {2}";

fn board() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Plains"; 6]);
    }
    scenario
}

/// Attacks with the creature, which isn't blocked.
fn hit(runner: &mut GameRunner, attacker: ObjectId) {
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(attacker, AttackTarget::Player(P1))])
        .expect("the creature attacks");
    runner.combat_damage();
}

#[test]
fn desmond_surveils_as_much_as_he_dealt() {
    let mut scenario = board();
    let desmond = scenario
        .add_creature_from_oracle(P0, "Desmond Miles", 1, 3, DESMOND)
        .with_subtypes(vec!["Human", "Assassin"])
        .id();
    for _ in 0..2 {
        scenario
            .add_creature(P0, "Ravenous Assassin", 2, 2)
            .with_subtypes(vec!["Assassin"]);
    }
    let mut runner = scenario.build();
    hit(&mut runner, desmond);
    settle_until(&mut runner, "SurveilChoice", &mut Answers::default());
    let WaitingFor::SurveilChoice { cards, .. } = &runner.state().waiting_for else {
        unreachable!()
    };
    assert_eq!(runner.life(P1), 17);
    assert_eq!(cards.len(), 3);
}

#[test]
fn warsinger_returns_a_creature_of_at_most_that_mana_value() {
    let mut scenario = board();
    let warsinger = scenario
        .add_creature_from_oracle(P0, "Venerable Warsinger", 3, 3, WARSINGER)
        .id();
    let [three, four] = [("Gray Ogre", 3), ("Hill Giant", 4)].map(|(name, cost)| {
        scenario
            .add_creature_to_graveyard(P0, name, 2, 2)
            .with_mana_cost(ManaCost::generic(cost))
            .id()
    });
    let mut runner = scenario.build();
    hit(&mut runner, warsinger);
    let mut answers = Answers {
        targets: vec![TargetRef::Object(three), TargetRef::Object(four)],
        accept: true,
        ..Answers::default()
    };
    settle(&mut runner, &mut answers);
    assert_eq!(zone(&runner, three), Zone::Battlefield);
    assert_eq!(zone(&runner, four), Zone::Graveyard);
}

#[test]
fn mask_of_the_schemer_connives_as_much_as_was_dealt() {
    let mut scenario = board();
    let ogre = scenario.add_creature(P0, "Gray Ogre", 2, 2).id();
    let discarded =
        ["Hill Giant", "Craw Wurm"].map(|name| scenario.add_creature_to_hand(P0, name, 3, 3).id());
    let mask = scenario
        .add_artifact_from_oracle(P0, "Mask of the Schemer", MASK)
        .with_subtypes(vec!["Equipment"])
        .id();
    let mut runner = scenario.build();
    let state = runner.state_mut();
    state.objects.get_mut(&mask).unwrap().attached_to = Some(AttachTarget::Object(ogre));
    state.objects.get_mut(&ogre).unwrap().attachments.push(mask);
    state.layers_dirty.mark_full();
    hit(&mut runner, ogre);
    for _ in 0..20 {
        let action = match &runner.state().waiting_for {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => break,
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            _ => GameAction::SelectCards {
                cards: discarded.to_vec(),
            },
        };
        runner.act(action).unwrap();
    }
    assert_eq!(runner.state().players[0].hand.len(), 2, "two drawn");
    assert_eq!(
        runner.state().objects[&ogre].power(Reader::Outside),
        Some(4)
    );
    for card in discarded {
        assert_eq!(zone(&runner, card), Zone::Graveyard);
    }
}
