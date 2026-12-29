//! The questions in the middle of a spell or ability on which a plan has a word.

use super::*;

/// A sorcery of the bot with this text, for one mana.
fn made_up_sorcery(board: &mut Board, name: &str, text: &str) {
    board
        .scenario
        .add_spell_to_hand_from_oracle(P0, name, false, text)
        .with_mana_cost(ManaCost::generic(1));
}

/// Resolves what the bot has cast, accepts every "you may", and stops at the next question.
fn to_the_question(game: &mut GameRunner) {
    for _ in 0..12 {
        match &game.state().waiting_for {
            WaitingFor::OptionalEffectChoice { .. } => {
                game.act(GameAction::DecideOptionalEffect { accept: true })
                    .expect("it can be accepted");
            }
            WaitingFor::Priority { .. } if !game.state().stack.is_empty() => {
                game.act(GameAction::PassPriority).expect("a pass");
            }
            _ => return,
        }
    }
}

fn question(game: &GameRunner) -> &'static str {
    game.state().waiting_for.variant_name()
}

/// The cards that the bot takes or keeps, in its order.
fn answer(game: &GameRunner, plan: &GamePlan) -> Vec<String> {
    let GameAction::SelectCards { cards } = choose(game, plan) else {
        panic!("{} is answered with cards", question(game));
    };
    cards
        .iter()
        .map(|id| game.state().objects[id].name.clone())
        .collect()
}

fn find_the_mine() -> GamePlan {
    plan(&[find(&[card("Strip Mine")])])
}

const TOP: [&str; 3] = ["Thunderfoot Baloth", "Serra Angel", "Strip Mine"];

/// The bot after a spell with this text, with these three cards on top of its library.
fn after(text: &str) -> GameRunner {
    let mut board = Board::new().with_lands(1, "Island");
    made_up_sorcery(&mut board, "Quiet Study", text);
    let top = TOP.map(|name| board.add(Zone::Library, name));
    let mut game = board.build();
    put_on_top(game.state_mut(), &top);
    cast(&mut game, "Quiet Study");
    to_the_question(&mut game);
    game
}

#[test]
fn a_wanted_card_stays_on_top() {
    let scry = after("Scry 3.");
    assert_eq!(question(&scry), "ScryChoice");
    assert_eq!(answer(&scry, &find_the_mine())[0], "Strip Mine");
    assert_eq!(answer(&scry, &GamePlan::default())[0], "Thunderfoot Baloth");

    let surveil = after("Surveil 3.");
    assert_eq!(question(&surveil), "SurveilChoice");
    assert_eq!(answer(&surveil, &find_the_mine()), ["Strip Mine"]);
    assert_eq!(
        answer(&surveil, &GamePlan::default()),
        ["Thunderfoot Baloth"]
    );
}

/// What goes to the graveyard or into exile isn't found.
#[test]
fn a_search_that_throws_the_card_away_does_not_take_a_wanted_one() {
    // Whichever of them the bot takes by itself, the plan wants another one too.
    let plans = TOP.map(|name| (name, plan(&[find(&[card(name)])])));
    for text in [
        "Search your library for a card, put that card into your graveyard, then shuffle.",
        "Search your library for a card, exile it, then shuffle.",
    ] {
        let game = after(text);
        assert_eq!(question(&game), "SearchChoice", "{text}");
        let alone = choose(&game, &GamePlan::default());
        for (name, wants_it) in &plans {
            assert_eq!(choose(&game, wants_it), alone, "{name}: {text}");
        }
    }
    let found =
        after("Search your library for a card, put that card into your hand, then shuffle.");
    for (name, wants_it) in &plans {
        assert_eq!(answer(&found, wants_it), [*name]);
    }
}

/// Out of exile it can be cast.
#[test]
fn a_search_that_exiles_the_card_to_cast_it_takes_a_wanted_one() {
    let game = after(
        "Search your library for a card, exile it, then shuffle. \
         You may play that card this turn.",
    );
    assert_eq!(question(&game), "SearchChoice");
    for name in TOP {
        assert_eq!(answer(&game, &plan(&[find(&[card(name)])])), [name]);
    }
}

#[test]
fn a_wanted_creature_comes_out_of_the_hand() {
    let mut board = Board::new()
        .with_lands(1, "Island")
        .with(Zone::Hand, &["Thunderfoot Baloth", "Squire", "Serra Angel"]);
    made_up_sorcery(
        &mut board,
        "Open Door",
        "You may put a creature card from your hand onto the battlefield.",
    );
    let mut game = board.build();
    cast(&mut game, "Open Door");
    to_the_question(&mut game);
    assert_eq!(question(&game), "EffectZoneChoice");
    let squire = plan(&[find(&[card("Squire")])]);
    assert_eq!(answer(&game, &squire), ["Squire"]);
}

#[test]
fn a_wanted_card_is_chosen_from_the_graveyard() {
    let mut board = Board::new().with_lands(1, "Island").with(
        Zone::Graveyard,
        &["Thunderfoot Baloth", "Squire", "Serra Angel"],
    );
    made_up_sorcery(
        &mut board,
        "Second Thought",
        "Return a creature card from your graveyard to your hand.",
    );
    let mut game = board.build();
    cast(&mut game, "Second Thought");
    to_the_question(&mut game);
    let squire = plan(&[find(&[card("Squire")])]);
    assert_eq!(answer(&game, &squire), ["Squire"], "{}", question(&game));
}

#[test]
fn a_saved_card_is_not_discarded_for_an_effect() {
    let mut board = Board::new()
        .with_lands(1, "Island")
        .with(Zone::Hand, &["Squire", "Serra Angel", "Thunderfoot Baloth"]);
    made_up_sorcery(&mut board, "Clean Slate", "Discard a card. Draw a card.");
    let mut game = board.build();
    cast(&mut game, "Clean Slate");
    to_the_question(&mut game);
    assert_eq!(question(&game), "DiscardChoice");
    let saved = plan(&[save("Squire", Until::Turn { turn: 20 })]);
    for action in choices(&game, &saved) {
        assert_ne!(acts_on(&game, &action).as_deref(), Some("Squire"));
    }
}

#[test]
fn a_saved_card_is_not_discarded_to_pay_for_something() {
    // "As an additional cost to cast this spell, discard a card. Draw two cards."
    let mut game = Board::new()
        .with_lands(2, "Mountain")
        .with(
            Zone::Hand,
            &[
                "Tormenting Voice",
                "Squire",
                "Serra Angel",
                "Thunderfoot Baloth",
            ],
        )
        .build();
    cast(&mut game, "Tormenting Voice");
    assert_eq!(question(&game), "PayCost");
    let saved = plan(&[save("Squire", Until::Turn { turn: 20 })]);
    for action in choices(&game, &saved) {
        assert_ne!(acts_on(&game, &action).as_deref(), Some("Squire"));
    }
}

/// Neither cycled nor foretold.
#[test]
fn a_saved_card_leaves_the_hand_in_no_other_way() {
    for (name, land) in [
        ("Angel of the God-Pharaoh", "Plains"),
        ("Tales of the Ancestors", "Island"),
    ] {
        let game = Board::new()
            .with_lands(3, land)
            .with(Zone::Hand, &[name])
            .build();
        let saved = plan(&[save(name, Until::Turn { turn: 20 })]);
        assert_eq!(choose(&game, &saved), GameAction::PassPriority, "{name}");
    }
}

#[test]
fn at_low_life_the_bot_declines_what_the_card_offers() {
    const CLERK: &str = "Moneylender's Clerk";
    let offered_at = |life| {
        let mut board = Board::new().with_lands(1, "Island");
        board
            .scenario
            .add_creature_to_hand_from_oracle(
                P0,
                CLERK,
                1,
                1,
                "When this creature enters, you may draw a card.",
            )
            .with_mana_cost(ManaCost::generic(1));
        let mut game = board.build();
        game.state_mut().players[0].life = life;
        cast(&mut game, CLERK);
        while !matches!(
            game.state().waiting_for,
            WaitingFor::OptionalEffectChoice { .. }
        ) {
            game.act(GameAction::PassPriority).expect("a pass");
        }
        game
    };
    let stop = plan(&[PlanRule::StopAtLife {
        card: CLERK.into(),
        life: 10,
    }]);
    let accepts = GameAction::DecideOptionalEffect { accept: true };
    assert!(choices(&offered_at(11), &stop).contains(&accepts));
    assert!(!choices(&offered_at(10), &stop).contains(&accepts));
}
