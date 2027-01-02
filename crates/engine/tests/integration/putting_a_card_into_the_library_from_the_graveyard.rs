//! "Put this card from your graveyard on top of your library": the ability works only while the
//! card is in the graveyard. It was offered on the battlefield instead.

use engine::ai_support::legal_actions;
use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::actions::GameAction;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{activate, library, zone, Answers};

const CHAMPION: &str = "{3}{B}{B}, {T}, Sacrifice X other creatures: Return X target creature cards from your graveyard to the battlefield.\n{5}{B}{B}: Put this card from your graveyard on top of your library.";
const BOOKWURM: &str = "Trample\nWhen this creature enters, you gain 3 life and draw a card.\n{2}{G}: Put this card from your graveyard into your library third from the top.";
const SCREAMING_SWARM: &str = "Flying\nWhenever you attack with one or more creatures, target player mills that many cards. (To mill a card, a player puts the top card of their library into their graveyard.)\n{2}{U}: Put this card from your graveyard into your library second from the top.";

fn offered(runner: &GameRunner, source: ObjectId, index: usize) -> bool {
    legal_actions(runner.state()).iter().any(|action| {
        matches!(action, GameAction::ActivateAbility { source_id, ability_index, .. }
            if *source_id == source && *ability_index == index)
    })
}

#[test]
fn the_card_goes_from_the_graveyard_into_the_library() {
    for (name, text, index, place) in [
        ("Champion of Stray Souls", CHAMPION, 1, 0),
        ("Bookwurm", BOOKWURM, 0, 2),
        ("Screaming Swarm", SCREAMING_SWARM, 0, 1),
    ] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        scenario.with_library_top(P0, &["Plains"; 5]);
        for color in [ManaColor::Black, ManaColor::Green, ManaColor::Blue] {
            for _ in 0..5 {
                scenario.add_basic_land(P0, color);
            }
        }
        let buried = scenario
            .add_creature_to_graveyard(P0, name, 4, 4)
            .from_oracle_text(text)
            .id();
        let alive = scenario.add_creature_from_oracle(P0, name, 4, 4, text).id();
        let mut runner = scenario.build();
        assert!(offered(&runner, buried, index), "{name}");
        assert!(!offered(&runner, alive, index), "{name}");

        activate(&mut runner, buried, index, &mut Answers::default());
        assert_eq!(library(&runner, P0)[place], buried, "{name}");
        assert_eq!(zone(&runner, alive), Zone::Battlefield);
    }
}
