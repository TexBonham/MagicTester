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
use engine::game::casting::{can_cast_object_now, can_pay_ability_mana_cost_after_auto_tap};
use engine::game::layers::flush_layers;
use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::types::ability::TapStateChange;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, PayCostKind, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaType::{self, Blue, Colorless, Green, White};
use engine::types::mana::ManaUnit;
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

/// P0's main phase with the named cards on the battlefield and in hand.
struct Board {
    runner: GameRunner,
    battlefield: Vec<ObjectId>,
    hand: Vec<ObjectId>,
}

fn board(db: &CardDatabase, battlefield: &[&str], hand: &[&str]) -> Board {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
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

/// A cost of the random boards: the spell that has it, its colored mana and
/// its generic mana.
struct Cost {
    spell: &'static str,
    colored: &'static [ManaType],
    generic: usize,
}

const fn cost(spell: &'static str, colored: &'static [ManaType], generic: usize) -> Cost {
    Cost {
        spell,
        colored,
        generic,
    }
}

/// For boards of two to five sources.
const SMALL_COSTS: &[Cost] = &[
    cost("White Knight", &[White, White], 0),
    cost("Growth Spiral", &[Green, Blue], 0),
    cost("Raise the Alarm", &[White], 1),
    cost("Grizzly Bears", &[Green], 1),
    cost("Glorious Anthem", &[White, White], 1),
];

/// For boards of five to eight sources.
const BIG_COSTS: &[Cost] = &[
    cost("Serra Angel", &[White, White], 3),
    cost("Craw Wurm", &[Green, Green], 4),
    cost("Air Elemental", &[Blue, Blue], 3),
    cost("Solemn Simulacrum", &[], 4),
    cost("Aesi, Tyrant of Gyre Strait", &[Green, Blue], 4),
];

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

/// What automatic payment does with a cost: whether it pays that cost for an
/// ability, and how it pays for the spell that has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Automatic {
    ability: bool,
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
    ability: true,
    spell: SpellPayment::Paid,
};
const REFUSED: Automatic = Automatic {
    ability: false,
    spell: SpellPayment::Refused,
};

fn automatic_payment(
    db: &CardDatabase,
    sources: &[&str],
    spell: &str,
    others: &[&str],
) -> Automatic {
    let mut board = board(
        db,
        &[&["Halo Fountain"][..], sources].concat(),
        &[&[spell][..], others].concat(),
    );
    let (fountain, spell) = (board.battlefield[0], board.hand[0]);
    let state = board.runner.state();
    let ability = can_pay_ability_mana_cost_after_auto_tap(
        state,
        P0,
        fountain,
        Some(1),
        &state.objects[&spell].mana_cost,
    );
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

/// Random boards from a fixed seed, each compared with the truth of
/// [`payable`]: once with the spell alone in hand, once with a card of every
/// color beside it.
///
/// Automatic payment still falls short of the truth in one way, whatever the
/// hand holds: a Signet is paid for with mana that the plan had counted for the
/// generic part of the cost, and no further source is tapped, so one mana is
/// missing. Only costs with generic mana may be refused for that, and only as
/// often as `short_of_generic` says.
#[test]
fn automatic_payment_agrees_with_trying_every_order_on_random_boards() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let mut seed: u64 = 1;
    let mut roll = |sides: usize| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 33) as usize) % sides
    };
    for (smallest, costs, boards, short_of_generic) in
        [(2, SMALL_COSTS, 60, 0), (5, BIG_COSTS, 40, 11)]
    {
        let (mut payable_costs, mut unpayable_costs) = (0, 0);
        let (mut refused_for_the_hand, mut refused) = (Vec::new(), Vec::new());
        let mut played = 0;
        while played < boards {
            let sources: Vec<&Source> = (0..smallest + roll(4))
                .map(|_| &SOURCES[roll(SOURCES.len())])
                .collect();
            let costs_mana = |source: &&Source| source.abilities.iter().any(|row| row.0 > 0);
            if !sources.iter().any(costs_mana) {
                continue;
            }
            played += 1;
            let names: Vec<_> = sources.iter().map(|source| source.name).collect();
            for cost in costs {
                let [alone, beside_others] = [&[][..], HAND_OF_EVERY_COLOR]
                    .map(|others| automatic_payment(db, &names, cost.spell, others));
                if !payable(&sources, cost, 0, [0; 6], &mut HashSet::new()) {
                    unpayable_costs += 1;
                    assert_eq!(
                        [alone, beside_others],
                        [REFUSED; 2],
                        "{} can't be paid from {names:?}",
                        cost.spell
                    );
                    continue;
                }
                payable_costs += 1;
                if alone != PAID {
                    refused.push((cost.generic, cost.spell, names.clone(), alone));
                } else if beside_others != PAID {
                    refused_for_the_hand.push((cost.spell, names.clone(), beside_others));
                }
            }
        }
        assert!(
            payable_costs > 50 && unpayable_costs > 10,
            "the boards show both answers: {payable_costs} payable, {unpayable_costs} not"
        );
        assert!(
            refused_for_the_hand.is_empty() && refused.iter().all(|&(generic, ..)| generic > 0),
            "of {payable_costs} payable costs, refused only because of the hand: \
             {refused_for_the_hand:#?}\nrefused with an empty hand too: {refused:#?}"
        );
        assert!(
            refused.len() <= short_of_generic,
            "of {payable_costs} payable costs, {} refused: {refused:#?}",
            refused.len()
        );
    }
}
