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
//! The cards are the real ones from the shared fixture. Every payment here is
//! the automatic one, listed by `legal_actions` and carried out by `apply`.

use std::collections::HashSet;

use engine::ai_support::legal_actions;
use engine::database::card_db::CardDatabase;
use engine::game::casting::{ability_pool_after_auto_tap, can_cast_object_now};
use engine::game::layers::flush_layers;
use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::types::ability::TapStateChange;
use engine::types::actions::GameAction;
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

fn fill(
    db: &CardDatabase,
    mut scenario: GameScenario,
    battlefield: &[&str],
    hand: &[&str],
) -> Board {
    let mut add = |names: &[&str], zone| -> Vec<ObjectId> {
        names
            .iter()
            .map(|name| scenario.add_real_card(P0, name, zone, db))
            .collect()
    };
    let battlefield = add(battlefield, Zone::Battlefield);
    let hand = add(hand, Zone::Hand);
    add(&["Forest", "Forest"], Zone::Library);
    let mut runner = scenario.build();
    flush_layers(runner.state_mut());
    Board {
        runner,
        battlefield,
        hand,
    }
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

/// A mana source of the random boards. Each row is one of its mana abilities:
/// the generic mana it costs (none or one) and the mana it adds.
struct Source {
    name: &'static str,
    abilities: &'static [(usize, &'static [ManaType])],
}

const SOURCES: &[Source] = &[
    Source {
        name: "Plains",
        abilities: &[(0, &[White])],
    },
    Source {
        name: "Forest",
        abilities: &[(0, &[Green])],
    },
    Source {
        name: "Island",
        abilities: &[(0, &[Blue])],
    },
    Source {
        name: "Avacyn's Pilgrim",
        abilities: &[(0, &[White])],
    },
    Source {
        name: "Elvish Mystic",
        abilities: &[(0, &[Green])],
    },
    Source {
        name: "Selesnya Signet",
        abilities: &[(1, &[Green, White])],
    },
    Source {
        name: "Azorius Signet",
        abilities: &[(1, &[White, Blue])],
    },
    Source {
        name: "Simic Signet",
        abilities: &[(1, &[Green, Blue])],
    },
    Source {
        name: "Skycloud Expanse",
        abilities: &[(1, &[White, Blue])],
    },
    Source {
        name: "Sol Ring",
        abilities: &[(0, &[Colorless, Colorless])],
    },
    Source {
        name: "Talisman of Unity",
        abilities: &[(0, &[Colorless]), (0, &[Green]), (0, &[White])],
    },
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

/// Spells for boards of five to eight sources.
const BIG_SPELLS: &[(&str, Cost)] = &[
    ("Serra Angel", cost(&[White, White], 3)),
    ("Craw Wurm", cost(&[Green, Green], 4)),
    ("Air Elemental", cost(&[Blue, Blue], 3)),
    ("Solemn Simulacrum", cost(&[], 4)),
    ("Aesi, Tyrant of Gyre Strait", cost(&[Green, Blue], 4)),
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

/// The truth, found by trying every order of the mana abilities and every way
/// to pay for them: can `cost` be paid from `pool` and the sources that `used`
/// leaves?
fn payable(
    sources: &[&Source],
    cost: &Cost,
    used: u32,
    pool: [usize; 6],
    seen: &mut HashSet<(u32, [usize; 6])>,
) -> bool {
    if !seen.insert((used, pool)) {
        return false;
    }
    let mut rest = pool;
    let colors_paid = cost.colored.iter().all(|&color| {
        let units = &mut rest[slot(color)];
        let paid = *units > 0;
        *units = units.saturating_sub(1);
        paid
    });
    if colors_paid && rest.iter().sum::<usize>() >= cost.generic {
        return true;
    }
    sources.iter().enumerate().any(|(i, source)| {
        used & (1 << i) == 0
            && source.abilities.iter().any(|(generic, added)| {
                let paid_with: Vec<[usize; 6]> = match generic {
                    0 => vec![pool],
                    _ => (0..6)
                        .filter(|&kind| pool[kind] > 0)
                        .map(|kind| {
                            let mut left = pool;
                            left[kind] -= 1;
                            left
                        })
                        .collect(),
                };
                paid_with.into_iter().any(|mut left| {
                    for &kind in *added {
                        left[slot(kind)] += 1;
                    }
                    payable(sources, cost, used | (1 << i), left, seen)
                })
            })
    })
}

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

    /// `smallest` sources or up to three more, one of which costs mana.
    fn sources(&mut self, smallest: usize) -> Vec<&'static Source> {
        loop {
            let sources: Vec<_> = (0..smallest + self.roll(4))
                .map(|_| &SOURCES[self.roll(SOURCES.len())])
                .collect();
            let costs_mana = |source: &&Source| source.abilities.iter().any(|row| row.0 > 0);
            if sources.iter().any(costs_mana) {
                return sources;
            }
        }
    }
}

/// What a refused payment lacked. Automatic payment still falls short of the
/// truth in two ways, and the hand has no part in either.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shortfall {
    /// Every color is there, but so much mana is missing. A payable cost lacks
    /// one: a Signet was paid for with mana that the plan had counted for the
    /// generic part of the cost, and no further source was tapped.
    Mana(usize),
    /// A color is missing. Signets are started in the order in which the plan
    /// names them; {G}{G}{W} from an Island, a Selesnya and a Simic Signet needs
    /// the Simic one first, because only its blue mana can be spared.
    Color,
}

/// Pays `cost` for an ability of `source`: nothing when it is paid, otherwise
/// what the payment lacked.
fn pay_for_ability(state: &GameState, source: ObjectId, cost: &Cost) -> Result<(), Shortfall> {
    let (pool, paid) = ability_pool_after_auto_tap(state, P0, source, Some(1), &cost.mana_cost());
    if paid {
        return Ok(());
    }
    let needed = |color| cost.colored.iter().filter(|&&other| other == color).count();
    if [White, Blue, Green]
        .into_iter()
        .any(|color| pool.count_color(color) < needed(color))
    {
        return Err(Shortfall::Color);
    }
    Err(Shortfall::Mana(
        cost.colored.len() + cost.generic - pool.total(),
    ))
}

/// What automatic payment does with a cost: whether it pays that cost for an
/// ability, and how it pays for the spell that has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Automatic {
    ability: Result<(), Shortfall>,
    spell: SpellPayment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpellPayment {
    Paid,
    /// The player has to finish the payment by hand.
    Window,
    Refused,
}

const PAID: Automatic = Automatic {
    ability: Ok(()),
    spell: SpellPayment::Paid,
};

fn automatic_payment(
    db: &CardDatabase,
    sources: &[&str],
    (spell, cost): &(&str, Cost),
    others: &[&str],
) -> Automatic {
    let mut board = board(
        db,
        &[&["Halo Fountain"][..], sources].concat(),
        &[&[*spell][..], others].concat(),
    );
    let (fountain, spell) = (board.battlefield[0], board.hand[0]);
    let state = board.runner.state();
    let ability = pay_for_ability(state, fountain, cost);
    let spell = if !can_cast_object_now(state, P0, spell) {
        SpellPayment::Refused
    } else {
        match board.cast(spell) {
            WaitingFor::Priority { .. } if board.zone(spell) == Zone::Stack => SpellPayment::Paid,
            WaitingFor::ManaPayment { .. } => SpellPayment::Window,
            other => panic!("a cast from {sources:?} stopped at {other:?}"),
        }
    };
    Automatic { ability, spell }
}

/// Random boards, each compared with the truth of [`payable`]: once with the
/// spell alone in hand, once with a card of every color beside it. The spells
/// ask for two colored mana at most, and only costs with generic mana are
/// refused, `short_of_generic` of them on these boards.
#[test]
fn automatic_payment_agrees_with_trying_every_order_on_random_boards() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let mut dice = Dice(1);
    for (smallest, spells, boards, short_of_generic) in
        [(2, SMALL_SPELLS, 60, 0), (5, BIG_SPELLS, 40, 11)]
    {
        let (mut payable_costs, mut unpayable_costs) = (0, 0);
        let (mut refused_for_the_hand, mut refused) = (Vec::new(), Vec::new());
        for _ in 0..boards {
            let sources = dice.sources(smallest);
            let names: Vec<_> = sources.iter().map(|source| source.name).collect();
            for spell in spells {
                let [alone, beside_others] = [&[][..], HAND_OF_EVERY_COLOR]
                    .map(|others| automatic_payment(db, &names, spell, others));
                if !payable(&sources, &spell.1, 0, [0; 6], &mut HashSet::new()) {
                    unpayable_costs += 1;
                    for payment in [alone, beside_others] {
                        assert!(
                            payment.ability.is_err() && payment.spell == SpellPayment::Refused,
                            "{} can't be paid from {names:?}",
                            spell.0
                        );
                    }
                    continue;
                }
                payable_costs += 1;
                if alone != PAID {
                    refused.push((spell.0, names.clone(), alone));
                } else if beside_others != PAID {
                    refused_for_the_hand.push((spell.0, names.clone(), beside_others));
                }
            }
        }
        assert!(
            payable_costs > 50 && unpayable_costs > 10,
            "the boards show both answers: {payable_costs} payable, {unpayable_costs} not"
        );
        assert!(
            refused_for_the_hand.is_empty(),
            "of {payable_costs} payable costs, refused only because of the hand: \
             {refused_for_the_hand:#?}"
        );
        assert!(
            refused.len() <= short_of_generic
                && refused
                    .iter()
                    .all(|(.., payment)| payment.ability == Err(Shortfall::Mana(1))),
            "of {payable_costs} payable costs, {} refused: {refused:#?}",
            refused.len()
        );
    }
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
    let (mut payable_costs, mut unpayable_costs) = (0, 0);
    let (mut hand_decides, mut refused) = (Vec::new(), Vec::new());
    for _ in 0..80 {
        let sources = dice.sources(3);
        let names: Vec<_> = sources.iter().map(|source| source.name).collect();
        let battlefield = [&["Halo Fountain"][..], &names].concat();
        let boards = ONE_CARD_OR_ALL.map(|hand| board(db, &battlefield, hand));
        for cost in ABILITY_COSTS {
            let payments = boards
                .each_ref()
                .map(|board| pay_for_ability(board.runner.state(), board.battlefield[0], cost));
            let label = || format!("{:?} and {}", cost.colored, cost.generic);
            if !payable(&sources, cost, 0, [0; 6], &mut HashSet::new()) {
                unpayable_costs += 1;
                assert!(
                    payments.iter().all(Result::is_err),
                    "{} can't be paid from {names:?}: {payments:?}",
                    label()
                );
                continue;
            }
            payable_costs += 1;
            if payments.iter().any(|payment| *payment != payments[0]) {
                hand_decides.push((label(), names.clone(), payments));
            } else if let Err(shortfall) = payments[0] {
                refused.push((label(), names.clone(), shortfall));
            }
        }
    }
    assert!(
        payable_costs > 200 && unpayable_costs > 100,
        "the boards show both answers: {payable_costs} payable, {unpayable_costs} not"
    );
    assert!(
        hand_decides.is_empty(),
        "of {payable_costs} payable costs, {} where the hand decides, in the order \
         {ONE_CARD_OR_ALL:?}: {hand_decides:#?}",
        hand_decides.len()
    );
    // How many of these boards fall short, and how.
    let (one_mana, a_color) = (24, 1);
    let refused_for = |wanted| refused.iter().filter(|refusal| refusal.2 == wanted).count();
    let (short_of_one_mana, short_of_a_color) = (
        refused_for(Shortfall::Mana(1)),
        refused_for(Shortfall::Color),
    );
    assert!(
        short_of_one_mana <= one_mana
            && short_of_a_color <= a_color
            && short_of_one_mana + short_of_a_color == refused.len(),
        "of {payable_costs} payable costs, {short_of_one_mana} one mana short and \
         {short_of_a_color} short of a color: {refused:#?}"
    );
}
