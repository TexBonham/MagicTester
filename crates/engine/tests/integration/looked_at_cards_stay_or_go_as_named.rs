//! CR 701.20e + CR 608.2c: "Look at the top twenty cards of your library. You may reveal up to two
//! creature cards from among them. If this spell was bargained, put the revealed cards onto the
//! battlefield. Otherwise, put the revealed cards into your hand. Then shuffle." The revealed cards
//! go where the spell says, and every other card stays in the library.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const THUNDEROUS_DEBUT: &str = "Bargain (You may sacrifice an artifact, enchantment, or token as you cast this spell.)\nLook at the top twenty cards of your library. You may reveal up to two creature cards from among them. If this spell was bargained, put the revealed cards onto the battlefield. Otherwise, put the revealed cards into your hand. Then shuffle.";

struct Table {
    runner: GameRunner,
    spell: ObjectId,
    creatures: [ObjectId; 3],
    trinket: ObjectId,
}

/// Three creatures and four other cards in P0's library; the spell is cast with or without bargain
/// and has resolved after the first `take` creatures were revealed.
fn debut(bargained: bool, take: usize) -> Table {
    let mut scenario = GameScenario::new();
    scenario
        .at_phase(Phase::PreCombatMain)
        .with_library_top(P0, &["Notes", "Notes", "Notes", "Notes"]);
    let creatures = ["Bear", "Elk", "Wurm"]
        .map(|name| scenario.add_creature_to_library_top(P0, name, 2, 2).id());
    let trinket = scenario.add_artifact_from_oracle(P0, "Trinket", "").id();
    let spell = scenario
        .add_spell_to_hand(P0, "Thunderous Debut", false)
        .with_mana_cost(ManaCost::zero())
        .from_oracle_text_with_keywords(&["bargain"], THUNDEROUS_DEBUT)
        .id();
    let mut runner = scenario.build();
    if bargained {
        runner
            .cast(spell)
            .accept_optional()
            .sacrifice_with(&[trinket])
            .commit();
    } else {
        runner.cast(spell).decline_optional().commit();
    }
    runner.pass_both_players();
    match runner.state().waiting_for.clone() {
        WaitingFor::DigChoice {
            player: P0,
            cards,
            selectable_cards,
            keep_count: 2,
            up_to: true,
            ..
        } => {
            assert_eq!(cards.len(), 7);
            assert_eq!(selectable_cards.len(), 3);
        }
        other => panic!("P0 looks at the cards: {other:?}"),
    }
    runner
        .act(GameAction::SelectCards {
            cards: creatures[..take].to_vec(),
        })
        .unwrap();
    assert!(
        matches!(runner.state().waiting_for, WaitingFor::Priority { .. }),
        "{:?}",
        runner.state().waiting_for
    );
    Table {
        runner,
        spell,
        creatures,
        trinket,
    }
}

fn zones(table: &Table) -> [Zone; 3] {
    table
        .creatures
        .map(|id| table.runner.state().objects[&id].zone)
}

/// Nothing but what was paid and the spell itself is in the graveyard.
fn assert_graveyard(table: &Table, expected: &[ObjectId]) {
    let mut graveyard: Vec<ObjectId> = table.runner.state().players[0]
        .graveyard
        .iter()
        .copied()
        .collect();
    graveyard.sort();
    let mut expected = expected.to_vec();
    expected.sort();
    assert_eq!(graveyard, expected);
    assert!(table.runner.state().players[1].graveyard.is_empty());
}

#[test]
fn bargained_the_revealed_creatures_enter() {
    let table = debut(true, 2);
    assert_eq!(
        zones(&table),
        [Zone::Battlefield, Zone::Battlefield, Zone::Library]
    );
    assert_eq!(table.runner.state().players[0].library.len(), 5);
    assert_graveyard(&table, &[table.spell, table.trinket]);
}

#[test]
fn unbargained_they_go_to_the_hand() {
    let table = debut(false, 2);
    assert_eq!(zones(&table), [Zone::Hand, Zone::Hand, Zone::Library]);
    assert_eq!(table.runner.state().players[0].library.len(), 5);
    assert_graveyard(&table, &[table.spell]);
    assert_eq!(
        table.runner.state().objects[&table.trinket].zone,
        Zone::Battlefield
    );
}

#[test]
fn revealing_none_moves_none() {
    for bargained in [true, false] {
        let table = debut(bargained, 0);
        assert_eq!(zones(&table), [Zone::Library; 3]);
        assert_eq!(table.runner.state().players[0].library.len(), 7);
        assert!(table.runner.state().players[0].hand.is_empty());
        assert_eq!(table.runner.life(P1), 20);
    }
}
