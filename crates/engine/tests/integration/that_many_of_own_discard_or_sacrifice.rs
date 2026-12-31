//! CR 608.2c: "discard up to two cards. If you do, draw that many cards" in a triggered ability
//! counts the cards discarded, not the amount of the event that triggered it (a lore counter, the
//! damage dealt). The same with a sacrifice.

use engine::game::combat::AttackTarget;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaType;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const FABLE: &str = "(As this Saga enters and after your draw step, add a lore counter.)\nI — Create a 2/2 red Goblin Shaman creature token with \"Whenever this token attacks, create a Treasure token.\"\nII — You may discard up to two cards. If you do, draw that many cards.\nIII — Exile this Saga, then return it to the battlefield transformed under your control.";
const WAR_OF_THE_SPARK: &str = "(As this Saga enters and after your draw step, add a lore counter. Sacrifice after III.)\nI — Each player may put a planeswalker or Zombie card from War of the Spark from their hand or graveyard onto the battlefield.\nII — Sacrifice any number of creatures and/or planeswalkers. Each opponent sacrifices that many creatures and/or planeswalkers.\nIII — Exile up to one target Bolas. Proliferate three times.";
const SEPHIROTH: &str = "Flying\nSuper Nova — As this creature transforms into Sephiroth, One-Winged Angel, you get an emblem with \"Whenever a creature dies, target opponent loses 1 life and you gain 1 life.\"\nWhenever Sephiroth attacks, you may sacrifice any number of other creatures. If you do, draw that many cards.";
const NEHEB: &str = "Trample\nWhenever Neheb deals combat damage to a player or planeswalker, you may discard any number of cards. If you do, draw that many cards and add that much {R}. Until end of turn, you don't lose this mana as steps and phases end.";
const SHOCKER: &str = "Whenever this creature deals damage to a player, that player discards all the cards in their hand, then draws that many cards.";
const RMS_TITANIC: &str = "Flying, trample\nWhen RMS Titanic deals combat damage to a player, sacrifice it and create that many Treasure tokens.\nCrew 3 (Tap any number of creatures you control with total power 3 or more: This Vehicle becomes an artifact creature until end of turn.)";

fn game(phase: Phase, players: u8) -> GameScenario {
    let mut scenario = GameScenario::new_n_player(players, 42);
    scenario.at_phase(phase);
    for seat in 0..players {
        scenario.with_library_top(PlayerId(seat), &["Plains"; 12]);
    }
    scenario
}

fn hand_of(scenario: &mut GameScenario, player: PlayerId, count: usize) -> Vec<ObjectId> {
    (0..count)
        .map(|_| scenario.add_card_to_hand(player, "Forest"))
        .collect()
}

/// Plays on to `until` with an empty stack: attacks with `attackers`, says yes to every "you may"
/// and picks what `picks` names among the cards offered.
fn play_on(
    runner: &mut GameRunner,
    attackers: &[ObjectId],
    picks: &[ObjectId],
    until: Phase,
) -> usize {
    let mut choices = 0;
    for _ in 0..80 {
        let action = match &runner.state().waiting_for {
            WaitingFor::Priority { .. }
                if runner.state().phase == until && runner.state().stack.is_empty() =>
            {
                return choices;
            }
            WaitingFor::DeclareAttackers { .. } => GameAction::DeclareAttackers {
                attacks: attackers
                    .iter()
                    .map(|id| (*id, AttackTarget::Player(P1)))
                    .collect(),
                bands: vec![],
            },
            WaitingFor::DeclareBlockers { .. } => GameAction::DeclareBlockers {
                assignments: vec![],
            },
            WaitingFor::OptionalEffectChoice { .. } => {
                GameAction::DecideOptionalEffect { accept: true }
            }
            WaitingFor::DiscardChoice { cards, .. }
            | WaitingFor::EffectZoneChoice { cards, .. } => {
                choices += 1;
                GameAction::SelectCards {
                    cards: picks
                        .iter()
                        .copied()
                        .filter(|id| cards.contains(id))
                        .collect(),
                }
            }
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            other => panic!("unexpected prompt {other:?}"),
        };
        runner.act(action).expect("the game goes on");
    }
    panic!("{until:?} is never reached");
}

fn hand(runner: &GameRunner, player: PlayerId) -> usize {
    runner.state().players[player.0 as usize].hand.len()
}

/// A Saga with one lore counter, before the main phase that gives it the second one.
fn saga(scenario: &mut GameScenario, name: &str, text: &str) -> ObjectId {
    let saga = scenario
        .add_creature(P0, name, 0, 0)
        .as_enchantment()
        .with_subtypes(vec!["Saga"])
        .from_oracle_text(text)
        .id();
    scenario.with_counter(saga, CounterType::Lore, 1);
    saga
}

fn fable_with(discards: usize) -> (GameRunner, Vec<ObjectId>) {
    let mut scenario = game(Phase::Draw, 2);
    let fable = saga(&mut scenario, "Fable of the Mirror-Breaker", FABLE);
    let cards = hand_of(&mut scenario, P0, 3);
    let mut runner = scenario.build();
    let picks = cards[..discards].to_vec();
    assert_eq!(play_on(&mut runner, &[], &picks, Phase::PreCombatMain), 1);
    assert_eq!(
        runner.state().objects[&fable].counters(Reader::Outside)[&CounterType::Lore],
        2
    );
    (runner, picks)
}

#[test]
fn a_chapter_draws_as_many_as_were_discarded() {
    let (runner, discarded) = fable_with(2);
    assert!(discarded
        .iter()
        .all(|id| runner.state().objects[id].zone == Zone::Graveyard));
    assert_eq!(hand(&runner, P0), 3, "two discarded, two drawn");

    let (runner, _) = fable_with(0);
    assert_eq!(hand(&runner, P0), 3, "none discarded, none drawn");
}

#[test]
fn an_attack_trigger_draws_as_many_as_were_sacrificed() {
    for sacrificed in [2, 0] {
        let mut scenario = game(Phase::PreCombatMain, 2);
        let sephiroth = scenario
            .add_creature_from_oracle(P0, "Sephiroth, One-Winged Angel", 5, 5, SEPHIROTH)
            .id();
        let others = [
            scenario.add_vanilla(P0, 1, 1),
            scenario.add_vanilla(P0, 1, 1),
            scenario.add_vanilla(P0, 1, 1),
        ];
        let mut runner = scenario.build();
        play_on(
            &mut runner,
            &[sephiroth],
            &others[..sacrificed],
            Phase::PostCombatMain,
        );
        assert_eq!(hand(&runner, P0), sacrificed);
        assert_eq!(runner.battlefield_count(P0), 4 - sacrificed);
    }
}

#[test]
fn a_damage_trigger_draws_and_adds_mana_for_the_cards_discarded() {
    let mut scenario = game(Phase::PreCombatMain, 2);
    let neheb = scenario
        .add_creature_from_oracle(P0, "Neheb, Dreadhorde Champion", 5, 4, NEHEB)
        .id();
    let cards = hand_of(&mut scenario, P0, 3);
    let mut runner = scenario.build();
    play_on(&mut runner, &[neheb], &cards[..1], Phase::PostCombatMain);
    assert_eq!(runner.life(P1), 15);
    assert_eq!(hand(&runner, P0), 3, "one discarded, one drawn");
    let red = runner.state().players[0]
        .mana_pool
        .count_color(ManaType::Red);
    assert_eq!(red, 1);
}

/// The other player's discard is counted for that player, as before.
#[test]
fn that_players_discard_is_still_counted_for_that_player() {
    let mut scenario = game(Phase::PreCombatMain, 2);
    let shocker = scenario
        .add_creature_from_oracle(P0, "Shocker", 1, 1, SHOCKER)
        .id();
    let cards = hand_of(&mut scenario, P1, 3);
    let mut runner = scenario.build();
    play_on(&mut runner, &[shocker], &[], Phase::PostCombatMain);
    assert_eq!(hand(&runner, P1), 3);
    assert!(cards
        .iter()
        .all(|id| runner.state().objects[id].zone == Zone::Graveyard));
}

/// "Sacrifice it and create that many": the number is the damage.
#[test]
fn a_fixed_number_leaves_that_many_to_the_event() {
    let mut scenario = game(Phase::PreCombatMain, 2);
    let titanic = scenario
        .add_creature_from_oracle(P0, "RMS Titanic", 7, 1, RMS_TITANIC)
        .id();
    let mut runner = scenario.build();
    play_on(&mut runner, &[titanic], &[], Phase::PostCombatMain);
    assert_eq!(runner.life(P1), 13);
    assert_eq!(runner.state().objects[&titanic].zone, Zone::Graveyard);
    assert_eq!(runner.battlefield_count(P0), 7, "seven Treasures");
}

/// Every opponent sacrifices what the Saga's controller sacrificed, not what the opponent before
/// them did.
#[test]
fn each_opponent_sacrifices_that_many() {
    let mut scenario = game(Phase::Draw, 3);
    saga(&mut scenario, "War of the Spark", WAR_OF_THE_SPARK);
    let mine = [
        scenario.add_vanilla(P0, 1, 1),
        scenario.add_vanilla(P0, 1, 1),
    ];
    // Player 1 has one creature only, player 2 has three.
    scenario.add_vanilla(P1, 1, 1);
    let theirs = [(); 3].map(|()| scenario.add_vanilla(PlayerId(2), 1, 1));
    let mut runner = scenario.build();
    let picks = [&mine[..], &theirs[..2]].concat();
    play_on(&mut runner, &[], &picks, Phase::PreCombatMain);
    assert_eq!(runner.battlefield_count(P0), 1, "the Saga");
    assert_eq!(runner.battlefield_count(P1), 0);
    assert_eq!(runner.battlefield_count(PlayerId(2)), 1);
}
