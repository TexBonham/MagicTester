//! "Whenever you cast your first instant or sorcery spell each turn, you may cast a spell … that
//! shares a card type with it": with the spell that was cast.

use engine::game::scenario::{GameScenario, P0, P1};
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{cast, zone, Answers};

const BARAL: &str = "First strike, menace\nWhenever you cast your first instant or sorcery spell each turn, you may cast a spell with lesser mana value that shares a card type with it from your hand without paying its mana cost. If you don't, create First Mate Ragavan, a legendary 2/1 red Monkey Pirate creature token. It gains haste until end of turn.";

/// Casts a sorcery of mana value 3 with an instant of mana value 1, a sorcery of mana value 3 and,
/// if `cheaper`, one of mana value 2 in hand. Whether the last was cast, too, what was offered of
/// the three, and the number of Ragavans.
fn play(cheaper: bool, accept: bool) -> (bool, Vec<&'static str>, usize) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Plains"; 8]);
    }
    scenario.add_creature_from_oracle(P0, "Baral and Kari Zev", 2, 4, BARAL);
    let mut spell = |name: &str, instant, cost| {
        scenario
            .add_spell_to_hand_from_oracle(P0, name, instant, "Draw a card.")
            .with_mana_cost(ManaCost::generic(cost))
            .id()
    };
    let opt = spell("Opt", true, 1);
    let divination = spell("Divination", false, 3);
    let cast_first = spell("Counsel of the Soratami", false, 3);
    let whisper = cheaper.then(|| spell("Night's Whisper", false, 2));
    for _ in 0..3 {
        scenario.add_basic_land(P0, engine::types::mana::ManaColor::Blue);
    }
    let mut runner = scenario.build();
    let mut answers = Answers {
        accept,
        picks: whisper.into_iter().collect(),
        ..Answers::default()
    };
    cast(&mut runner, cast_first, &mut answers);
    let names = [(opt, "Opt"), (divination, "Divination")]
        .into_iter()
        .chain(whisper.map(|id| (id, "Night's Whisper")));
    let offered = names
        .filter(|(id, _)| {
            answers
                .asked
                .iter()
                .any(|asked| asked.prompt == "EffectZoneChoice" && asked.offered.contains(id))
        })
        .map(|(_, name)| name)
        .collect();
    let state = runner.state();
    let ragavans = state
        .battlefield
        .iter()
        .filter(|id| state.objects[id].name == "First Mate Ragavan")
        .count();
    let was_cast = whisper.is_some_and(|id| zone(&runner, id) == Zone::Graveyard);
    (was_cast, offered, ragavans)
}

#[test]
fn baral_and_kari_zev_cast_a_cheaper_spell_of_the_same_type() {
    let (was_cast, offered, ragavans) = play(true, true);
    assert!(was_cast);
    assert!(
        offered.is_empty() || offered == ["Night's Whisper"],
        "{offered:?}"
    );
    assert_eq!(ragavans, 0);
}

#[test]
fn baral_and_kari_zev_send_ragavan_otherwise() {
    assert_eq!(play(true, false), (false, vec![], 1), "I said no");
    assert_eq!(play(false, true), (false, vec![], 1), "no such spell");
}
