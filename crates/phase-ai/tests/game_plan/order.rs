//! In which order the steps of a plan come, against each other and against what the bot
//! would do by itself.

use engine::types::card_type::Supertype;

use super::*;

/// A spell that the bot can cast after combat and would rather not: it gets some points, but
/// fewer than the pass.
const UNWANTED: &str = "Peek";

/// Four mana with the land that returns to the hand, and a land to play.
fn one_short_of_five(zone: Zone) -> GameRunner {
    let mut board = Board::new()
        .with_lands(3, "Plains")
        .with_the_hall()
        .with(Zone::Hand, &["Plains"]);
    let angel = board.add(zone, "Serra Angel");
    if zone == Zone::Command {
        board.scenario.with_commander(angel);
    }
    let mut game = board.build();
    if zone == Zone::Command {
        game.state_mut().format_config = engine::types::format::FormatConfig::commander();
    }
    game
}

#[test]
fn an_ability_leaves_the_mana_to_a_higher_rule_that_waits_for_the_land() {
    for zone in [Zone::Hand, Zone::Command] {
        let game = one_short_of_five(zone);
        for higher in [
            early("Serra Angel"),
            save("Serra Angel", Until::Creatures { count: 0 }),
        ] {
            let action = choose(&game, &plan(&[higher, each_turn(HALL)]));
            assert!(
                matches!(action, GameAction::PlayLand { .. }),
                "from {zone:?}: {action:?}"
            );
        }
        let other_way = plan(&[each_turn(HALL), early("Serra Angel")]);
        assert!(uses(&game, &other_way, HALL), "from {zone:?}");
    }
}

#[test]
fn an_ability_does_not_wait_for_a_card_that_is_somewhere_else() {
    let game = one_short_of_five(Zone::Library);
    let rules = plan(&[early("Serra Angel"), each_turn(HALL)]);
    assert!(uses(&game, &rules, HALL));
}

#[test]
fn without_a_land_to_play_the_ability_gets_the_mana_that_the_card_cannot_use() {
    let game = Board::new()
        .with_lands(3, "Plains")
        .with_the_hall()
        .with(Zone::Hand, &["Serra Angel"])
        .build();
    let rules = plan(&[early("Serra Angel"), each_turn(HALL)]);
    assert!(uses(&game, &rules, HALL));
}

/// A land that lies there to be fetched is a land to come as well.
#[test]
fn an_ability_leaves_the_mana_to_a_higher_rule_that_waits_for_a_fetched_land() {
    const DUNES: &str = "Endless Dunes";
    let with_a_fetch = |angel: Zone| {
        let mut board = Board::new().with_lands(3, "Plains").with_the_hall();
        board.scenario.add_land_from_oracle(
            P0,
            DUNES,
            "{T}, Pay 1 life, Sacrifice this land: Search your library for a Plains card, \
             put it onto the battlefield, then shuffle.",
        );
        board
            .with(angel, &["Serra Angel"])
            .with(Zone::Library, &["Forest"; 10])
            .build()
    };
    let rules = plan(&[early("Serra Angel"), each_turn(HALL)]);
    assert!(uses(&with_a_fetch(Zone::Hand), &rules, DUNES));
    // Not if there is nothing to pay for, or nothing to find.
    assert!(uses(&with_a_fetch(Zone::Library), &rules, HALL));
    let mut game = with_a_fetch(Zone::Hand);
    let state = game.state_mut();
    let forests = |id: &ObjectId| state.objects[id].name == "Forest";
    state.players[0].library.retain(forests);
    assert!(uses(&game, &rules, HALL));
}

/// The bot by itself has a low opinion of a legend's abilities.
#[test]
fn what_the_bot_thinks_of_a_step_does_not_change_the_order_of_the_steps() {
    const LORE: &str = "Keeper of Old Lore";
    let mut board = Board::new()
        .with_lands(4, "Plains")
        .with(Zone::Hand, &["Squire"]);
    let keeper = board
        .scenario
        .add_creature_from_oracle(P0, LORE, 1, 4, "{2}: Draw a card.")
        .id();
    let mut game = board.build();
    let keeper = game.state_mut().objects.get_mut(&keeper).expect("there");
    keeper.card_types.supertypes.push(Supertype::Legendary);
    keeper.base_card_types = keeper.card_types.clone();

    let rules = plan(&[each_turn(LORE), early("Squire")]);
    assert!(uses(&game, &rules, LORE));
    let other_way = plan(&[early("Squire"), each_turn(LORE)]);
    assert!(casts(&game, &other_way, "Squire"));
}

/// On a board of 128 permanents the bot decides by a shorter way.
#[test]
fn the_steps_hold_on_a_very_large_board_too() {
    let game = Board::new()
        .with_lands(128, "Plains")
        .with(Zone::Hand, &["Serra Angel", "Squire"])
        .build();
    let alone = choice(
        game.state(),
        &session(game.state(), &GamePlan::default()),
        1,
    );
    assert_eq!(acts_on(&game, &alone).as_deref(), Some("Serra Angel"));
    let rules = plan(&[early("Squire")]);
    let planned = choice(game.state(), &session(game.state(), &rules), 1);
    assert_eq!(acts_on(&game, &planned).as_deref(), Some("Squire"));
    let saved = plan(&[save("Serra Angel", Until::Turn { turn: 20 })]);
    let planned = choice(game.state(), &session(game.state(), &saved), 1);
    assert_eq!(acts_on(&game, &planned).as_deref(), Some("Squire"));
}

/// The land on the back of an early spell isn't that spell.
#[test]
fn an_early_spell_is_not_played_as_the_land_on_its_back() {
    let game = Board::new()
        .with_lands(1, "Plains")
        .with(Zone::Battlefield, &["Serra Angel"])
        .with(Zone::Hand, &["Legion Leadership", "Plains"])
        .build();
    let rules = plan(&[early("Legion Leadership")]);
    for action in choices(&game, &rules) {
        assert!(matches!(action, GameAction::PlayLand { .. }), "{action:?}");
        assert_eq!(acts_on(&game, &action).as_deref(), Some("Plains"));
    }
}

#[test]
fn a_spell_that_the_bot_would_not_cast_keeps_nothing_waiting() {
    let idle = well_after_combat(&[UNWANTED]).build();
    let casts = choices(&idle, &GamePlan::default())
        .iter()
        .filter(|action| acts_on(&idle, action).as_deref() == Some(UNWANTED))
        .count();
    assert!(casts * 2 < SEEDS as usize, "it is cast {casts} times");
    assert!(uses(&idle, &plan(&[spare_mana(WELL)]), WELL));

    let mut idle = at_forty(
        stampede(1)
            .with_lands(1, "Island")
            .with(Zone::Hand, &[UNWANTED]),
    );
    let session = session(idle.state(), &stampede_plan());
    let last = [6, 7, 8].map(|turn| choice_in_turn(&mut idle, &session, turn))[2].clone();
    assert_eq!(acts_on(&idle, &last).as_deref(), Some(STAMPEDE));
}
