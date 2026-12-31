//! "For each opponent, exile up to one target card from that player's graveyard": one card of each
//! opponent, none of mine, and none has to be chosen.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::card_type::CoreType;
use engine::types::counter::CounterType;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const P2: PlayerId = PlayerId(2);
const TASHA: &str = "Whenever you cast a spell you don't own, create a 3/3 black Demon creature token.\n[+1]: Draw a card. For each opponent, exile up to one target instant or sorcery card from that player's graveyard and put a page counter on it.\n[−3]: You may cast a spell from among cards in exile with page counters on them without paying its mana cost.\nTasha, the Witch Queen can be your commander.";
const ASSIMILATE: &str = "For each opponent, assimilate up to one target creature card from that player's graveyard that was put there from the battlefield this turn. (Put it onto the battlefield under your control with a +1/+1 counter. It's a Borg artifact creature and loses all other creature types.)";

fn counters(runner: &GameRunner, id: ObjectId, kind: &CounterType) -> u32 {
    let object = &runner.state().objects[&id];
    object
        .counters(Reader::Outside)
        .get(kind)
        .copied()
        .unwrap_or(0)
}

/// Answers every question until the stack is empty: each target question with the wanted card that
/// it offers, or with none. Returns the cards that each question offered. Behind another
/// instruction ("draw a card") the game names the opponent first, who is the only choice.
fn answer(runner: &mut GameRunner, wanted: &[ObjectId]) -> Vec<Vec<ObjectId>> {
    let mut offers = Vec::new();
    for _ in 0..40 {
        match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return offers,
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            WaitingFor::TargetSelection {
                player,
                target_slots,
                selection,
                ..
            }
            | WaitingFor::TriggerTargetSelection {
                player,
                target_slots,
                selection,
                ..
            } => {
                assert_eq!(player, P0);
                if let [opponent @ TargetRef::Player(_)] =
                    selection.current_legal_targets.as_slice()
                {
                    runner
                        .act(GameAction::ChooseTarget {
                            target: Some(opponent.clone()),
                        })
                        .expect("the only opponent offered");
                    continue;
                }
                let slot = &target_slots[selection.current_slot];
                assert!(slot.optional, "up to one");
                let offer: Vec<ObjectId> = selection
                    .current_legal_targets
                    .iter()
                    .map(|target| match target {
                        TargetRef::Object(id) => *id,
                        TargetRef::Player(player) => panic!("no player is a target: {player:?}"),
                    })
                    .collect();
                let target = offer.iter().copied().find(|id| wanted.contains(id));
                offers.push(offer);
                runner
                    .act(GameAction::ChooseTarget {
                        target: target.map(TargetRef::Object),
                    })
                    .expect("the card can be chosen");
            }
            other => panic!("an unexpected question: {other:?}"),
        }
    }
    panic!("the stack never emptied");
}

fn tasha(scenario: &mut GameScenario) -> ObjectId {
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_library_top(P0, &["Plains"; 3]);
    scenario
        .add_planeswalker_from_oracle(P0, "Tasha, the Witch Queen", "Tasha", 4, TASHA)
        .id()
}

fn plus_one(runner: &mut GameRunner, tasha: ObjectId) {
    runner
        .act(GameAction::ActivateAbility {
            source_id: tasha,
            ability_index: 0,
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("Tasha's first ability can be activated");
}

#[test]
fn tasha_exiles_one_spell_card_of_each_opponent() {
    let mut scenario = GameScenario::new_n_player(3, 42);
    let tasha = tasha(&mut scenario);
    let mut spell = |player, name: &str, instant| {
        scenario
            .add_spell_to_graveyard(player, name, instant)
            .from_oracle_text("Draw a card.")
            .id()
    };
    let mine = spell(P0, "Opt", true);
    let theirs = [spell(P1, "Shock", true), spell(P1, "Divination", false)];
    let third = spell(P2, "Lava Spike", false);
    let creature = scenario
        .add_creature_to_graveyard(P2, "Grizzly Bears", 2, 2)
        .id();
    let mut runner = scenario.build();
    plus_one(&mut runner, tasha);
    let offers = answer(&mut runner, &[theirs[1], third]);
    assert_eq!(offers, [theirs.to_vec(), vec![third]]);
    let page = CounterType::Generic("page".to_string());
    for id in [theirs[1], third] {
        assert_eq!(runner.state().objects[&id].zone, Zone::Exile);
        assert_eq!(counters(&runner, id, &page), 1);
    }
    for id in [mine, theirs[0], creature] {
        assert_eq!(runner.state().objects[&id].zone, Zone::Graveyard);
    }
    assert_eq!(runner.state().players[0].hand.len(), 1);
    assert_eq!(
        runner.state().objects[&tasha].loyalty(Reader::Outside),
        Some(5)
    );
}

#[test]
fn tasha_draws_a_card_when_no_graveyard_holds_a_spell() {
    let mut scenario = GameScenario::new();
    let tasha = tasha(&mut scenario);
    scenario
        .add_spell_to_graveyard(P0, "Opt", true)
        .from_oracle_text("Draw a card.");
    let mut runner = scenario.build();
    plus_one(&mut runner, tasha);
    assert!(answer(&mut runner, &[]).iter().all(Vec::is_empty));
    assert_eq!(runner.state().players[0].hand.len(), 1);
}

#[test]
fn assimilate_the_wounded_takes_one_dead_creature_of_each_opponent() {
    let mut scenario = GameScenario::new_n_player(3, 42);
    scenario.at_phase(Phase::PreCombatMain);
    let mut creature = |player, name: &str| {
        scenario
            .add_creature(player, name, 2, 2)
            .with_subtypes(vec!["Bear"])
            .id()
    };
    let mine = creature(P0, "Runeclaw Bear");
    let theirs = [creature(P1, "Grizzly Bears"), creature(P1, "Bear Cub")];
    let third = creature(P2, "Forest Bear");
    let long_dead = scenario
        .add_creature_to_graveyard(P2, "Hill Giant", 3, 3)
        .id();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Assimilate the Wounded", true, ASSIMILATE)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    runner.state_mut().all_creature_types = vec!["Bear".to_string(), "Borg".to_string()];
    let mut events = Vec::new();
    for id in [mine, theirs[0], theirs[1], third] {
        engine::game::zones::move_to_zone(runner.state_mut(), id, Zone::Graveyard, &mut events);
    }
    let card_id = runner.state().objects[&spell].card_id;
    runner
        .act(GameAction::CastSpell {
            object_id: spell,
            card_id,
            targets: vec![],
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("Assimilate the Wounded can be cast");
    let offers = answer(&mut runner, &[theirs[0], third]);
    assert_eq!(offers, [theirs.to_vec(), vec![third]]);
    for id in [theirs[0], third] {
        let object = &runner.state().objects[&id];
        assert_eq!(object.zone, Zone::Battlefield);
        assert_eq!(object.controller, P0);
        assert_eq!(object.power(Reader::Outside), Some(3));
        assert!(object.card_types.core_types.contains(&CoreType::Artifact));
        assert_eq!(object.card_types.subtypes, ["Borg"]);
    }
    for id in [mine, theirs[1], long_dead] {
        assert_eq!(runner.state().objects[&id].zone, Zone::Graveyard);
    }
}
