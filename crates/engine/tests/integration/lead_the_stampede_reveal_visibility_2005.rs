//! Issue #2005 — Lead the Stampede: "When opponent resolves Lead the Stampede
//! and selects cards, I can't see the cards, but they have to be revealed."
//!
//! "Look at the top five cards of your library. You may reveal any number of
//! creature cards from among them and put the revealed cards into your hand. Put
//! the rest on the bottom ...". The five cards are looked at, not revealed
//! (CR 701.20e): the opponent learns nothing while the choice is open. The cards
//! that are taken are revealed (CR 701.20a), and every player sees them; the
//! rest stays hidden.

use engine::game::ability_utils::build_resolved_from_def;
use engine::game::effects::resolve_ability_chain;
use engine::game::engine::apply_as_current;
use engine::game::visibility::filter_state_for_viewer;
use engine::game::zones::create_object;
use engine::parser::oracle_effect::parse_effect_chain;
use engine::types::ability::{AbilityKind, DigKeptVisibility, Effect};
use engine::types::actions::GameAction;
use engine::types::card_type::CoreType;
use engine::types::events::GameEvent;
use engine::types::game_state::{GameState, WaitingFor};
use engine::types::identifiers::{CardId, ObjectId};
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const LEAD_ORACLE: &str = "Look at the top five cards of your library. You may reveal \
    any number of creature cards from among them and put the revealed cards into your \
    hand. Put the rest on the bottom of your library in any order.";

fn library_creature(state: &mut GameState, card_id: u64, owner: PlayerId, name: &str) -> ObjectId {
    let oid = create_object(
        state,
        CardId(card_id),
        owner,
        name.to_string(),
        Zone::Library,
    );
    let obj = state.objects.get_mut(&oid).expect("just created");
    obj.card_types.core_types.push(CoreType::Creature);
    obj.base_card_types = obj.card_types.clone();
    oid
}

#[test]
fn lead_the_stampede_reveals_the_taken_cards_and_only_those() {
    let def = parse_effect_chain(LEAD_ORACLE, AbilityKind::Spell);
    assert!(
        matches!(
            def.effect.as_ref(),
            Effect::Dig {
                reveal: false,
                kept_visibility: DigKeptVisibility::Revealed,
                ..
            }
        ),
        "a private look that reveals what is taken: {:?}",
        def.effect
    );

    let mut state = GameState::new_two_player(2005);
    // Six creature cards in the caster's library; the sixth sits below the look window.
    let lib: Vec<ObjectId> = (0..6)
        .map(|i| library_creature(&mut state, 100 + i, PlayerId(0), &format!("Beast {i}")))
        .collect();

    let source = create_object(
        &mut state,
        CardId(1),
        PlayerId(0),
        "Lead the Stampede".to_string(),
        Zone::Stack,
    );
    let ability = build_resolved_from_def(&def, source, PlayerId(0));
    let mut events = Vec::new();
    resolve_ability_chain(&mut state, &ability, &mut events, 0)
        .expect("Lead the Stampede resolves");
    let WaitingFor::DigChoice { cards, .. } = &state.waiting_for else {
        panic!(
            "the look must ask what to take, got {:?}",
            state.waiting_for
        );
    };
    assert_eq!(cards.len(), 5);

    // What a player sees of the six cards.
    let seen_by = |state: &GameState, viewer: u8| -> Vec<String> {
        let view = filter_state_for_viewer(state, PlayerId(viewer));
        lib.iter().map(|id| view.objects[id].name.clone()).collect()
    };
    assert_eq!(
        seen_by(&state, 0)[..5],
        ["Beast 0", "Beast 1", "Beast 2", "Beast 3", "Beast 4"]
    );
    assert_eq!(seen_by(&state, 1), vec!["Hidden Card"; 6]);

    let taken = vec![lib[1], lib[3]];
    let result = apply_as_current(
        &mut state,
        GameAction::SelectCards {
            cards: taken.clone(),
        },
    )
    .expect("take two of the five");
    assert!(result.events.iter().any(|event| matches!(
        event,
        GameEvent::CardsRevealed { card_ids, .. } if *card_ids == taken
    )));
    assert_eq!(
        seen_by(&state, 1),
        [
            "Hidden Card",
            "Beast 1",
            "Hidden Card",
            "Beast 3",
            "Hidden Card",
            "Hidden Card"
        ]
    );
    for id in &taken {
        assert_eq!(state.objects[id].zone, Zone::Hand);
    }
}
