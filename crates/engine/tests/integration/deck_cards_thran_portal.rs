//! Thran Portal: "Mana abilities of this land cost an additional 1 life to activate."
//! The life is a part of the cost, as Mana Confluence's is: paid by hand and by
//! automatic payment alike, by the land's own controller, for every mana ability that
//! the land has, and out of reach for a player without life.
//!
//! The cards are the real ones from the shared fixture. What a player may do is
//! what `legal_actions` offers, and it is carried out by `apply`.

use engine::ai_support::{legal_actions, legal_actions_full};
use engine::database::card_db::CardDatabase;
use engine::game::layers::flush_layers;
use engine::game::perf_counters;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::game::zones::move_to_zone;
use engine::types::ability::{BasicLandType, ChosenAttribute};
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

use crate::support::shared_card_db;

/// A game in which `player` has priority in their main phase, with `battlefield`
/// and `hand`. A name with a slash is a Thran Portal and the type chosen for it.
struct Game {
    runner: GameRunner,
    player: PlayerId,
    battlefield: Vec<ObjectId>,
    hand: Vec<ObjectId>,
}

fn game(db: &CardDatabase, player: PlayerId, battlefield: &[&str], hand: &[&str]) -> Game {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let mut portals: Vec<(ObjectId, BasicLandType)> = Vec::new();
    let battlefield = battlefield
        .iter()
        .map(|&entry| match entry.split_once('/') {
            Some((name, land_type)) => {
                let id = scenario.add_real_card(player, name, Zone::Hand, db);
                portals.push((id, land_type.parse().expect("a basic land type")));
                id
            }
            None => scenario.add_real_card(player, entry, Zone::Battlefield, db),
        })
        .collect();
    let hand = hand
        .iter()
        .map(|&name| scenario.add_real_card(player, name, Zone::Hand, db))
        .collect();
    let mut runner = scenario.build();
    let state = runner.state_mut();
    // Each Portal is there untapped with its type chosen, as from an earlier turn.
    for (id, land_type) in portals {
        move_to_zone(state, id, Zone::Battlefield, &mut Vec::new());
        let portal = state.objects.get_mut(&id).expect("the Portal");
        let choice = ChosenAttribute::BasicLandType(land_type);
        portal.chosen_attributes.push(choice);
    }
    state.active_player = player;
    state.priority_player = player;
    state.waiting_for = WaitingFor::Priority { player };
    state.layers_dirty.mark_full();
    flush_layers(state);
    Game {
        runner,
        player,
        battlefield,
        hand,
    }
}

impl Game {
    fn life(&self, player: PlayerId) -> i32 {
        self.runner.state().players[player.0 as usize].life
    }

    fn set_life(&mut self, life: i32) {
        self.runner.state_mut().players[self.player.0 as usize].life = life;
    }

    fn floating(&self, mana: ManaType) -> usize {
        self.runner.state().players[self.player.0 as usize]
            .mana_pool
            .count_color(mana)
    }

    fn is_tapped(&self, id: ObjectId) -> bool {
        self.runner.state().objects[&id].tapped
    }

    /// The offered ways to tap `id` for `mana`.
    fn taps_for(&self, id: ObjectId, mana: ManaType) -> Vec<GameAction> {
        legal_actions_full(self.runner.state())
            .2
            .into_values()
            .flatten()
            .filter(|action| match action {
                GameAction::TapLandForMana { selection, .. }
                | GameAction::ActivateManaSource { selection } => {
                    selection.source.object_id == id && selection.mana_type == mana
                }
                _ => false,
            })
            .collect()
    }

    fn tap_for(&mut self, id: ObjectId, mana: ManaType) {
        let taps = self.taps_for(id, mana);
        assert_eq!(taps.len(), 1, "one way to tap for {mana:?}: {taps:?}");
        for tap in taps {
            self.runner.act(tap).expect("an offered tap is legal");
        }
    }

    fn offers_spell(&self, spell: ObjectId) -> bool {
        legal_actions(self.runner.state()).iter().any(
            |offer| matches!(offer, GameAction::CastSpell { object_id, .. } if *object_id == spell),
        )
    }

    /// Casts the offered `spell` with automatic payment, and nothing is asked. The
    /// tapped permanents, by their place on the battlefield.
    fn cast(&mut self, spell: ObjectId) -> Vec<usize> {
        assert!(self.offers_spell(spell), "the spell is offered");
        let after = self
            .runner
            .act(GameAction::CastSpell {
                object_id: spell,
                card_id: self.runner.state().objects[&spell].card_id,
                targets: vec![],
                payment_mode: CastPaymentMode::Auto,
            })
            .expect("an offered spell can be cast");
        assert!(
            matches!(after.waiting_for, WaitingFor::Priority { .. })
                && self.runner.state().objects[&spell].zone == Zone::Stack,
            "the spell is paid without asking the player: {:?}",
            after.waiting_for
        );
        (0..self.battlefield.len())
            .filter(|&place| self.is_tapped(self.battlefield[place]))
            .collect()
    }
}

/// The whole card, played from the hand: "This land enters tapped unless you control
/// two or fewer other lands. As this land enters, choose a basic land type. This land is
/// the chosen type in addition to its other types."
#[test]
fn played_from_the_hand_it_has_the_chosen_type_and_its_mana_costs_a_life() {
    let Some(db) = shared_card_db() else {
        return;
    };
    for other_lands in [2, 3] {
        let mut game = game(
            db,
            P0,
            &["Forest", "Forest", "Forest"][..other_lands],
            &["Thran Portal", "Typhoid Rats"],
        );
        let (portal, spell) = (game.hand[0], game.hand[1]);
        let card_id = game.runner.state().objects[&portal].card_id;
        let mut entering = game
            .runner
            .act(GameAction::PlayLand {
                object_id: portal,
                card_id,
            })
            .expect("the land is played");
        // With three other lands the engine asks which of the two sentences about
        // entering comes first. It makes no difference.
        if matches!(entering.waiting_for, WaitingFor::ReplacementChoice { .. }) {
            assert_eq!(other_lands, 3);
            entering = game
                .runner
                .act(GameAction::ChooseReplacement { index: 0 })
                .expect("either order is legal");
        }
        assert!(
            matches!(entering.waiting_for, WaitingFor::NamedChoice { player, .. } if player == P0),
            "a type is chosen: {:?}",
            entering.waiting_for
        );
        game.runner
            .act(GameAction::ChooseOption {
                choice: "Swamp".to_string(),
            })
            .expect("Swamp is a basic land type");

        let types = &game.runner.state().objects[&portal].card_types;
        for land_type in ["Gate", "Swamp"] {
            assert!(types.subtypes.iter().any(|own| own == land_type));
        }
        assert_eq!(game.life(P0), 20, "entering costs nothing");
        assert_eq!(game.is_tapped(portal), other_lands == 3);
        if other_lands == 3 {
            assert!(game.taps_for(portal, ManaType::Black).is_empty());
            assert!(!game.offers_spell(spell), "nothing else adds black mana");
        } else {
            game.tap_for(portal, ManaType::Black);
            assert_eq!((game.life(P0), game.floating(ManaType::Black)), (19, 1));
        }
    }
}

/// Automatic payment pays the life when only the Portal has the color, and spares it when
/// another land does, as with Mana Confluence.
#[test]
fn automatic_payment_pays_the_life_only_when_the_portal_is_needed() {
    let Some(db) = shared_card_db() else {
        return;
    };
    // The spell, the board, the places that are tapped and the life that is paid.
    let rows: &[(&str, &[&str], &[usize], i32)] = &[
        // {B}
        ("Typhoid Rats", &["Thran Portal/Swamp"], &[0], 1),
        ("Typhoid Rats", &["Thran Portal/Swamp", "Swamp"], &[1], 0),
        (
            "Typhoid Rats",
            &["Thran Portal/Swamp", "Mana Confluence"],
            &[0],
            1,
        ),
        // {1}{B}
        (
            "Walking Corpse",
            &["Thran Portal/Swamp", "Forest"],
            &[0, 1],
            1,
        ),
        (
            "Walking Corpse",
            &["Thran Portal/Swamp", "Thran Portal/Forest"],
            &[0, 1],
            2,
        ),
        (
            "Walking Corpse",
            &["Thran Portal/Swamp", "Swamp", "Forest"],
            &[1, 2],
            0,
        ),
    ];
    for &(spell, battlefield, tapped, life) in rows {
        let mut game = game(db, P0, battlefield, &[spell]);
        let spell_id = game.hand[0];
        assert_eq!(game.cast(spell_id), tapped, "{spell} from {battlefield:?}");
        assert_eq!(game.life(P0), 20 - life, "{spell} from {battlefield:?}");
    }
}

/// CR 119.4: life can be paid only by a player who has it. Platinum Angel keeps a player
/// at 0 life in the game, and Yasharn forbids to pay life for abilities.
#[test]
fn without_life_the_portal_adds_no_mana() {
    let Some(db) = shared_card_db() else {
        return;
    };
    for (beside, life) in [("Platinum Angel", 0), ("Yasharn, Implacable Earth", 20)] {
        let mut game = game(
            db,
            P0,
            &["Thran Portal/Swamp", "Swamp", beside],
            &["Typhoid Rats"],
        );
        let (portal, swamp, spell) = (game.battlefield[0], game.battlefield[1], game.hand[0]);
        game.set_life(life);
        assert!(game.taps_for(portal, ManaType::Black).is_empty());
        assert!(game.offers_spell(spell), "reach: the Swamp still pays");
        game.tap_for(swamp, ManaType::Black);
        assert_eq!(game.life(P0), life);

        game.runner.state_mut().players[0].mana_pool.clear();
        assert!(
            !game.offers_spell(spell),
            "{beside}: the Portal pays nothing"
        );
    }
}

/// With 1 life a player can use one of two Portals. What needs both isn't offered.
#[test]
fn one_life_pays_for_one_portal() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let two_portals = ["Thran Portal/Swamp", "Thran Portal/Swamp", "Platinum Angel"];
    let mut game = game(db, P0, &two_portals, &["Typhoid Rats", "Walking Corpse"]);
    game.set_life(1);
    let [one_mana, two_mana] = [game.hand[0], game.hand[1]];
    assert!(!game.offers_spell(two_mana));
    game.cast(one_mana);
    assert_eq!(game.life(P0), 0);
}

/// What becomes of a spell that is cast with automatic payment.
#[derive(Debug, PartialEq, Eq)]
enum Cast {
    Refused,
    /// Paid without a question: the places that were tapped or left the battlefield.
    Paid(Vec<usize>),
    /// Nothing is paid yet, and the player is asked to pay by hand.
    Window,
}

fn cast_at(db: &CardDatabase, life: i32, battlefield: &[&str], spell: &str) -> (Cast, Game) {
    let mut game = game(db, P0, battlefield, &[spell]);
    game.set_life(life);
    let spell = game.hand[0];
    if !game.offers_spell(spell) {
        return (Cast::Refused, game);
    }
    let after = game
        .runner
        .act(GameAction::CastSpell {
            object_id: spell,
            card_id: game.runner.state().objects[&spell].card_id,
            targets: vec![],
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("an offered spell can be cast");
    let used = |place: &usize| {
        let object = &game.runner.state().objects[&game.battlefield[*place]];
        object.tapped || object.zone != Zone::Battlefield
    };
    let used: Vec<usize> = (0..battlefield.len()).filter(used).collect();
    let cast = match after.waiting_for {
        WaitingFor::Priority { .. } => Cast::Paid(used),
        WaitingFor::ManaPayment { .. } => {
            assert!(used.is_empty(), "{battlefield:?}: {used:?} tapped already");
            Cast::Window
        }
        other => panic!("{battlefield:?}: the cast stopped at {other:?}"),
    };
    (cast, game)
}

/// CR 704.5a: a player with 0 life loses the game. So automatic payment leaves 1 life:
/// another source pays, be it a creature or one that is sacrificed.
#[test]
fn automatic_payment_never_spends_the_last_life() {
    let Some(db) = shared_card_db() else {
        return;
    };
    // The life, the board, the spell, the places that pay and the life that is left.
    type Names<'a> = &'a [&'a str];
    let rows: &[(i32, Names, &str, &[usize], i32)] = &[
        // {G}
        (
            1,
            &["Thran Portal/Forest", "Elvish Mystic"],
            "Elvish Mystic",
            &[1],
            1,
        ),
        (
            1,
            &["Thran Portal/Forest", "Lotus Petal"],
            "Elvish Mystic",
            &[1],
            1,
        ),
        (
            1,
            &["Mana Confluence", "Elvish Mystic"],
            "Elvish Mystic",
            &[1],
            1,
        ),
        (1, &["Brushland", "Elvish Mystic"], "Elvish Mystic", &[1], 1),
        // {1}{G}
        (
            1,
            &["Thran Portal/Forest", "Forest", "Elvish Mystic"],
            "Grizzly Bears",
            &[1, 2],
            1,
        ),
        (
            1,
            &[
                "Thran Portal/Forest",
                "Mana Confluence",
                "Elvish Mystic",
                "Elvish Mystic",
            ],
            "Grizzly Bears",
            &[2, 3],
            1,
        ),
        // Brushland's {C} is free.
        (
            1,
            &["Brushland", "Elvish Mystic"],
            "Grizzly Bears",
            &[0, 1],
            1,
        ),
        (
            2,
            &["Thran Portal/Forest", "Mana Confluence", "Elvish Mystic"],
            "Grizzly Bears",
            &[0, 2],
            1,
        ),
        // Life to spare: the land goes before the creature, as ever.
        (
            2,
            &["Thran Portal/Forest", "Elvish Mystic"],
            "Elvish Mystic",
            &[0],
            1,
        ),
        (
            3,
            &["Thran Portal/Forest", "Mana Confluence", "Elvish Mystic"],
            "Grizzly Bears",
            &[0, 1],
            1,
        ),
    ];
    for &(life, battlefield, spell, places, left) in rows {
        let (cast, game) = cast_at(db, life, battlefield, spell);
        assert_eq!(
            (cast, game.life(P0)),
            (Cast::Paid(places.to_vec()), left),
            "{spell} at {life} life from {battlefield:?}"
        );
    }
}

/// When nothing but the last life pays, the player pays by hand, or cancels. More life
/// than there is isn't asked for.
#[test]
fn the_last_life_is_left_to_the_player() {
    let Some(db) = shared_card_db() else {
        return;
    };
    for (life, battlefield, spell) in [
        (1, &["Thran Portal/Forest"][..], "Elvish Mystic"),
        (1, &["Brushland"], "Elvish Mystic"),
        (1, &["Thran Portal/Forest", "Forest"], "Grizzly Bears"),
        (2, &["Thran Portal/Forest", "Brushland"], "Watchwolf"),
    ] {
        let board = format!("{spell} at {life} life from {battlefield:?}");
        let (cast, mut game) = cast_at(db, life, battlefield, spell);
        assert_eq!((cast, game.life(P0)), (Cast::Window, life), "{board}");

        // The player's own clicks: every land for the color that it has.
        for (place, name) in battlefield.iter().enumerate() {
            let color = if *name == "Brushland" && spell == "Watchwolf" {
                ManaType::White
            } else {
                ManaType::Green
            };
            game.tap_for(game.battlefield[place], color);
        }
        game.runner
            .act(GameAction::PassPriority)
            .expect("the mana pays for the spell");
        assert_eq!(game.life(P0), 0, "{board}");
        assert!(
            matches!(game.runner.state().waiting_for, WaitingFor::GameOver { .. }),
            "{board}: {:?}",
            game.runner.state().waiting_for
        );
    }
    for (life, battlefield, spell) in [
        (
            1,
            &["Thran Portal/Forest", "Mana Confluence"][..],
            "Grizzly Bears",
        ),
        (1, &["Brushland", "Brushland"], "Watchwolf"),
        (
            2,
            &["Thran Portal/Forest", "Brushland", "Mana Confluence"],
            "Angus Mackenzie",
        ),
    ] {
        let (cast, _) = cast_at(db, life, battlefield, spell);
        assert_eq!(
            cast,
            Cast::Refused,
            "{spell} at {life} life from {battlefield:?}"
        );
    }
}

/// The listing sees that the last life pays before it plays out every route through a Signet
/// or a filter land: beside them it tries no more payments than without them.
#[test]
fn signets_make_the_listing_try_no_more_payments_at_the_last_life() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let rows: &[(i32, &[&str], &str)] = &[
        (1, &["Brushland", "Forest", "Forest"], "Alaborn Trooper"),
        (
            2,
            &["Thran Portal/Plains", "Brushland", "Forest", "Forest"],
            "Angel of Condemnation",
        ),
    ];
    let signets = [
        "Golgari Signet",
        "Gruul Signet",
        "Simic Signet",
        "Graven Cairns",
    ];
    for &(life, lands, spell) in rows {
        let payments_tried = |battlefield: &[&str]| {
            let mut game = game(db, P0, battlefield, &[spell]);
            game.set_life(life);
            perf_counters::reset();
            assert!(game.offers_spell(game.hand[0]), "{spell} at {life} life");
            perf_counters::snapshot().auto_payment_borrowed_wrapper_calls
        };
        assert_eq!(
            payments_tried(&[lands, &signets[..]].concat()),
            payments_tried(lands),
            "{spell} at {life} life"
        );
    }
}

/// The largest X on offer needs no more life than there is. The one that needs all of it
/// is left to the player.
#[test]
fn the_largest_x_needs_no_more_life_than_there_is() {
    let Some(db) = shared_card_db() else {
        return;
    };
    // {X}{G}{U}: the largest X, and the largest that is paid automatically.
    let portal = "Thran Portal/Forest";
    let rows: &[(i32, &[&str], u32, Option<u32>)] = &[
        (
            20,
            &["Forest", "Island", portal, portal, portal],
            3,
            Some(3),
        ),
        (4, &["Forest", "Island", portal, portal, portal], 3, Some(3)),
        (3, &["Forest", "Island", portal, portal, portal], 3, Some(2)),
        (2, &["Forest", "Island", portal, portal, portal], 2, Some(1)),
        (1, &["Forest", "Island", portal, portal, portal], 1, Some(0)),
        // The last life goes into {G}, so none is left for {X}.
        (1, &["Island", portal, portal], 0, None),
        // Brushland's {C} is free.
        (1, &["Brushland", "Island", portal], 1, None),
        (1, &["Brushland", "Forest", "Island", portal], 2, Some(1)),
    ];
    for &(life, battlefield, largest, automatic) in rows {
        for value in 0..=largest {
            let board = format!("X = {value} at {life} life from {battlefield:?}");
            let mut game = game(db, P0, battlefield, &["Hydroid Krasis"]);
            game.set_life(life);
            let spell = game.hand[0];
            assert!(game.offers_spell(spell), "{board}");
            let asked = game
                .runner
                .act(GameAction::CastSpell {
                    object_id: spell,
                    card_id: game.runner.state().objects[&spell].card_id,
                    targets: vec![],
                    payment_mode: CastPaymentMode::Auto,
                })
                .expect("an offered spell can be cast");
            let WaitingFor::ChooseXValue { max, .. } = asked.waiting_for else {
                panic!("X is announced first: {:?}", asked.waiting_for);
            };
            assert_eq!(max, largest, "{board}");
            let after = game
                .runner
                .act(GameAction::ChooseX { value })
                .expect("an X on offer");
            let paid = matches!(after.waiting_for, WaitingFor::Priority { .. });
            assert_eq!(paid, Some(value) <= automatic, "{board}");
            assert!(game.life(P0) > 0, "{board}");
        }
    }
}

/// An opponent's Portal costs that opponent the life. "If you control more than one
/// Thran Portal, the last ability of each of them applies only to itself" (ruling).
#[test]
fn each_portal_charges_its_own_controller_once() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let mut game = game(
        db,
        P1,
        &["Thran Portal/Swamp", "Thran Portal/Island", "Forest"],
        &[],
    );
    let [swamp, island, forest] = [0, 1, 2].map(|place| game.battlefield[place]);
    game.tap_for(forest, ManaType::Green);
    assert_eq!(game.life(P1), 20, "other lands are free");
    game.tap_for(swamp, ManaType::Black);
    assert_eq!(game.life(P1), 19);
    game.tap_for(island, ManaType::Blue);
    assert_eq!((game.life(P0), game.life(P1)), (20, 18));
}

/// "If Thran Portal somehow gains another mana ability, that ability also costs an
/// additional 1 life to activate" (ruling). Under Urborg each land is a Swamp
/// besides.
#[test]
fn a_mana_ability_that_the_portal_gains_costs_the_life_too() {
    let Some(db) = shared_card_db() else {
        return;
    };
    for mana in [ManaType::Green, ManaType::Black] {
        let mut game = game(
            db,
            P0,
            &["Thran Portal/Forest", "Urborg, Tomb of Yawgmoth"],
            &[],
        );
        let [portal, urborg] = [0, 1].map(|place| game.battlefield[place]);
        game.tap_for(urborg, ManaType::Black);
        assert_eq!(game.life(P0), 20);
        game.tap_for(portal, mana);
        assert_eq!(game.life(P0), 19, "{mana:?}");
    }
}

/// Blood Moon makes the Portal a Mountain without any other ability, so its mana is
/// free.
#[test]
fn a_portal_without_its_abilities_adds_mana_for_free() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let mut game = game(db, P0, &["Thran Portal/Swamp", "Blood Moon"], &[]);
    let portal = game.battlefield[0];
    assert!(game.taps_for(portal, ManaType::Black).is_empty());
    game.tap_for(portal, ManaType::Red);
    assert_eq!((game.life(P0), game.floating(ManaType::Red)), (20, 1));
}

/// Manascape Refractor "has all activated abilities of all lands on the
/// battlefield". The Portal's last ability is not among them and names "this land"
/// only, so the Refractor's mana is free, whichever of the two came first.
#[test]
fn an_artifact_with_the_portals_mana_ability_pays_no_life() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let mut game = game(db, P0, &["Thran Portal/Swamp"], &["Manascape Refractor"]);
    let refractor = game.hand[0];
    // The Portal's abilities have been settled, cost and all, before the Refractor
    // enters.
    assert_eq!(game.taps_for(game.battlefield[0], ManaType::Black).len(), 1);
    for _ in 0..3 {
        let colorless = ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]);
        game.runner.state_mut().players[0].mana_pool.add(colorless);
    }
    assert!(game.cast(refractor).is_empty(), "paid with floating mana");
    game.runner.advance_until_stack_empty();
    let objects = &mut game.runner.state_mut().objects;
    objects.get_mut(&refractor).expect("the Refractor").tapped = false;

    let taps: Vec<GameAction> = legal_actions_full(game.runner.state())
        .2
        .remove(&refractor)
        .unwrap_or_default();
    assert_eq!(taps.len(), 1, "the Portal's mana ability: {taps:?}");
    for tap in taps {
        game.runner.act(tap).expect("an offered ability is legal");
    }
    assert_eq!((game.life(P0), game.floating(ManaType::Black)), (20, 1));
    game.tap_for(game.battlefield[0], ManaType::Black);
    assert_eq!((game.life(P0), game.floating(ManaType::Black)), (19, 2));
}
