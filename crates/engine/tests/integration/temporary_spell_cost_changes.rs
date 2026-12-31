//! Spells that cost more or less for a while: "until your next turn" before or behind the
//! sentence, for your spells (Ral, Leyline Prodigy), for your opponents' (Elspeth Conquers Death)
//! and for those of the player the ability names (Will Kenrith, Academy Loremaster).

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::CastPaymentMode;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCostShard::Blue;
use engine::types::mana::{ManaColor, ManaCost};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

use crate::support::deck_play::{activate, pass_until, settle, Answers};

const ELSPETH_CONQUERS_DEATH: &str = "(As this Saga enters and after your draw step, add a lore counter. Sacrifice after III.)\nI — Exile target permanent an opponent controls with mana value 3 or greater.\nII — Noncreature spells your opponents cast cost {2} more to cast until your next turn.\nIII — Return target creature or planeswalker card from your graveyard to the battlefield. Put a +1/+1 counter or a loyalty counter on it.";
const RAL: &str = "Ral enters with an additional loyalty counter on him for each instant and sorcery spell you've cast this turn.\n[+1]: Until your next turn, instant and sorcery spells you cast cost {1} less to cast.\n[−2]: Ral deals 2 damage divided as you choose among one or two targets. Draw a card if you control a blue permanent other than Ral.\n[−8]: Exile the top eight cards of your library. You may cast instant and sorcery spells from among them this turn without paying their mana costs.";
const WILL_KENRITH: &str = "[+2]: Until your next turn, up to two target creatures each have base power and toughness 0/3 and lose all abilities.\n[−2]: Target player draws two cards. Until your next turn, instant, sorcery, and planeswalker spells that player casts cost {2} less to cast.\n[−8]: Target player gets an emblem with \"Whenever you cast an instant or sorcery spell, copy it. You may choose new targets for the copy.\"";
const ACADEMY_LOREMASTER: &str = "At the beginning of each player's draw step, that player may draw an additional card. If they do, spells they cast this turn cost {2} more to cast.";

/// What each player holds: an instant for {2}{U} and a creature for {1}{U}.
#[derive(Clone, Copy)]
struct Hand {
    instant: ObjectId,
    creature: ObjectId,
}

/// Both players have five Islands, a hand and a library.
fn table() -> (GameScenario, [Hand; 2]) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let hands = [P0, P1].map(|player| {
        for _ in 0..5 {
            scenario.add_basic_land(player, ManaColor::Blue);
        }
        scenario.with_library_top(player, &["Plains"; 8]);
        Hand {
            instant: scenario
                .add_spell_to_hand_from_oracle(player, "Quick Study", true, "Draw two cards.")
                .with_mana_cost(ManaCost::Cost {
                    shards: vec![Blue],
                    generic: 2,
                })
                .id(),
            creature: scenario
                .add_creature_to_hand(player, "Coral Merfolk", 2, 1)
                .with_mana_cost(ManaCost::Cost {
                    shards: vec![Blue],
                    generic: 1,
                })
                .id(),
        }
    });
    (scenario, hands)
}

/// How many lands `player` taps to cast this now.
fn price(runner: &GameRunner, player: PlayerId, spell: ObjectId) -> usize {
    let mut trial = GameRunner::from_state(runner.state().clone());
    while trial.state().waiting_for.acting_player() != Some(player) {
        trial
            .act(GameAction::PassPriority)
            .expect("the other player passes");
    }
    let tapped = |trial: &GameRunner| {
        let state = trial.state();
        state
            .battlefield
            .iter()
            .filter(|id| state.objects[id].controller == player && state.objects[id].tapped)
            .count()
    };
    let before = tapped(&trial);
    let card_id = trial.state().objects[&spell].card_id;
    trial
        .act(GameAction::CastSpell {
            object_id: spell,
            card_id,
            targets: vec![],
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("it can be cast");
    tapped(&trial) - before
}

fn next(runner: &mut GameRunner, phase: Phase) {
    let mut answers = Answers::default();
    // Away from the present phase first, if it is the same.
    if runner.state().phase == phase {
        pass_until(runner, Phase::End, &mut answers);
    }
    pass_until(runner, phase, &mut answers);
}

#[test]
fn elspeth_conquers_death_taxes_noncreature_spells_of_opponents_until_the_next_turn() {
    let (mut scenario, [mine, theirs]) = table();
    scenario.at_phase(Phase::Draw);
    let saga = scenario
        .add_enchantment_from_oracle(P0, "Elspeth Conquers Death", ELSPETH_CONQUERS_DEATH)
        .with_subtypes(vec!["Saga"])
        .from_oracle_text(ELSPETH_CONQUERS_DEATH)
        .id();
    scenario.with_counter(saga, CounterType::Lore, 1);
    let mut runner = scenario.build();
    let mut answers = Answers::default();
    pass_until(&mut runner, Phase::PreCombatMain, &mut answers);
    assert_eq!(price(&runner, P1, theirs.instant), 3, "before chapter II");
    settle(&mut runner, &mut answers);
    assert_eq!(price(&runner, P1, theirs.instant), 5);
    assert_eq!(price(&runner, P0, mine.instant), 3);

    next(&mut runner, Phase::PreCombatMain);
    assert_eq!(runner.state().active_player, P1);
    assert_eq!(price(&runner, P1, theirs.instant), 5);
    assert_eq!(price(&runner, P1, theirs.creature), 2);

    next(&mut runner, Phase::Upkeep);
    assert_eq!(runner.state().active_player, P0);
    assert_eq!(
        price(&runner, P1, theirs.instant),
        3,
        "the next turn has begun"
    );
}

#[test]
fn ral_makes_instants_cheaper_until_the_next_turn() {
    let (mut scenario, [mine, theirs]) = table();
    let ral = scenario
        .add_planeswalker_from_oracle(P0, "Ral, Leyline Prodigy", "Ral", 2, RAL)
        .id();
    let mut runner = scenario.build();
    assert_eq!(price(&runner, P0, mine.instant), 3);
    activate(&mut runner, ral, 0, &mut Answers::default());
    assert_eq!(price(&runner, P0, mine.instant), 2);
    assert_eq!(price(&runner, P0, mine.creature), 2);
    assert_eq!(price(&runner, P1, theirs.instant), 3);

    next(&mut runner, Phase::Upkeep);
    assert_eq!(runner.state().active_player, P1);
    assert_eq!(price(&runner, P0, mine.instant), 2, "the opponent's turn");
    next(&mut runner, Phase::Draw);
    next(&mut runner, Phase::Upkeep);
    assert_eq!(runner.state().active_player, P0);
    assert_eq!(
        price(&runner, P0, mine.instant),
        3,
        "the next turn has begun"
    );
}

#[test]
fn will_kenrith_helps_the_targeted_player_alone() {
    let (mut scenario, [mine, theirs]) = table();
    let will = scenario
        .add_planeswalker_from_oracle(P0, "Will Kenrith", "Will", 4, WILL_KENRITH)
        .id();
    let mut runner = scenario.build();
    let mut answers = Answers {
        targets: vec![TargetRef::Player(P1)],
        ..Answers::default()
    };
    activate(&mut runner, will, 1, &mut answers);
    assert_eq!(price(&runner, P1, theirs.instant), 1);
    assert_eq!(price(&runner, P0, mine.instant), 3);
    next(&mut runner, Phase::PreCombatMain);
    assert_eq!(runner.state().active_player, P1);
    assert_eq!(price(&runner, P1, theirs.creature), 2);
}

/// The player who drew the additional card pays more, not the one who has the Loremaster.
#[test]
fn academy_loremaster_taxes_the_player_who_drew() {
    for accept in [true, false] {
        let (mut scenario, [mine, theirs]) = table();
        scenario
            .add_creature_from_oracle(P0, "Academy Loremaster", 2, 3, ACADEMY_LOREMASTER)
            .id();
        let mut runner = scenario.build();
        let mut answers = Answers {
            accept,
            ..Answers::default()
        };
        pass_until(&mut runner, Phase::Draw, &mut answers);
        assert_eq!(runner.state().active_player, P1);
        settle(&mut runner, &mut answers);
        let taxed = if accept { 5 } else { 3 };
        assert_eq!(price(&runner, P1, theirs.instant), taxed);
        assert_eq!(price(&runner, P0, mine.instant), 3);
        pass_until(&mut runner, Phase::Upkeep, &mut answers);
        assert_eq!(price(&runner, P1, theirs.instant), 3, "the turn is over");
    }
}
