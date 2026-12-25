//! Automatic payment beside sources that cost mana themselves: a Signet
//! (`{1}, {T}: Add {G}{W}.`) must be paid for with mana that the cost it helps
//! to pay can spare.
//!
//! Two parties want mana kept while such a source is paid for. The cost still
//! being paid needs its colors: that is binding. The other cards in hand would
//! like theirs: that is a wish, and decides only between colors that the cost
//! can spare. Taking the larger of the two as one number refused {W}{W} from
//! Avacyn's Pilgrim, Elvish Mystic and Selesnya Signet as soon as a green card
//! was in hand: white and green both counted as wanted, and white paid the
//! Signet.
//!
//! What such a source costs itself is planned together with the cost it helps to
//! pay: which sources, in which order, and what each payment on the way must
//! leave. The plan spares what the player would rather keep (sacrificed sources,
//! creatures, life) and then taps as few sources as possible.
//!
//! The cards are the real ones from the shared fixture. Every payment here is
//! the automatic one, listed by `legal_actions` and carried out by `apply`.

use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap, HashSet};

use engine::ai_support::legal_actions;
use engine::database::card_db::CardDatabase;
use engine::game::casting::{ability_board_after_auto_tap, can_cast_object_now};
use engine::game::layers::flush_layers;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::game::zones::move_to_zone;
use engine::types::ability::{BasicLandType, ChosenAttribute, TapStateChange};
use engine::types::actions::GameAction;
use engine::types::card_type::CoreType;
use engine::types::format::FormatConfig;
use engine::types::game_state::{CastPaymentMode, GameState, PayCostKind, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaType::{self, Blue, Colorless, Green, White};
use engine::types::mana::{ManaCost, ManaCostShard, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::shared_card_db;

/// One card of every color, so that the hand wants every color.
const HAND_OF_EVERY_COLOR: &[&str] = &[
    "Divination",
    "Doom Blade",
    "Shock",
    "Three Visits",
    "Mana Tithe",
];

/// Hands that want no color, one color, or all of them.
const ONE_CARD_OR_ALL: [&[&str]; 5] = [
    &[],
    &["Mana Tithe"],
    &["Divination"],
    &["Three Visits"],
    HAND_OF_EVERY_COLOR,
];

/// P0's main phase with the named cards on the battlefield and in hand.
struct Board {
    runner: GameRunner,
    battlefield: Vec<ObjectId>,
    hand: Vec<ObjectId>,
}

fn board(db: &CardDatabase, battlefield: &[&str], hand: &[&str]) -> Board {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    fill(db, scenario, battlefield, hand)
}

/// A name with a slash is a Thran Portal and the type chosen for it.
fn fill(
    db: &CardDatabase,
    mut scenario: GameScenario,
    battlefield: &[&str],
    hand: &[&str],
) -> Board {
    let mut portals = Vec::new();
    let mut add = |names: &[&str], zone| -> Vec<ObjectId> {
        names
            .iter()
            .map(|entry| match entry.split_once('/') {
                Some((name, land_type)) => {
                    let id = scenario.add_real_card(P0, name, Zone::Hand, db);
                    portals.push((id, land_type.parse().expect("a basic land type")));
                    id
                }
                None => scenario.add_real_card(P0, entry, zone, db),
            })
            .collect()
    };
    let battlefield = add(battlefield, Zone::Battlefield);
    let hand = add(hand, Zone::Hand);
    add(&["Forest", "Forest"], Zone::Library);
    let mut runner = scenario.build();
    for (id, land_type) in portals {
        put_portal_onto_the_battlefield(runner.state_mut(), id, land_type);
    }
    flush_layers(runner.state_mut());
    Board {
        runner,
        battlefield,
        hand,
    }
}

/// An untapped Thran Portal with its type chosen, as from an earlier turn.
fn put_portal_onto_the_battlefield(
    state: &mut GameState,
    portal: ObjectId,
    land_type: BasicLandType,
) {
    move_to_zone(state, portal, Zone::Battlefield, &mut Vec::new());
    let portal = state.objects.get_mut(&portal).expect("the Portal");
    let choice = ChosenAttribute::BasicLandType(land_type);
    portal.chosen_attributes.push(choice);
    state.layers_dirty.mark_full();
}

impl Board {
    fn tap(&mut self, id: ObjectId) {
        let object = self.runner.state_mut().objects.get_mut(&id);
        object.expect("a permanent of this board").tapped = true;
    }

    fn tapped(&self, id: ObjectId) -> bool {
        self.runner.state().objects[&id].tapped
    }

    fn zone(&self, id: ObjectId) -> Zone {
        self.runner.state().objects[&id].zone
    }

    /// The mana that may pay for the first spell in hand.
    fn mana_for_the_spell(&self) -> &'static [PaysFor] {
        let spell = &self.runner.state().objects[&self.hand[0]];
        if spell.card_types.core_types.contains(&CoreType::Creature) {
            &[PaysFor::Anything, PaysFor::CreatureSpells]
        } else {
            &[PaysFor::Anything]
        }
    }

    fn hand_size(&self) -> usize {
        self.runner.state().players[0].hand.len()
    }

    fn floating(&self, color: ManaType) -> usize {
        self.runner.state().players[0].mana_pool.count_color(color)
    }

    fn offers(&self, wanted: impl Fn(&GameAction) -> bool) -> bool {
        legal_actions(self.runner.state()).iter().any(wanted)
    }

    fn offers_spell(&self, spell: ObjectId) -> bool {
        self.offers(
            |action| matches!(action, GameAction::CastSpell { object_id, .. } if *object_id == spell),
        )
    }

    /// Casts `spell` with automatic payment and returns the state after the
    /// payment: priority when it was paid, the payment window when not.
    fn cast(&mut self, spell: ObjectId) -> WaitingFor {
        let card_id = self.runner.state().objects[&spell].card_id;
        self.runner
            .act(GameAction::CastSpell {
                object_id: spell,
                card_id,
                targets: vec![],
                payment_mode: CastPaymentMode::Auto,
            })
            .expect("an offered spell can be cast")
            .waiting_for
    }

    /// Casts the Strike It Rich in hand and returns the Treasure it makes.
    fn make_a_treasure(&mut self) -> ObjectId {
        let red = ManaUnit::new(ManaType::Red, ObjectId(0), false, vec![]);
        self.runner.state_mut().players[0].mana_pool.add(red);
        let strike = *self.hand.last().expect("Strike It Rich is the last card");
        self.cast(strike);
        self.runner.advance_until_stack_empty();
        let state = self.runner.state();
        let made = state
            .battlefield
            .iter()
            .find(|id| state.objects[id].name == "Treasure");
        *made.expect("Strike It Rich makes a Treasure")
    }

    /// Activates one of Halo Fountain's untap abilities with automatic
    /// payment, untaps `untap` for it and lets it resolve.
    fn use_halo_fountain(&mut self, halo: ObjectId, ability_index: usize, untap: &[ObjectId]) {
        assert!(
            self.offers(|action| matches!(
                action,
                GameAction::ActivateAbility { source_id, ability_index: index, payment_mode }
                    if *source_id == halo
                        && *index == ability_index
                        && *payment_mode == CastPaymentMode::Auto
            )),
            "Halo Fountain's ability {ability_index} is offered with automatic payment, \
             with {:?} in hand",
            self.hand
                .iter()
                .map(|id| &self.runner.state().objects[id].name)
                .collect::<Vec<_>>()
        );
        let paid = self
            .runner
            .act(GameAction::ActivateAbility {
                source_id: halo,
                ability_index,
                payment_mode: CastPaymentMode::Auto,
            })
            .expect("the offered ability can be activated");
        let WaitingFor::PayCost {
            kind:
                PayCostKind::TapCreatures {
                    direction: TapStateChange::Untap,
                    ..
                },
            count,
            ..
        } = &paid.waiting_for
        else {
            panic!(
                "the mana is paid and the untap cost is next, got {:?}",
                paid.waiting_for
            );
        };
        assert_eq!(*count, untap.len());
        self.runner
            .act(GameAction::SelectCards {
                cards: untap.to_vec(),
            })
            .expect("the tapped creatures can be untapped");
        self.runner.advance_until_stack_empty();
    }
}

/// The player's own report: Halo Fountain's `{W}{W}, {T}, Untap two tapped
/// creatures you control: Draw a card.` from Avacyn's Pilgrim, Elvish Mystic
/// and Selesnya Signet, with Three Visits in hand.
#[test]
fn halo_fountain_draws_through_a_signet_whatever_the_hand_holds() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let sources = ["Avacyn's Pilgrim", "Elvish Mystic", "Selesnya Signet"];
    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        for hand in [
            &[][..],
            &["Three Visits"],
            &["Mana Tithe"],
            &["Three Visits", "Mana Tithe"],
            HAND_OF_EVERY_COLOR,
        ] {
            let names = order.map(|i| sources[i]);
            let mut board = board(
                db,
                &[
                    &["Halo Fountain", "Grizzly Bears", "Grizzly Bears"][..],
                    &names,
                ]
                .concat(),
                hand,
            );
            let [halo, first_bear, second_bear, mana @ ..] = &board.battlefield.clone()[..] else {
                unreachable!("the board was built with these permanents");
            };
            board.tap(*first_bear);
            board.tap(*second_bear);

            board.use_halo_fountain(*halo, 1, &[*first_bear, *second_bear]);

            assert_eq!(
                board.hand_size(),
                hand.len() + 1,
                "a card is drawn with {hand:?} in hand and {names:?} in play"
            );
            assert!(
                mana.iter().all(|&source| board.tapped(source)),
                "the Mystic pays for the Signet, and the Pilgrim and the Signet pay {{W}}{{W}}"
            );
            assert_eq!(
                board.floating(Green),
                1,
                "the Signet's green mana is left over"
            );
        }
    }
}

/// Growth Spiral costs `{G}{U}`. Mystic's green and Island's blue are floating
/// when the Signet has to be paid for. The Signet adds green itself, so green
/// is the one to pay with, whatever the hand would like.
#[test]
fn a_color_the_signet_adds_itself_can_pay_for_it() {
    let Some(db) = shared_card_db() else {
        return;
    };
    for others in [&[][..], &["Three Visits"], HAND_OF_EVERY_COLOR] {
        let mut board = board(
            db,
            &[
                "Selesnya Signet",
                "Elvish Mystic",
                "Elvish Mystic",
                "Island",
            ],
            &[&["Growth Spiral"][..], others].concat(),
        );
        let spell = board.hand[0];
        assert!(board.offers_spell(spell), "{{G}}{{U}} is payable");
        let after = board.cast(spell);
        assert!(
            matches!(after, WaitingFor::Priority { .. }) && board.zone(spell) == Zone::Stack,
            "{{G}}{{U}} is paid without asking the player, with {others:?} in hand: {after:?}"
        );
    }
}

/// The wish still counts where the cost can spare both colors: Halo
/// Fountain's `{W}` needs the Signet, and floating green or blue may pay for
/// it. The color of the card in hand stays.
#[test]
fn the_hand_decides_between_colors_the_cost_can_spare() {
    let Some(db) = shared_card_db() else {
        return;
    };
    // Green is left once more in both rows: the Signet adds it.
    for (in_hand, green_left, blue_left) in [("Three Visits", 2, 0), ("Divination", 1, 1)] {
        let mut board = board(
            db,
            &["Halo Fountain", "Grizzly Bears", "Selesnya Signet"],
            &[in_hand],
        );
        let (halo, bear) = (board.battlefield[0], board.battlefield[1]);
        board.tap(bear);
        for color in [Green, Blue] {
            let unit = ManaUnit::new(color, ObjectId(0), false, vec![]);
            board.runner.state_mut().players[0].mana_pool.add(unit);
        }

        board.use_halo_fountain(halo, 0, &[bear]);

        assert_eq!(
            (board.floating(Green), board.floating(Blue)),
            (green_left, blue_left),
            "with {in_hand} in hand"
        );
    }
}

/// Angus Mackenzie's `{G}{W}{U}, {T}: Prevent all combat damage that would be
/// dealt this turn.` One Signet pays for another here, and the one that pays
/// must keep the ability's colors as well.
#[test]
fn a_signet_that_pays_for_a_signet_keeps_the_abilitys_colors() {
    let Some(db) = shared_card_db() else {
        return;
    };
    for hand in ONE_CARD_OR_ALL {
        let mut board = board(
            db,
            &[
                "Angus Mackenzie",
                "Avacyn's Pilgrim",
                "Selesnya Signet",
                "Azorius Signet",
                "Azorius Signet",
            ],
            hand,
        );
        let angus = board.battlefield[0];
        assert!(
            board.offers(|action| matches!(
                action,
                GameAction::ActivateAbility { source_id, .. } if *source_id == angus
            )),
            "{{G}}{{W}}{{U}} is payable with {hand:?} in hand"
        );
        let after = board
            .runner
            .act(GameAction::ActivateAbility {
                source_id: angus,
                ability_index: 0,
                payment_mode: CastPaymentMode::Auto,
            })
            .expect("the offered ability can be activated")
            .waiting_for;
        assert!(
            matches!(after, WaitingFor::Priority { .. })
                && board.runner.state().stack.len() == 1
                && board.tapped(angus),
            "the ability is paid with {hand:?} in hand: {after:?}"
        );
    }
}

/// Queen Allenal of Ruadach costs `{G}{W}{W}`, cast from the command zone:
/// unlike a card in hand, a commander doesn't count its own colors among those
/// that the hand would like. White and green are floating and the cost needs
/// both when the first Signet is paid for, but only one of them comes back.
#[test]
fn a_commander_is_paid_through_two_signets_whatever_the_hand_holds() {
    let Some(db) = shared_card_db() else {
        return;
    };
    for hand in ONE_CARD_OR_ALL {
        let mut scenario = GameScenario::new_with_format(FormatConfig::commander(), 2, 7);
        scenario.at_phase(Phase::PreCombatMain);
        let queen = scenario.add_real_card(P0, "Queen Allenal of Ruadach", Zone::Hand, db);
        scenario.with_commander(queen);
        let mut board = fill(
            db,
            scenario,
            &[
                "Avacyn's Pilgrim",
                "Elvish Mystic",
                "Azorius Signet",
                "Simic Signet",
            ],
            hand,
        );
        assert!(
            board.offers_spell(queen),
            "{{G}}{{W}}{{W}} is payable with {hand:?} in hand"
        );
        let after = board.cast(queen);
        assert!(
            matches!(after, WaitingFor::Priority { .. }) && board.zone(queen) == Zone::Stack,
            "the commander is paid with {hand:?} in hand: {after:?}"
        );
    }
}

/// With Contamination in play Skycloud Expanse adds black mana only, so the
/// white mana that it names doesn't come back. `{1}{W}` from Avacyn's Pilgrim,
/// Elvish Mystic and the Expanse: the Expanse is paid for with green, which
/// the cost can spare in any case.
#[test]
fn a_replaced_output_does_not_pay_back_the_color_that_was_spent() {
    let Some(db) = shared_card_db() else {
        return;
    };
    for others in ONE_CARD_OR_ALL {
        let mut board = board(
            db,
            &[
                "Contamination",
                "Avacyn's Pilgrim",
                "Elvish Mystic",
                "Skycloud Expanse",
            ],
            &[&["Raise the Alarm"][..], others].concat(),
        );
        let spell = board.hand[0];
        assert!(board.offers_spell(spell), "{{1}}{{W}} is payable");
        let after = board.cast(spell);
        assert!(
            matches!(after, WaitingFor::Priority { .. }) && board.zone(spell) == Zone::Stack,
            "{{1}}{{W}} is paid without asking the player, with {others:?} in hand: {after:?}"
        );
    }
}

/// Gavony Township's `{2}{G}{W}, {T}: Put a +1/+1 counter on each creature you
/// control.` from three Forests and a Signet: the mana that pays for the Signet
/// is missing in the generic part, so all three Forests have to be tapped.
#[test]
fn the_mana_that_a_signet_costs_is_planned_for() {
    let Some(db) = shared_card_db() else {
        return;
    };
    for hand in ONE_CARD_OR_ALL {
        let mut board = board(
            db,
            &[
                "Gavony Township",
                "Grizzly Bears",
                "Forest",
                "Forest",
                "Forest",
                "Selesnya Signet",
            ],
            hand,
        );
        let [township, bear, sources @ ..] = &board.battlefield.clone()[..] else {
            unreachable!("the board was built with these permanents");
        };
        assert!(
            board.offers(|action| matches!(
                action,
                GameAction::ActivateAbility { source_id, ability_index: 1, .. }
                    if source_id == township
            )),
            "{{2}}{{G}}{{W}} is payable with {hand:?} in hand"
        );
        board
            .runner
            .act(GameAction::ActivateAbility {
                source_id: *township,
                ability_index: 1,
                payment_mode: CastPaymentMode::Auto,
            })
            .expect("the offered ability can be activated");
        assert!(sources.iter().all(|&source| board.tapped(source)));
        board.runner.advance_until_stack_empty();
        assert_eq!(
            board.runner.state().objects[bear].power(Reader::Outside),
            Some(3)
        );
    }
}

/// Casts the card in hand with automatic payment, which has to succeed without a
/// question, and returns the names of the mana sources used for it.
fn sources_used<'a>(board: &mut Board, sources: &[&'a str]) -> Vec<&'a str> {
    let spell = board.hand[0];
    assert!(board.offers_spell(spell), "payable from {sources:?}");
    let after = board.cast(spell);
    assert!(
        matches!(after, WaitingFor::Priority { .. }) && board.zone(spell) == Zone::Stack,
        "paid from {sources:?} without asking the player: {after:?}"
    );
    sources
        .iter()
        .zip(&board.battlefield)
        .filter(|(_, id)| {
            // A sacrificed Treasure is gone.
            let object = board.runner.state().objects.get(id);
            object.is_none_or(|object| object.zone != Zone::Battlefield || object.tapped)
        })
        .map(|(&name, _)| name)
        .collect()
}

/// {4} from Wastes and two Sol Rings: the land is picked first, and the second Sol
/// Ring then makes it unnecessary. No source here costs mana.
#[test]
fn a_source_that_a_later_one_makes_unnecessary_stays_untapped() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let sources = ["Wastes", "Sol Ring", "Sol Ring"];
    let mut board = board(db, &sources, &["Solemn Simulacrum"]);
    let used = sources_used(&mut board, &sources);
    assert_eq!(used, ["Sol Ring", "Sol Ring"]);
}

/// Payments that need the right sources in the right order, and no more of them
/// than necessary.
#[test]
fn sources_that_cost_mana_are_used_in_an_order_that_works() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let rows: &[(&str, &[&str], usize)] = &[
        // {G}{G}{W}: only the Simic Signet's blue mana can be spared, so it
        // has to pay for the Selesnya Signet, not the other way round.
        (
            "Congregation at Dawn",
            &["Elvish Mystic", "Selesnya Signet", "Simic Signet"],
            3,
        ),
        // {G}{U}: the blue mana has to come from Mystic Gate, whose {W/U} only
        // the Signet's white mana pays.
        (
            "Growth Spiral",
            &["Mystic Gate", "Selesnya Signet", "Forest"],
            3,
        ),
        // {W}{W}: the Gate is started through the Signet as well.
        (
            "White Knight",
            &["Mystic Gate", "Selesnya Signet", "Forest", "Forest"],
            3,
        ),
        // {3}{W}{W}, through two sources that cost mana.
        (
            "Serra Angel",
            &[
                "Selesnya Signet",
                "Azorius Signet",
                "Forest",
                "Forest",
                "Forest",
                "Forest",
            ],
            5,
        ),
    ];
    for &(spell, sources, needed) in rows {
        let mut board = board(db, sources, &[spell]);
        let used = sources_used(&mut board, sources);
        assert_eq!(used.len(), needed, "{spell} from {sources:?} used {used:?}");
    }
}

/// {W}{U}{B}{R}{G} from eight different sources that all cost mana, started by the {C} of
/// a filter land. Each of them can be the last one used, so hundreds of ways are looked
/// at before the plan is there.
#[test]
fn a_plan_is_found_among_eight_different_sources_that_cost_mana() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let sources = [
        "Simic Signet",
        "Fetid Heath",
        "Rakdos Signet",
        "Azorius Signet",
        "Selesnya Signet",
        "Izzet Signet",
        "Gruul Signet",
        "Cascade Bluffs",
    ];
    let mut board = board(db, &sources, &["Maelstrom Nexus"]);
    let used = sources_used(&mut board, &sources);
    assert_eq!(used.len(), 5, "{used:?}");
}

/// Angus Mackenzie's {G}{W}{U} from Avacyn's Pilgrim and four Signets needs the
/// Pilgrim, one Selesnya and one Azorius Signet. The other two stay untapped.
#[test]
fn a_chain_of_signets_taps_no_signet_it_can_do_without() {
    let Some(db) = shared_card_db() else {
        return;
    };
    for hand in ONE_CARD_OR_ALL {
        let mut board = board(
            db,
            &[
                "Angus Mackenzie",
                "Avacyn's Pilgrim",
                "Selesnya Signet",
                "Selesnya Signet",
                "Azorius Signet",
                "Azorius Signet",
            ],
            hand,
        );
        board
            .runner
            .act(GameAction::ActivateAbility {
                source_id: board.battlefield[0],
                ability_index: 0,
                payment_mode: CastPaymentMode::Auto,
            })
            .expect("{G}{W}{U} is payable");
        let tapped = board.battlefield[1..]
            .iter()
            .filter(|&&source| board.tapped(source))
            .count();
        assert_eq!(tapped, 3, "with {hand:?} in hand");
    }
}

/// A Treasure is not sacrificed, no life is paid and no creature is tapped while
/// lands and Signets do, although each of them would save a tap.
#[test]
fn a_plan_spares_treasures_life_and_creatures_before_it_saves_taps() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let rows: &[(&str, &[&str], &[&str], i32)] = &[
        // {W}: one tap of the first source would do, the others need two.
        (
            "Savannah Lions",
            &["Avacyn's Pilgrim", "Selesnya Signet", "Forest"],
            &["Selesnya Signet", "Forest"],
            0,
        ),
        (
            "Savannah Lions",
            &["Brushland", "Selesnya Signet", "Forest"],
            &["Selesnya Signet", "Forest"],
            0,
        ),
        (
            "Savannah Lions",
            &["Treasure", "Selesnya Signet", "Forest"],
            &["Selesnya Signet", "Forest"],
            0,
        ),
        // {W}{W}: one of the first two has to help, and the Treasure is kept.
        (
            "White Knight",
            &["Treasure", "Avacyn's Pilgrim", "Selesnya Signet", "Forest"],
            &["Avacyn's Pilgrim", "Selesnya Signet", "Forest"],
            0,
        ),
        (
            "White Knight",
            &["Treasure", "Brushland", "Selesnya Signet", "Forest"],
            &["Brushland", "Selesnya Signet", "Forest"],
            1,
        ),
        // {1}{W} without a Signet: Brushland could give {C} for the generic mana,
        // but that is no reason to take the white mana from the Treasure.
        (
            "Raise the Alarm",
            &["Treasure", "Brushland", "Forest"],
            &["Brushland", "Forest"],
            1,
        ),
        // Without the Forest the Treasure is needed in any case. Then it gives the
        // white mana, and the other source {C} without damage.
        (
            "Raise the Alarm",
            &["Treasure", "Brushland"],
            &["Treasure", "Brushland"],
            0,
        ),
        (
            "Raise the Alarm",
            &["Treasure", "Talisman of Unity"],
            &["Treasure", "Talisman of Unity"],
            0,
        ),
        // Nothing else is left: the Treasure is sacrificed.
        (
            "White Knight",
            &["Treasure", "Selesnya Signet", "Forest"],
            &["Treasure", "Selesnya Signet", "Forest"],
            0,
        ),
    ];
    for &(spell, sources, expected, damage) in rows {
        assert_eq!(
            sources_and_damage(db, spell, sources),
            (expected.to_vec(), damage),
            "{spell} from {sources:?}"
        );
    }
}

/// The sources that automatic payment uses for `spell`, in the order of
/// `sources`, and the damage they deal. A Treasure among them comes first.
fn sources_and_damage<'a>(
    db: &CardDatabase,
    spell: &str,
    sources: &[&'a str],
) -> (Vec<&'a str>, i32) {
    let (treasures, cards): (Vec<&str>, Vec<&str>) =
        sources.iter().partition(|&&name| name == "Treasure");
    let mut board = board(db, &cards, &[spell, "Strike It Rich"]);
    if !treasures.is_empty() {
        let treasure = board.make_a_treasure();
        board.battlefield.insert(0, treasure);
    }
    let life = board.runner.state().players[0].life;
    let used = sources_used(&mut board, sources);
    (used, life - board.runner.state().players[0].life)
}

/// Mana for certain payments only has its place beside a Signet, and no Treasure is
/// sacrificed for want of it: Delighted Halfling's any color for legendary spells, Ancient
/// Ziggurat's for creature spells, Castle Garenbrig's six {G}, which cost
/// {2}{G}{G} themselves.
#[test]
fn mana_for_certain_payments_only_is_planned_beside_a_signet() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let rows: &[(&str, &[&str], &[&str])] = &[
        // {G}{W}{U}, a legendary creature.
        (
            "Angus Mackenzie",
            &[
                "Treasure",
                "Delighted Halfling",
                "Forest",
                "Selesnya Signet",
            ],
            &["Delighted Halfling", "Forest", "Selesnya Signet"],
        ),
        (
            "Angus Mackenzie",
            &["Treasure", "Ancient Ziggurat", "Forest", "Selesnya Signet"],
            &["Ancient Ziggurat", "Forest", "Selesnya Signet"],
        ),
        // {G}{U}, an instant: the Ziggurat is no help.
        (
            "Growth Spiral",
            &["Treasure", "Ancient Ziggurat", "Forest", "Simic Signet"],
            &["Forest", "Simic Signet"],
        ),
        // {G}{W}. Omen Hawker's {C}{U} is for abilities only, so it pays for the
        // Signet and not for the spell.
        (
            "Watchwolf",
            &["Omen Hawker", "Selesnya Signet"],
            &["Omen Hawker", "Selesnya Signet"],
        ),
        // {2}{G}{W}: the Hawker's mana is no reason to give up the plan.
        (
            "Huatli, Radiant Champion",
            &[
                "Omen Hawker",
                "Forest",
                "Forest",
                "Forest",
                "Selesnya Signet",
            ],
            &["Forest", "Forest", "Forest", "Selesnya Signet"],
        ),
        // {G}{G}{W}, an instant. Vedalken Engineer's mana is for artifact spells and
        // abilities of artifacts, and the Signets are artifacts.
        (
            "Congregation at Dawn",
            &[
                "Vedalken Engineer",
                "Elvish Mystic",
                "Selesnya Signet",
                "Simic Signet",
            ],
            &["Elvish Mystic", "Selesnya Signet", "Simic Signet"],
        ),
        // {4}{G}{G}, a creature: the Signet helps to start the Castle.
        (
            "Craw Wurm",
            &[
                "Treasure",
                "Forest",
                "Forest",
                "Forest",
                "Castle Garenbrig",
                "Selesnya Signet",
            ],
            &[
                "Forest",
                "Forest",
                "Forest",
                "Castle Garenbrig",
                "Selesnya Signet",
            ],
        ),
    ];
    for &(spell, sources, expected) in rows {
        assert_eq!(
            sources_and_damage(db, spell, sources),
            (expected.to_vec(), 0),
            "{spell} from {sources:?}"
        );
    }
}

/// Prismite: "{2}: Add one mana of any color." Its ability has no {T}, so the player
/// pays with it by hand, and a spell that needs it is offered only when the two mana
/// are there as well.
#[test]
fn a_mana_ability_without_a_tap_is_offered_only_with_the_mana_it_costs() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let rows: &[(&str, &[&str], bool)] = &[
        // {W}{W}: Prismite would need two mana, and only the Forest is left.
        ("White Knight", &["Forest", "Plains", "Prismite"], false),
        (
            "White Knight",
            &["Forest", "Forest", "Plains", "Prismite"],
            true,
        ),
        // {W}{W} through two Prismites takes four mana, or three with a Plains.
        (
            "White Knight",
            &["Elvish Mystic", "Forest", "Prismite", "Prismite"],
            false,
        ),
        // {1}{G}{W} from three lands: the white mana costs two of them.
        (
            "Loxodon Smiter",
            &["Forest", "Forest", "Forest", "Prismite"],
            false,
        ),
        (
            "Loxodon Smiter",
            &["Forest", "Forest", "Forest", "Forest", "Prismite"],
            true,
        ),
        // {W}: one Forest is enough when it adds two mana.
        ("Savannah Lions", &["Forest", "Prismite"], false),
        (
            "Savannah Lions",
            &["Forest", "Prismite", "Mana Reflection"],
            true,
        ),
        (
            "Savannah Lions",
            &["Forest", "Prismite", "Zendikar Resurgent"],
            true,
        ),
    ];
    for &(spell, sources, payable) in rows {
        let board = board(db, sources, &[spell]);
        let offered = board.offers_spell(board.hand[0]);
        assert_eq!(offered, payable, "{spell} from {sources:?}");
    }
}

/// What a payment uses up, in the order in which the player would rather keep it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Price {
    damage: usize,
    creatures: usize,
    sources: usize,
}

/// A mana source of the random boards.
struct Source {
    name: &'static str,
    is_creature: bool,
    is_land: bool,
    abilities: &'static [Ability],
}

/// A permanent that changes what the sources of a random board add.
struct Beside {
    name: Option<&'static str>,
    multiplier: usize,
    adds_one_more: AddsOneMore,
}

/// When a triggered mana ability adds one more mana of a type that the tap produced.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AddsOneMore {
    Never,
    /// "Whenever you tap a land for mana, add one mana of any type that land produced."
    ForALand,
    /// "Whenever you tap a permanent for {C}, add an additional {C}."
    ForColorless,
}

const NOTHING: Beside = Beside {
    name: None,
    multiplier: 1,
    adds_one_more: AddsOneMore::Never,
};
const MANA_REFLECTION: Beside = Beside {
    name: Some("Mana Reflection"),
    multiplier: 2,
    adds_one_more: AddsOneMore::Never,
};
const ZENDIKAR_RESURGENT: Beside = Beside {
    name: Some("Zendikar Resurgent"),
    multiplier: 1,
    adds_one_more: AddsOneMore::ForALand,
};
const FORSAKEN_MONUMENT: Beside = Beside {
    name: Some("Forsaken Monument"),
    multiplier: 1,
    adds_one_more: AddsOneMore::ForColorless,
};

/// One of its mana abilities: the mana that pays its cost (one of `cost`, or
/// none), the mana it adds, what that may pay for and the damage it deals to its
/// controller.
struct Ability {
    cost: &'static [ManaType],
    adds: &'static [ManaType],
    pays_for: PaysFor,
    damage: usize,
}

/// What mana may be spent on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PaysFor {
    Anything,
    CreatureSpells,
}

const NO_MANA: &[ManaType] = &[];
const ANY_MANA: &[ManaType] = &[White, Blue, Green, Colorless];

const fn tap(adds: &'static [ManaType]) -> Ability {
    paid(NO_MANA, adds)
}

const fn paid(cost: &'static [ManaType], adds: &'static [ManaType]) -> Ability {
    Ability {
        cost,
        adds,
        pays_for: PaysFor::Anything,
        damage: 0,
    }
}

const fn for_creature_spells(adds: &'static [ManaType]) -> Ability {
    Ability {
        cost: NO_MANA,
        adds,
        pays_for: PaysFor::CreatureSpells,
        damage: 0,
    }
}

const fn hurting(adds: &'static [ManaType]) -> Ability {
    Ability {
        cost: NO_MANA,
        adds,
        pays_for: PaysFor::Anything,
        damage: 1,
    }
}

const fn permanent(name: &'static str, abilities: &'static [Ability]) -> Source {
    Source {
        name,
        is_creature: false,
        is_land: false,
        abilities,
    }
}

const fn land(name: &'static str, abilities: &'static [Ability]) -> Source {
    Source {
        is_land: true,
        ..permanent(name, abilities)
    }
}

const fn creature(name: &'static str, abilities: &'static [Ability]) -> Source {
    Source {
        is_creature: true,
        ..permanent(name, abilities)
    }
}

const PLAINS: Source = land("Plains", &[tap(&[White])]);
const FOREST: Source = land("Forest", &[tap(&[Green])]);
const ISLAND: Source = land("Island", &[tap(&[Blue])]);
const SELESNYA_SIGNET: Source = permanent("Selesnya Signet", &[paid(ANY_MANA, &[Green, White])]);
const AZORIUS_SIGNET: Source = permanent("Azorius Signet", &[paid(ANY_MANA, &[White, Blue])]);
const ELVISH_MYSTIC: Source = creature("Elvish Mystic", &[tap(&[Green])]);
/// Black and red are as good as any other color for generic mana.
const ANCIENT_ZIGGURAT: Source = land(
    "Ancient Ziggurat",
    &[
        for_creature_spells(&[White]),
        for_creature_spells(&[Blue]),
        for_creature_spells(&[Green]),
    ],
);
const MYSTIC_GATE: Source = land(
    "Mystic Gate",
    &[
        tap(&[Colorless]),
        paid(&[White, Blue], &[White, White]),
        paid(&[White, Blue], &[White, Blue]),
        paid(&[White, Blue], &[Blue, Blue]),
    ],
);

const SOURCES: &[Source] = &[
    PLAINS,
    FOREST,
    ISLAND,
    creature("Avacyn's Pilgrim", &[tap(&[White])]),
    ELVISH_MYSTIC,
    SELESNYA_SIGNET,
    AZORIUS_SIGNET,
    permanent("Simic Signet", &[paid(ANY_MANA, &[Green, Blue])]),
    land("Skycloud Expanse", &[paid(ANY_MANA, &[White, Blue])]),
    permanent("Sol Ring", &[tap(&[Colorless, Colorless])]),
    permanent(
        "Talisman of Unity",
        &[tap(&[Colorless]), hurting(&[Green]), hurting(&[White])],
    ),
];

/// Filter lands beside a Signet and basic lands.
const FILTER_LANDS: &[Source] = &[
    MYSTIC_GATE,
    MYSTIC_GATE,
    PLAINS,
    ISLAND,
    FOREST,
    SELESNYA_SIGNET,
];

/// Mana for creature spells only, beside Signets.
const CREATURE_MANA: &[Source] = &[
    ANCIENT_ZIGGURAT,
    ANCIENT_ZIGGURAT,
    SELESNYA_SIGNET,
    AZORIUS_SIGNET,
    FOREST,
    PLAINS,
    ELVISH_MYSTIC,
];

/// Thran Portals, whose mana costs a life, among other sources and Signets.
/// No creature is among them: a land that costs life goes before a creature, as Mana
/// Confluence does.
const PORTALS: &[Source] = &[
    land("Thran Portal/Forest", &[hurting(&[Green])]),
    land("Thran Portal/Plains", &[hurting(&[White])]),
    land("Thran Portal/Island", &[hurting(&[Blue])]),
    SELESNYA_SIGNET,
    AZORIUS_SIGNET,
    FOREST,
    PLAINS,
    ISLAND,
];

/// Lands with one type and with several, and nothing that costs mana.
const LANDS: &[Source] = &[
    land("Savannah", &[tap(&[Green]), tap(&[White])]),
    land("Tundra", &[tap(&[White]), tap(&[Blue])]),
    land("Tropical Island", &[tap(&[Green]), tap(&[Blue])]),
    FOREST,
    PLAINS,
    ISLAND,
];

/// The same with Signets.
const LANDS_AND_SIGNETS: &[Source] = &[
    land("Savannah", &[tap(&[Green]), tap(&[White])]),
    land("Tundra", &[tap(&[White]), tap(&[Blue])]),
    FOREST,
    ISLAND,
    SELESNYA_SIGNET,
    AZORIUS_SIGNET,
];

/// Lands that cost life or hurt, beside a creature, a Signet and an artifact that is
/// sacrificed.
const SOURCES_FOR_LOW_LIFE: &[Source] = &[
    land("Thran Portal/Forest", &[hurting(&[Green])]),
    land("Thran Portal/Plains", &[hurting(&[White])]),
    BRUSHLAND,
    BRUSHLAND,
    FOREST,
    ELVISH_MYSTIC,
    SELESNYA_SIGNET,
    permanent("Lotus Petal", &[tap(&[White]), tap(&[Blue]), tap(&[Green])]),
];
const BRUSHLAND: Source = land(
    "Brushland",
    &[tap(&[Colorless]), hurting(&[Green]), hurting(&[White])],
);

/// Lands that cost life or hurt, and nothing that costs mana.
const LANDS_FOR_LOW_LIFE: &[Source] = &[
    land("Thran Portal/Forest", &[hurting(&[Green])]),
    land("Thran Portal/Island", &[hurting(&[Blue])]),
    BRUSHLAND,
    FOREST,
    ISLAND,
    ELVISH_MYSTIC,
];

/// Sources of colorless mana, of colors and of either.
const COLORS_AND_COLORLESS: &[Source] = &[
    FOREST,
    FOREST,
    ISLAND,
    BRUSHLAND,
    land("Wastes", &[tap(&[Colorless])]),
    permanent("Sol Ring", &[tap(&[Colorless, Colorless])]),
    ELVISH_MYSTIC,
];

/// A cost of the random boards: its colored mana and its generic mana.
struct Cost {
    colored: &'static [ManaType],
    generic: usize,
}

const fn cost(colored: &'static [ManaType], generic: usize) -> Cost {
    Cost { colored, generic }
}

/// Spells for boards of two to five sources.
const SMALL_SPELLS: &[(&str, Cost)] = &[
    ("White Knight", cost(&[White, White], 0)),
    ("Growth Spiral", cost(&[Green, Blue], 0)),
    ("Raise the Alarm", cost(&[White], 1)),
    ("Grizzly Bears", cost(&[Green], 1)),
    ("Glorious Anthem", cost(&[White, White], 1)),
];

/// Spells for lands that give one color or another: most need a different one from each.
const SPELLS_OF_SEVERAL_COLORS: &[(&str, Cost)] = &[
    ("Watchwolf", cost(&[Green, White], 0)),
    ("Growth Spiral", cost(&[Green, Blue], 0)),
    ("Loxodon Smiter", cost(&[Green, White], 1)),
    ("Angus Mackenzie", cost(&[Green, White, Blue], 0)),
    ("White Knight", cost(&[White, White], 0)),
];

/// Spells for boards of five to eight sources.
const BIG_SPELLS: &[(&str, Cost)] = &[
    ("Serra Angel", cost(&[White, White], 3)),
    ("Craw Wurm", cost(&[Green, Green], 4)),
    ("Air Elemental", cost(&[Blue, Blue], 3)),
    ("Solemn Simulacrum", cost(&[], 4)),
    ("Aesi, Tyrant of Gyre Strait", cost(&[Green, Blue], 4)),
];

/// Spells for boards with mana for creature spells only: four creatures and
/// an instant.
const CREATURES_AND_ONE_INSTANT: &[(&str, Cost)] = &[
    ("Angus Mackenzie", cost(&[Green, White, Blue], 0)),
    ("White Knight", cost(&[White, White], 0)),
    ("Grizzly Bears", cost(&[Green], 1)),
    ("Serra Angel", cost(&[White, White], 3)),
    ("Growth Spiral", cost(&[Green, Blue], 0)),
];

/// Costs of abilities. From three colored mana on, the Signets need each
/// other's mana, and the needs of the ability have to reach all of them.
const ABILITY_COSTS: &[Cost] = &[
    cost(&[White, White], 0),
    cost(&[Green, White, Blue], 0),
    cost(&[Green, Green, White], 0),
    cost(&[Green, White, White], 0),
    cost(&[White, White, Blue], 0),
    cost(&[Green, White, Blue, Blue], 0),
    cost(&[Green, Green, White, White], 0),
    cost(&[Green, White, Blue], 1),
    cost(&[Green, White, White], 1),
    cost(&[Green, Green, White, Blue], 1),
];

impl Cost {
    fn mana_cost(&self) -> ManaCost {
        ManaCost::Cost {
            shards: self
                .colored
                .iter()
                .map(|color| match color {
                    White => ManaCostShard::White,
                    Blue => ManaCostShard::Blue,
                    Green => ManaCostShard::Green,
                    other => panic!("no cost here asks for {other:?}"),
                })
                .collect(),
            generic: u32::try_from(self.generic).expect("a small cost"),
        }
    }
}

fn slot(kind: ManaType) -> usize {
    match kind {
        White => 0,
        Blue => 1,
        ManaType::Black => 2,
        ManaType::Red => 3,
        Green => 4,
        Colorless => 5,
    }
}

/// The truth, found by trying every order of the mana abilities and every way to
/// pay for them, the cheapest first: what the best payment of `cost` uses up, or
/// `None` when `sources` can't pay it for at most `life` damage. `usable` is the mana that
/// this cost may be paid with; the mana abilities on the way take [`PaysFor::Anything`]
/// only.
fn cheapest(
    sources: &[&Source],
    cost: &Cost,
    beside: &Beside,
    usable: &[PaysFor],
    life: usize,
) -> Option<Price> {
    let nothing = Price {
        creatures: 0,
        damage: 0,
        sources: 0,
    };
    // The mana that pays for anything, then the mana with a condition.
    let mut boards = BinaryHeap::from([Reverse((nothing, 0u32, [[0usize; 6]; 2]))]);
    let mut seen = HashSet::new();
    while let Some(Reverse((price, used, pool))) = boards.pop() {
        if !seen.insert((used, pool, price.damage)) {
            continue;
        }
        let [mut rest, conditional] = pool;
        for (units, more) in rest.iter_mut().zip(conditional) {
            *units += more;
        }
        let colors_paid = cost.colored.iter().all(|&color| {
            let units = &mut rest[slot(color)];
            let paid = *units > 0;
            *units = units.saturating_sub(1);
            paid
        });
        if colors_paid && rest.iter().sum::<usize>() >= cost.generic {
            return Some(price);
        }
        let unused = |i: usize| used & (1 << i) == 0;
        for (i, source) in sources.iter().enumerate().filter(|(i, _)| unused(*i)) {
            // Of two equal sources it makes no difference which one is used.
            if (0..i).any(|earlier| unused(earlier) && sources[earlier].name == source.name) {
                continue;
            }
            for ability in source.abilities {
                if !usable.contains(&ability.pays_for) || price.damage + ability.damage > life {
                    continue;
                }
                let pools = match ability.cost {
                    [] => vec![pool],
                    kinds => kinds
                        .iter()
                        .filter(|&&kind| pool[0][slot(kind)] > 0)
                        .map(|&kind| {
                            let mut left = pool;
                            left[0][slot(kind)] -= 1;
                            left
                        })
                        .collect(),
                };
                let more: BTreeSet<Option<usize>> = match beside.adds_one_more {
                    AddsOneMore::ForALand if source.is_land => {
                        ability.adds.iter().map(|&kind| Some(slot(kind))).collect()
                    }
                    AddsOneMore::ForColorless if ability.adds.contains(&Colorless) => {
                        BTreeSet::from([Some(slot(Colorless))])
                    }
                    AddsOneMore::Never | AddsOneMore::ForALand | AddsOneMore::ForColorless => {
                        BTreeSet::from([None])
                    }
                };
                let results = pools
                    .into_iter()
                    .flat_map(|pool| more.iter().map(move |&more| (pool, more)));
                for (mut left, more) in results {
                    for &kind in ability.adds {
                        let kept = usize::from(ability.pays_for != PaysFor::Anything);
                        left[kept][slot(kind)] += beside.multiplier;
                    }
                    if let Some(kind) = more {
                        left[0][kind] += 1;
                    }
                    let price = Price {
                        creatures: price.creatures + usize::from(source.is_creature),
                        damage: price.damage + ability.damage,
                        sources: price.sources + 1,
                    };
                    boards.push(Reverse((price, used | (1 << i), left)));
                }
            }
        }
    }
    None
}

/// More than any payment here costs.
const ENOUGH_LIFE: usize = 20;

/// The random boards, from a fixed seed.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % sides
    }

    /// `smallest` sources of `kinds` or up to three more, one of which costs mana if
    /// some of `kinds` do.
    fn sources(&mut self, kinds: &'static [Source], smallest: usize) -> Vec<&'static Source> {
        loop {
            let sources: Vec<_> = (0..smallest + self.roll(4))
                .map(|_| &kinds[self.roll(kinds.len())])
                .collect();
            let costs_mana =
                |source: &Source| source.abilities.iter().any(|row| !row.cost.is_empty());
            if !kinds.iter().any(costs_mana) || sources.iter().any(|source| costs_mana(source)) {
                return sources;
            }
        }
    }
}

/// What automatic payment uses up when it pays `cost` for an ability of the first
/// permanent of `board` from the others, `sources`; `None` when it can't.
fn price_for_an_ability(board: &Board, sources: &[&Source], cost: &Cost) -> Option<Price> {
    let before = board.runner.state();
    let (after, paid) = ability_board_after_auto_tap(
        before,
        P0,
        board.battlefield[0],
        Some(1),
        &cost.mana_cost(),
        &HashSet::new(),
    );
    paid.then(|| price_paid(board, sources, before, &after))
}

/// What was used up of `sources`, the last permanents of `board`.
fn price_paid(board: &Board, sources: &[&Source], before: &GameState, after: &GameState) -> Price {
    let first = board.battlefield.len() - sources.len();
    let used = || {
        sources
            .iter()
            .zip(&board.battlefield[first..])
            .filter(|(_, id)| after.objects[id].tapped)
    };
    Price {
        creatures: used().filter(|(source, _)| source.is_creature).count(),
        damage: usize::try_from(before.players[0].life - after.players[0].life)
            .expect("paying gains no life"),
        sources: used().count(),
    }
}

/// How automatic payment pays for the spell in hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpellPayment {
    Paid(Price),
    /// The player has to finish the payment by hand.
    Window,
    Refused,
}

fn price_for_the_spell(board: &mut Board, sources: &[&Source]) -> SpellPayment {
    let spell = board.hand[0];
    let before = board.runner.state().clone();
    if !can_cast_object_now(&before, P0, spell) {
        return SpellPayment::Refused;
    }
    match board.cast(spell) {
        WaitingFor::Priority { .. } if board.zone(spell) == Zone::Stack => {
            SpellPayment::Paid(price_paid(board, sources, &before, board.runner.state()))
        }
        WaitingFor::ManaPayment { .. } => SpellPayment::Window,
        other => panic!("the cast stopped at {other:?}"),
    }
}

/// Random boards, each compared with the truth of [`cheapest`], once with the
/// spell alone in hand and once with a card of every color beside it: whether the
/// spell's cost can be paid, for the spell and for an ability, and what the payment
/// uses up.
#[test]
fn automatic_payment_agrees_with_trying_every_order_on_random_boards() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let mut dice = Dice(1);
    let (mut payable, mut unpayable) = (0, 0);
    let mut wrong = Vec::new();
    for (kinds, smallest, spells, boards, beside) in [
        (SOURCES, 2, SMALL_SPELLS, 60, NOTHING),
        (SOURCES, 5, BIG_SPELLS, 40, NOTHING),
        (FILTER_LANDS, 3, SMALL_SPELLS, 12, NOTHING),
        (SOURCES, 2, BIG_SPELLS, 8, MANA_REFLECTION),
        (CREATURE_MANA, 3, CREATURES_AND_ONE_INSTANT, 20, NOTHING),
        (PORTALS, 2, SMALL_SPELLS, 20, NOTHING),
        (LANDS, 1, SPELLS_OF_SEVERAL_COLORS, 20, ZENDIKAR_RESURGENT),
        (
            LANDS_AND_SIGNETS,
            2,
            SPELLS_OF_SEVERAL_COLORS,
            12,
            ZENDIKAR_RESURGENT,
        ),
    ] {
        for _ in 0..boards {
            let sources = dice.sources(kinds, smallest);
            let names: Vec<_> = sources.iter().map(|source| source.name).collect();
            let field: Vec<_> = std::iter::once("Halo Fountain")
                .chain(beside.name)
                .chain(names.iter().copied())
                .collect();
            for (spell, cost) in spells {
                let boards = [&[][..], HAND_OF_EVERY_COLOR]
                    .map(|others| board(db, &field, &[&[*spell][..], others].concat()));
                let [for_an_ability, for_the_spell] =
                    [&[PaysFor::Anything][..], boards[0].mana_for_the_spell()]
                        .map(|usable| cheapest(&sources, cost, &beside, usable, ENOUGH_LIFE));
                match for_the_spell {
                    Some(_) => payable += 1,
                    None => unpayable += 1,
                }
                let expected = for_the_spell.map_or(SpellPayment::Refused, SpellPayment::Paid);
                for mut board in boards {
                    let ability = price_for_an_ability(&board, &sources, cost);
                    let cast = price_for_the_spell(&mut board, &sources);
                    if (ability, cast) != (for_an_ability, expected) {
                        let best = (for_an_ability, for_the_spell);
                        wrong.push((*spell, field.clone(), best, ability, cast));
                    }
                }
            }
        }
    }
    assert!(
        payable > 100 && unpayable > 40,
        "the boards show both answers: {payable} payable, {unpayable} not"
    );
    assert!(
        wrong.is_empty(),
        "of {payable} payable costs, the spell, the board, the best payments for an ability and \
         for the spell, and those that were made: {wrong:#?}"
    );
}

/// The same for abilities, with up to four colored mana and with one color in
/// hand. No spell with the ability's colors is in hand here: it would want
/// just the colors that the cost needs, and hide a payment that asks the hand.
#[test]
fn no_hand_decides_whether_an_ability_can_be_paid() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let mut dice = Dice(2);
    let (mut payable, mut unpayable) = (0, 0);
    let mut wrong = Vec::new();
    for (kinds, boards) in [(SOURCES, 80), (FILTER_LANDS, 20), (PORTALS, 20)] {
        for _ in 0..boards {
            let sources = dice.sources(kinds, 3);
            let names: Vec<_> = sources.iter().map(|source| source.name).collect();
            let battlefield = [&["Halo Fountain"][..], &names].concat();
            let boards = ONE_CARD_OR_ALL.map(|hand| board(db, &battlefield, hand));
            for cost in ABILITY_COSTS {
                let best = cheapest(&sources, cost, &NOTHING, &[PaysFor::Anything], ENOUGH_LIFE);
                match best {
                    Some(_) => payable += 1,
                    None => unpayable += 1,
                }
                let payments = boards
                    .each_ref()
                    .map(|board| price_for_an_ability(board, &sources, cost));
                if payments.iter().any(|payment| *payment != best) {
                    let label = format!("{:?} and {}", cost.colored, cost.generic);
                    wrong.push((label, names.clone(), best, payments));
                }
            }
        }
    }
    assert!(
        payable > 300 && unpayable > 100,
        "the boards show both answers: {payable} payable, {unpayable} not"
    );
    assert!(
        wrong.is_empty(),
        "of {payable} payable costs, the cost, the board, the best payment and the ones made with \
         {ONE_CARD_OR_ALL:?} in hand: {wrong:#?}"
    );
}

/// How a payment for at most `life` damage has to come out: made automatically if a
/// life is left, by the player's own clicks if it takes all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AtLowLife {
    Automatic,
    ByHand,
    Refused,
}

fn at_low_life(sources: &[&Source], cost: &Cost, beside: &Beside, life: usize) -> AtLowLife {
    let payable = |damage| cheapest(sources, cost, beside, &[PaysFor::Anything], damage).is_some();
    if payable(life - 1) {
        AtLowLife::Automatic
    } else if payable(life) {
        AtLowLife::ByHand
    } else {
        AtLowLife::Refused
    }
}

/// CR 704.5a: with 1 to 3 life, random boards of lands that cost life or hurt. Automatic
/// payment leaves a life and is made whenever one can be left.
#[test]
fn no_automatic_payment_costs_the_last_life_on_random_boards() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let mut dice = Dice(3);
    let mut seen = [0; 3];
    let mut wrong = Vec::new();
    for board_number in 0..90 {
        let life = 1 + board_number % 3;
        let kinds = [SOURCES_FOR_LOW_LIFE, LANDS_FOR_LOW_LIFE][board_number / 3 % 2];
        let sources = dice.sources(kinds, 1);
        let names: Vec<_> = sources.iter().map(|source| source.name).collect();
        for (spell, cost) in SMALL_SPELLS {
            let expected = at_low_life(&sources, cost, &NOTHING, life);
            seen[expected as usize] += 1;
            let mut board = board(db, &names, &[spell]);
            board.runner.state_mut().players[0].life = life as i32;
            let cast = match price_for_the_spell(&mut board, &sources) {
                SpellPayment::Paid(_) => AtLowLife::Automatic,
                SpellPayment::Window => AtLowLife::ByHand,
                SpellPayment::Refused => AtLowLife::Refused,
            };
            let left = board.runner.state().players[0].life;
            if cast != expected || left < 1 {
                wrong.push((*spell, life, names.clone(), expected, cast, left));
            }
        }
    }
    assert!(
        seen.iter().all(|&count| count > 20),
        "automatic, by hand, refused: {seen:?}"
    );
    assert!(
        wrong.is_empty(),
        "the spell, the life, the board, what is right, what happened and the life left: \
         {wrong:#?}"
    );
}

/// The largest X on offer can be paid, and one more could not: beside Forsaken Monument,
/// which adds to colorless mana only, and with little life.
#[test]
fn the_largest_x_on_offer_is_the_largest_that_can_be_paid_on_random_boards() {
    let Some(db) = shared_card_db() else {
        return;
    };
    // The colored mana, and how often {X} is paid.
    let spells: &[(&str, &'static [ManaType], usize)] = &[
        ("Hydroid Krasis", &[Green, Blue], 1),
        ("Genesis Wave", &[Green, Green, Green], 1),
        ("Walking Ballista", &[], 2),
    ];
    let mut dice = Dice(4);
    let mut castable = 0;
    let mut wrong = Vec::new();
    for (kinds, beside, life, boards) in [
        (COLORS_AND_COLORLESS, FORSAKEN_MONUMENT, ENOUGH_LIFE, 40),
        (LANDS_FOR_LOW_LIFE, NOTHING, 1, 20),
        (LANDS_FOR_LOW_LIFE, NOTHING, 2, 20),
        (COLORS_AND_COLORLESS, FORSAKEN_MONUMENT, 1, 10),
    ] {
        for _ in 0..boards {
            let sources = dice.sources(kinds, 2);
            let names: Vec<_> = beside
                .name
                .into_iter()
                .chain(sources.iter().map(|source| source.name))
                .collect();
            for &(spell, colored, times) in spells {
                let for_x = |x: usize| {
                    let cost = cost(colored, x * times);
                    at_low_life(&sources, &cost, &beside, life)
                };
                let largest = (0..).take_while(|&x| for_x(x) != AtLowLife::Refused).last();
                let mut board = board(db, &names, &[spell]);
                board.runner.state_mut().players[0].life = life as i32;
                let id = board.hand[0];
                if !board.offers_spell(id) {
                    if largest.is_some() {
                        wrong.push((spell, life, names.clone(), largest, None, "refused"));
                    }
                    continue;
                }
                castable += 1;
                let asked = board.cast(id);
                let WaitingFor::ChooseXValue { max, .. } = asked else {
                    panic!("X is announced first: {asked:?}");
                };
                if Some(max as usize) != largest {
                    wrong.push((spell, life, names.clone(), largest, Some(max), "largest X"));
                    continue;
                }
                let after = board
                    .runner
                    .act(GameAction::ChooseX { value: max })
                    .expect("an X on offer");
                let paid = matches!(after.waiting_for, WaitingFor::Priority { .. });
                if paid != (for_x(max as usize) == AtLowLife::Automatic) {
                    wrong.push((spell, life, names.clone(), largest, Some(max), "payment"));
                }
            }
        }
    }
    assert!(castable > 100, "{castable} spells could be cast");
    assert!(
        wrong.is_empty(),
        "the spell, the life, the board, the largest X that can be paid, the one on offer and \
         what is wrong: {wrong:#?}"
    );
}
