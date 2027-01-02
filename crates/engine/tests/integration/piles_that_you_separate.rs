//! CR 700.3: "Separate all permanents target player controls into two piles. That player
//! sacrifices all permanents in the pile of their choice." You separate, somebody else chooses,
//! and what the card says happens to the whole pile at once.

use engine::game::derived_views::{
    derive_filtered_views, PileFate, PilePromptDisplay, PiledObjects,
};
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::visibility::filter_state_for_viewer;
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::{PileSide, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const P2: PlayerId = PlayerId(2);
const LILIANA: &str = "[+1]: Each player discards a card.\n[−2]: Target player sacrifices a creature.\n[−6]: Separate all permanents target player controls into two piles. That player sacrifices all permanents in the pile of their choice.";
const DO_OR_DIE: &str = "Separate all creatures target player controls into two piles. Destroy all creatures in the pile of that player's choice. They can't be regenerated.";
const STEAM_AUGURY: &str = "Reveal the top five cards of your library and separate them into two piles. An opponent chooses one of those piles. Put that pile into your hand and the other into your graveyard.";
const INTRUDE_ON_THE_MIND: &str = "Reveal the top five cards of your library and separate them into two piles. An opponent chooses one of those piles. Put that pile into your hand and the other into your graveyard. Create a 0/0 colorless Thopter artifact creature token with flying, then put a +1/+1 counter on it for each card put into your graveyard this way.";
const SPLIT_THE_SPOILS: &str = "Exile up to five target permanent cards from your graveyard and separate them into two piles. An opponent chooses one of those piles. Put that pile into your hand and the other into your graveyard. (Piles can be empty.)";
const MAKE_AN_EXAMPLE: &str = "Each opponent separates the creatures they control into two piles. For each opponent, you choose one of their piles. Each opponent sacrifices the creatures in their chosen pile. (Piles can be empty.)";
const SIGARDA: &str = "Flying, hexproof\nSpells and abilities your opponents control can't cause you to sacrifice permanents.";
const BLOOD_ARTIST: &str =
    "Whenever this creature or another creature dies, target player loses 1 life and you gain 1 life.";

/// Passes priority until somebody is asked something; `None` when the stack is empty.
fn next_question(runner: &mut GameRunner) -> Option<WaitingFor> {
    for _ in 0..40 {
        match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return None,
            WaitingFor::Priority { .. } => runner.act(GameAction::PassPriority).unwrap(),
            other => return Some(other),
        };
    }
    panic!("the stack never emptied");
}

/// `separator` is asked to separate exactly `objects` and puts `pile_a` on one side.
fn separate(
    runner: &mut GameRunner,
    separator: PlayerId,
    objects: &[ObjectId],
    pile_a: &[ObjectId],
) {
    match next_question(runner) {
        Some(WaitingFor::SeparatePilesPartition {
            player, eligible, ..
        }) => {
            let mut offered: Vec<ObjectId> = eligible.into_iter().collect();
            offered.sort();
            let mut objects = objects.to_vec();
            objects.sort();
            assert_eq!((player, offered), (separator, objects));
        }
        other => panic!("{separator:?} separates: {other:?}"),
    }
    runner
        .act(GameAction::SubmitPilePartition {
            pile_a: pile_a.to_vec(),
        })
        .unwrap();
}

fn choose_pile(runner: &mut GameRunner, chooser: PlayerId, pile: PileSide) {
    match next_question(runner) {
        Some(WaitingFor::SeparatePilesChoice { player, .. }) => assert_eq!(player, chooser),
        other => panic!("{chooser:?} chooses a pile: {other:?}"),
    }
    runner.act(GameAction::ChoosePile { pile }).unwrap();
}

/// What the page is told about the piles when `player` is asked.
fn asked_about(runner: &mut GameRunner, player: PlayerId) -> PilePromptDisplay {
    assert!(next_question(runner).is_some());
    let state = runner.state();
    let filtered = filter_state_for_viewer(state, player);
    derive_filtered_views(state, &filtered, Some(player))
        .pile_prompt
        .expect("a question about piles")
}

fn zones<const N: usize>(runner: &GameRunner, ids: [ObjectId; N]) -> [Zone; N] {
    ids.map(|id| runner.state().objects[&id].zone)
}

#[test]
fn liliana_s_target_sacrifices_the_pile_of_their_choice() {
    for (pile, sacrificed) in [(PileSide::A, true), (PileSide::B, false)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let liliana = scenario
            .add_planeswalker_from_oracle(P0, "Liliana of the Veil", "Liliana", 7, LILIANA)
            .id();
        let mine = scenario.add_creature(P0, "Elk", 3, 3).id();
        let artist = scenario
            .add_creature_from_oracle(P1, "Blood Artist", 0, 1, BLOOD_ARTIST)
            .id();
        let bear = scenario.add_creature(P1, "Bear", 2, 2).id();
        let land = scenario.add_land(P1, "Reef").id();
        let relic = scenario
            .add_artifact_from_oracle(P1, "Relic", "{T}: Add {C}.")
            .id();
        let mut runner = scenario.build();
        runner
            .act(GameAction::ActivateAbility {
                source_id: liliana,
                ability_index: 2,
                payment_mode: Default::default(),
            })
            .unwrap();
        if matches!(
            runner.state().waiting_for,
            WaitingFor::TargetSelection { .. }
        ) {
            runner
                .act(GameAction::ChooseTarget {
                    target: Some(TargetRef::Player(P1)),
                })
                .unwrap();
        }
        separate(
            &mut runner,
            P0,
            &[artist, bear, land, relic],
            &[artist, bear, land],
        );
        assert_eq!(
            asked_about(&mut runner, P1),
            PilePromptDisplay {
                objects: PiledObjects::Permanents(P1),
                chosen: Some(PileFate::Sacrificed),
                other: None,
            }
        );
        choose_pile(&mut runner, P1, pile);

        let (first, second) = if sacrificed {
            (Zone::Graveyard, Zone::Battlefield)
        } else {
            (Zone::Battlefield, Zone::Graveyard)
        };
        assert_eq!(
            zones(&runner, [artist, bear, land, relic]),
            [first, first, first, second]
        );
        assert_eq!(zones(&runner, [mine]), [Zone::Battlefield]);
        // The Artist sees the Bear die only when both go at the same time.
        let deaths = match next_question(&mut runner) {
            Some(WaitingFor::OrderTriggers { triggers, .. }) => triggers.len(),
            Some(WaitingFor::TriggerTargetSelection { .. }) => 1 + runner.state().stack.len(),
            None => 0,
            other => panic!("unexpected question: {other:?}"),
        };
        assert_eq!(deaths, if sacrificed { 2 } else { 0 });
    }
}

#[test]
fn an_empty_pile_may_be_chosen() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let bears = ["Bear", "Ox"].map(|name| scenario.add_creature(P1, name, 2, 2).id());
    let mine = scenario.add_creature(P0, "Elk", 3, 3).id();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Do or Die", false, DO_OR_DIE)
        .id();
    let mut runner = scenario.build();
    runner.cast(spell).target_player(P1).commit();
    separate(&mut runner, P0, &bears, &bears);
    choose_pile(&mut runner, P1, PileSide::B);
    assert!(next_question(&mut runner).is_none());
    assert_eq!(zones(&runner, bears), [Zone::Battlefield; 2]);
    assert_eq!(zones(&runner, [mine]), [Zone::Battlefield]);
}

#[test]
fn do_or_die_destroys_the_chosen_pile() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let [bear, ox] = ["Bear", "Ox"].map(|name| scenario.add_creature(P1, name, 2, 2).id());
    let wall = scenario
        .add_creature(P1, "Wall", 0, 4)
        .indestructible()
        .id();
    let land = scenario.add_land(P1, "Reef").id();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Do or Die", false, DO_OR_DIE)
        .id();
    let mut runner = scenario.build();
    runner.cast(spell).target_player(P1).commit();
    let piles = PilePromptDisplay {
        objects: PiledObjects::Creatures(P1),
        chosen: Some(PileFate::Destroyed),
        other: None,
    };
    assert_eq!(asked_about(&mut runner, P0), piles);
    separate(&mut runner, P0, &[bear, ox, wall], &[ox]);
    assert_eq!(asked_about(&mut runner, P1), piles);
    choose_pile(&mut runner, P1, PileSide::B);
    assert!(next_question(&mut runner).is_none());
    assert_eq!(
        zones(&runner, [bear, ox, wall, land]),
        [
            Zone::Graveyard,
            Zone::Battlefield,
            Zone::Battlefield,
            Zone::Battlefield
        ],
        "destroyed, not sacrificed: the indestructible Wall stays"
    );
}

fn library(scenario: &mut GameScenario, cards: usize) -> Vec<ObjectId> {
    let mut top: Vec<ObjectId> = (0..cards)
        .map(|n| scenario.add_card_to_library_top(P0, &format!("Card {n}")))
        .collect();
    top.reverse();
    top
}

#[test]
fn an_opponent_chooses_the_pile_that_goes_to_the_hand() {
    for players in [2, 3] {
        let mut scenario = GameScenario::new_n_player(players, 5);
        scenario.at_phase(Phase::PreCombatMain);
        let top = library(&mut scenario, 6);
        let spell = scenario
            .add_spell_to_hand_from_oracle(P0, "Steam Augury", true, STEAM_AUGURY)
            .id();
        let mut runner = scenario.build();
        runner.cast(spell).commit();
        let chooser = if players == 3 {
            match next_question(&mut runner) {
                Some(WaitingFor::SeparatePilesChooseOpponent {
                    player, candidates, ..
                }) => assert_eq!((player, candidates), (P0, vec![P1, P2])),
                other => panic!("P0 names the opponent: {other:?}"),
            }
            runner
                .act(GameAction::ChoosePileOpponent { opponent: P2 })
                .unwrap();
            P2
        } else {
            P1
        };
        separate(&mut runner, P0, &top[..5], &top[..2]);
        assert_eq!(
            asked_about(&mut runner, chooser),
            PilePromptDisplay {
                objects: PiledObjects::Cards,
                chosen: Some(PileFate::Hand(P0)),
                other: Some(PileFate::Graveyard),
            }
        );
        choose_pile(&mut runner, chooser, PileSide::A);
        assert!(next_question(&mut runner).is_none());
        assert_eq!(zones(&runner, [top[0], top[1]]), [Zone::Hand; 2]);
        assert_eq!(
            zones(&runner, [top[2], top[3], top[4], top[5]]),
            [
                Zone::Graveyard,
                Zone::Graveyard,
                Zone::Graveyard,
                Zone::Library
            ]
        );
    }
}

#[test]
fn the_instructions_after_the_piles_count_what_was_put_away() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let top = library(&mut scenario, 6);
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Intrude on the Mind", true, INTRUDE_ON_THE_MIND)
        .id();
    let mut runner = scenario.build();
    runner.cast(spell).commit();
    separate(&mut runner, P0, &top[..5], &top[..2]);
    choose_pile(&mut runner, P1, PileSide::A);
    assert!(next_question(&mut runner).is_none());
    assert_eq!(runner.state().players[0].hand.len(), 2);
    let counters: Vec<u32> = runner
        .state()
        .battlefield
        .iter()
        .map(|id| &runner.state().objects[id])
        .filter(|object| object.is_token)
        .map(|thopter| {
            thopter
                .counters(engine::game::object_reads::Reader::Outside)
                .get(&CounterType::Plus1Plus1)
                .copied()
                .unwrap_or(0)
        })
        .collect();
    assert_eq!(
        counters,
        [3],
        "one Thopter with a counter for each of the three cards"
    );
}

#[test]
fn cards_exiled_by_the_spell_are_separated_too() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let buried =
        ["Bear", "Ox", "Elk"].map(|name| scenario.add_creature_to_graveyard(P0, name, 2, 2).id());
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Split the Spoils", false, SPLIT_THE_SPOILS)
        .id();
    let mut runner = scenario.build();
    runner.cast(spell).target_objects(&buried).commit();
    separate(&mut runner, P0, &buried, &buried[..1]);
    choose_pile(&mut runner, P1, PileSide::B);
    assert!(next_question(&mut runner).is_none());
    assert_eq!(
        zones(&runner, buried),
        [Zone::Graveyard, Zone::Hand, Zone::Hand]
    );
}

#[test]
fn every_pile_is_chosen_before_anything_is_sacrificed() {
    let mut scenario = GameScenario::new_n_player(3, 5);
    scenario.at_phase(Phase::PreCombatMain);
    let [bear, ox] = [P1, P2].map(|player| scenario.add_creature(player, "Bear", 2, 2).id());
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Make an Example", false, MAKE_AN_EXAMPLE)
        .id();
    let mut runner = scenario.build();
    runner.cast(spell).commit();
    separate(&mut runner, P1, &[bear], &[bear]);
    separate(&mut runner, P2, &[ox], &[ox]);
    choose_pile(&mut runner, P0, PileSide::A);
    assert_eq!(zones(&runner, [bear, ox]), [Zone::Battlefield; 2]);
    choose_pile(&mut runner, P0, PileSide::A);
    assert!(next_question(&mut runner).is_none());
    assert_eq!(zones(&runner, [bear, ox]), [Zone::Graveyard; 2]);
}

#[test]
fn a_player_who_cannot_be_made_to_sacrifice_keeps_the_chosen_pile() {
    let mut scenario = GameScenario::new_n_player(3, 5);
    scenario.at_phase(Phase::PreCombatMain);
    let sigarda = scenario
        .add_creature_from_oracle(P1, "Sigarda, Host of Herons", 5, 5, SIGARDA)
        .id();
    let [bear, ox, elk] =
        [P1, P2, P2].map(|player| scenario.add_creature(player, "Bear", 2, 2).id());
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Make an Example", false, MAKE_AN_EXAMPLE)
        .id();
    let mut runner = scenario.build();
    runner.cast(spell).commit();
    separate(&mut runner, P1, &[sigarda, bear], &[bear]);
    separate(&mut runner, P2, &[ox, elk], &[ox]);
    choose_pile(&mut runner, P0, PileSide::A);
    choose_pile(&mut runner, P0, PileSide::A);
    assert!(next_question(&mut runner).is_none());
    assert_eq!(
        zones(&runner, [sigarda, bear, ox, elk]),
        [
            Zone::Battlefield,
            Zone::Battlefield,
            Zone::Graveyard,
            Zone::Battlefield
        ]
    );
}
