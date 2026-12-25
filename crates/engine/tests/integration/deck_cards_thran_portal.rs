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

    let taps: Vec<GameAction> = legal_actions(game.runner.state())
        .into_iter()
        .filter(|action| {
            matches!(action, GameAction::ActivateAbility { source_id, .. } if *source_id == refractor)
        })
        .collect();
    assert_eq!(taps.len(), 1, "the Portal's mana ability: {taps:?}");
    for tap in taps {
        game.runner.act(tap).expect("an offered ability is legal");
    }
    assert_eq!((game.life(P0), game.floating(ManaType::Black)), (20, 1));
    game.tap_for(game.battlefield[0], ManaType::Black);
    assert_eq!((game.life(P0), game.floating(ManaType::Black)), (19, 2));
}
