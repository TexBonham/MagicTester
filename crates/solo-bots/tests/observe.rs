//! What is recorded of a game: turns, damage, the fate of each card and the card that
//! decided it.
//!
//! Whole games of the bot where the numbers follow from the deck, and otherwise a turn
//! driven by hand, watched by the same observer.

// As in phase-ai: the proof that a `GameState` is `Send` exceeds the default of 128.
#![recursion_limit = "512"]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::AtomicBool;
use std::sync::OnceLock;

use common::{deck, lands, settings, Cards};
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::game::zones::move_to_zone;
use engine::types::ability::{EffectKind, TargetRef};
use engine::types::actions::GameAction;
use engine::types::events::{GameEvent, LossReason};
use engine::types::game_state::{CastPaymentMode, GameState, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::replay::RecordedActionKind;
use engine::types::zones::Zone;
use phase_ai::answers::{answer_targets, AnswerTargets};
use phase_ai::auto_play::AiActionResult;
use solo_bots::observe::GameObserver;
use solo_bots::play::ACTION_CAP;
use solo_bots::report::{
    CardFate, CardKind, Ending, Fate, GameRecord, LandDrop, RunSettings, StuckReason, TurnRecord,
    TURN_LIMIT,
};

const CARDS: [&str; 83] = [
    "Plains",
    "Island",
    "Branchloft Pathway",
    "Boulderloft Pathway",
    "Savannah Lions",
    "Grizzly Bears",
    "Raise the Alarm",
    "Counterspell",
    "Swords to Plowshares",
    "Day of Judgment",
    "Pacifism",
    "Cloudshift",
    "Lightning Bolt",
    "Cryptic Command",
    "Maze's End",
    "Sol Ring",
    "Azorius Guildgate",
    "Boros Guildgate",
    "Selesnya Guildgate",
    "Colossal Dreadmaw",
    "Toxic Deluge",
    "Farewell",
    "Languish",
    "Black Sun's Zenith",
    "Evacuation",
    "Decree of Pain",
    "Diabolic Edict",
    "Soul Shatter",
    "Barter in Blood",
    "Sheoldred's Edict",
    "Act of Treason",
    "Blatant Thievery",
    "Control Magic",
    "Mind Control",
    "Sleep",
    "Song of the Dryads",
    "Imprisoned in the Moon",
    "Darksteel Mutation",
    "Banishing Light",
    "Oblivion Ring",
    "Grasp of Fate",
    "Detention Sphere",
    "Stone Rain",
    "Armageddon",
    "Fireball",
    "Animate Dead",
    "Dance of the Dead",
    "Reanimate",
    "Noxious Revival",
    "Living Death",
    "Ephemerate",
    "Eerie Interlude",
    "Rancor",
    "Wild Growth",
    "Ravenous Chupacabra",
    "Fleshbag Marauder",
    "Martial Coup",
    "Mirrodin Besieged",
    "Divination",
    "Beast Within",
    "Generous Gift",
    "Vindicate",
    "Oblation",
    "Chaos Warp",
    "Commit",
    "Karn Liberated",
    "Walking Ballista",
    "Exsanguinate",
    "Shatterskull Smashing",
    "Shatterskull, the Hammer Pass",
    "Faithless Looting",
    "Mirari's Wake",
    "Mana Reflection",
    "Phyrexian Altar",
    "Flame Sweep",
    "Threaten",
    "Cartouche of Strength",
    "Slip Out the Back",
    "Glimpse of Tomorrow",
    "Power Sink",
    "Blot Out the Sky",
    "Azorius Signet",
    "Bone Miser",
];

fn cards() -> &'static Cards {
    static TABLE: OnceLock<Cards> = OnceLock::new();
    TABLE.get_or_init(|| Cards::named(&CARDS))
}

/// The record of a whole game, and each state it went through.
fn play(settings: &RunSettings, number: u32) -> (GameRecord, Vec<GameState>) {
    let mut states = Vec::new();
    let record = cards()
        .table
        .play_observed(
            settings,
            number,
            ACTION_CAP,
            &AtomicBool::new(false),
            &mut |done| states.push(done.state.clone()),
        )
        .expect("nobody cancels it");
    (record, states)
}

fn fates<'a>(record: &'a GameRecord, card: &str) -> Vec<&'a CardFate> {
    record
        .cards
        .iter()
        .filter(|fate| fate.card == card)
        .collect()
}

/// A turn of P0 driven by hand, from the first main phase on.
struct Turn {
    runner: GameRunner,
    observer: GameObserver,
}

impl Turn {
    /// P0 has the given basic lands and cards; both players have cards to draw.
    fn with(
        lands: &[ManaColor],
        hand: &[&str],
        battlefield: &[(PlayerId, &str)],
    ) -> (Self, Vec<ObjectId>) {
        let database = &cards().database;
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        for player in [P0, P1] {
            scenario.with_library_top(player, &["A card"; 5]);
        }
        for &color in lands {
            scenario.add_basic_land(P0, color);
        }
        for &(player, name) in battlefield {
            scenario.add_real_card(player, name, Zone::Battlefield, database);
        }
        let hand = hand
            .iter()
            .map(|name| scenario.add_real_card(P0, name, Zone::Hand, database))
            .collect();
        (Self::of(scenario), hand)
    }

    fn of(scenario: GameScenario) -> Self {
        let mut runner = scenario.build();
        let state = runner.state_mut();
        state.players[0].turns_taken = 1;
        // Some lands were set up tapped, as they would enter.
        for (_, object) in state.objects.iter_mut() {
            object.tapped = false;
        }
        let observer = GameObserver::new(runner.state());
        Self { runner, observer }
    }

    fn act(&mut self, action: GameAction) {
        let actor = self.runner.state().waiting_for.acting_player();
        let result = self.runner.act(action.clone()).expect("a legal action");
        self.note(actor.expect("someone acts"), action, result.events);
    }

    /// The events as if `action` had caused them.
    fn note(&mut self, actor: PlayerId, action: GameAction, events: Vec<GameEvent>) {
        self.observer.note(AiActionResult {
            actor,
            action,
            kind: RecordedActionKind::Submitted,
            state: self.runner.state().clone(),
            events,
            log_entries: Vec::new(),
        });
    }

    /// Does nothing more until `done`.
    fn idle_until(&mut self, done: impl Fn(&GameState) -> bool) {
        for _ in 0..60 {
            if done(self.runner.state()) {
                return;
            }
            let idle = match &self.runner.state().waiting_for {
                WaitingFor::Priority { .. } => GameAction::PassPriority,
                WaitingFor::DeclareAttackers { .. } => GameAction::DeclareAttackers {
                    attacks: Vec::new(),
                    bands: Vec::new(),
                },
                WaitingFor::DeclareBlockers { .. } => GameAction::DeclareBlockers {
                    assignments: Vec::new(),
                },
                waiting => panic!("nothing to choose here: {waiting:?}"),
            };
            self.act(idle);
        }
        panic!("it never comes to that");
    }

    fn next_own_turn(&mut self) {
        self.idle_until(|state| state.active_player == P1);
        self.idle_until(|state| state.active_player == P0 && state.phase == Phase::PreCombatMain);
    }

    fn play_land(&mut self, land: ObjectId) {
        let card_id = self.runner.state().objects[&land].card_id;
        self.act(GameAction::PlayLand {
            object_id: land,
            card_id,
        });
    }

    /// Casts a spell without targets and lets it resolve.
    fn cast(&mut self, spell: ObjectId) {
        let card_id = self.runner.state().objects[&spell].card_id;
        self.act(GameAction::CastSpell {
            object_id: spell,
            card_id,
            targets: Vec::new(),
            payment_mode: CastPaymentMode::Auto,
        });
        self.resolve();
    }

    fn cast_at(&mut self, spell: ObjectId, target: TargetRef) {
        let card_id = self.runner.state().objects[&spell].card_id;
        self.act(GameAction::CastSpell {
            object_id: spell,
            card_id,
            targets: Vec::new(),
            payment_mode: CastPaymentMode::Auto,
        });
        self.act(GameAction::ChooseTarget {
            target: Some(target),
        });
        self.resolve();
    }

    /// Both players pass until the stack is empty or someone has to choose.
    fn resolve(&mut self) {
        for _ in 0..4 {
            let state = self.runner.state();
            if state.stack.is_empty() || !matches!(state.waiting_for, WaitingFor::Priority { .. }) {
                return;
            }
            self.act(GameAction::PassPriority);
        }
        panic!("the spell never resolves");
    }

    /// The record if the game ended in the opponent's next turn.
    fn over(mut self) -> GameRecord {
        self.idle_until(|state| state.active_player == P1);
        self.observer.finish(1, Ending::TurnLimit)
    }
}

/// Why `card` stayed in P0's hand for one turn.
fn why_kept(lands: &[ManaColor], card: &str, battlefield: &[(PlayerId, &str)]) -> StuckReason {
    let (turn, _) = Turn::with(lands, &[card], battlefield);
    let record = turn.over();
    match record.cards.as_slice() {
        [CardFate {
            fate: Fate::Stuck { why, turns: 1 },
            seen_on: 0,
            ..
        }] => *why,
        cards => panic!("{card} stays in hand for one turn: {cards:?}"),
    }
}

#[test]
fn the_opening_hand_counts_as_seen() {
    let keeps = settings(deck(&[(26, "Plains"), (34, "Savannah Lions")]), [lands(99)]);
    let (record, _) = play(&keeps, 3);
    let opening = record.cards.iter().filter(|card| card.seen_on == 0).count();
    assert_eq!(opening, 7);

    // A hand of lands only goes back, as often as the bot likes.
    let mulligans = settings(lands(60), [lands(60)]);
    let (record, states) = play(&mulligans, 1);
    let first_hand = states
        .iter()
        .find(|state| state.phase != Phase::Untap)
        .map(|state| {
            state.players[0]
                .hand
                .iter()
                .copied()
                .collect::<BTreeSet<_>>()
        })
        .expect("the game begins");
    let ever: BTreeSet<ObjectId> = states
        .iter()
        .filter(|state| state.turn_number > 1 || state.phase != Phase::Untap)
        .flat_map(|state| state.players[0].hand.iter().copied())
        .collect();
    assert_eq!(record.cards.len(), ever.len(), "one entry for each copy");
    let drawn = first_hand.len() - record.cards.iter().filter(|card| card.seen_on == 0).count();
    // Whoever begins a game of two doesn't draw in the first turn.
    assert_eq!(drawn, 0);
    assert!(
        first_hand.len() < 7,
        "the bot takes a mulligan: {first_hand:?}"
    );
}

/// The lions need white mana, which is on the back of the card.
#[test]
fn a_two_faced_card_is_one_card() {
    let settings = settings(
        deck(&[(26, "Branchloft Pathway"), (34, "Savannah Lions")]),
        [lands(99)],
    );
    let (record, states) = play(&settings, 1);
    let end = states.last().expect("a game");
    assert!(
        end.battlefield
            .iter()
            .any(|id| end.objects[id].name == "Boulderloft Pathway"),
        "the bot turns one over"
    );
    assert!(fates(&record, "Boulderloft Pathway").is_empty());
    let pathways = fates(&record, "Branchloft Pathway");
    assert!(pathways.iter().all(|card| card.kind == CardKind::Land));
    assert!(pathways
        .iter()
        .any(|card| matches!(card.fate, Fate::Played { .. })));
}

#[test]
fn a_counterspell_without_a_spell_to_answer() {
    let islands = [ManaColor::Blue; 2];
    let white = [ManaColor::White; 4];
    let mine = [(P0, "Grizzly Bears")];
    for (lands, card, battlefield) in [
        (&islands[..], "Counterspell", &[][..]),
        // Without the mana for it, too: it had nothing to do in either case.
        (&[], "Counterspell", &[]),
        (&white, "Swords to Plowshares", &[]),
        (&white, "Swords to Plowshares", &mine),
        (&white, "Day of Judgment", &mine),
        (&white, "Pacifism", &mine),
    ] {
        assert_eq!(
            why_kept(lands, card, battlefield),
            StuckReason::NothingToAnswer,
            "{card} with {battlefield:?}"
        );
    }
}

/// By what a card does, with the opponent's board as in a run without events (lands only)
/// and with something of each kind on it. The player has a creature and an artifact.
#[test]
fn what_counts_as_an_answer() {
    use AnswerTargets::{Missing, NotAnAnswer, Present};
    let lands = [(P1, "Plains"), (P1, "Island")];
    let full = [
        (P1, "Plains"),
        (P1, "Grizzly Bears"),
        (P1, "Sol Ring"),
        (P1, "Rancor"),
        (P1, "Karn Liberated"),
    ];
    let mine = [(P0, "Grizzly Bears"), (P0, "Sol Ring")];
    let classes: [(&str, [AnswerTargets; 2], &[&str]); 18] = [
        (
            "one permanent, also where a land would do",
            [Missing, Present],
            &[
                "Swords to Plowshares",
                "Beast Within",
                "Generous Gift",
                "Vindicate",
            ],
        ),
        (
            "back into the library",
            [Missing, Present],
            &["Oblation", "Chaos Warp", "Commit"],
        ),
        (
            "all of a kind destroyed, exiled or returned",
            [Missing, Present],
            &[
                "Day of Judgment",
                "Farewell",
                "Evacuation",
                "Decree of Pain",
                "Flame Sweep",
            ],
        ),
        (
            "all creatures shrunk",
            [Missing, Present],
            &["Toxic Deluge", "Languish", "Black Sun's Zenith"],
        ),
        (
            "a sacrifice by others",
            [Missing, Present],
            &[
                "Diabolic Edict",
                "Soul Shatter",
                "Barter in Blood",
                "Sheoldred's Edict",
            ],
        ),
        (
            "control of what others have",
            [Missing, Present],
            &[
                "Act of Treason",
                "Threaten",
                "Blatant Thievery",
                "Control Magic",
                "Mind Control",
            ],
        ),
        ("all of one player tapped", [Missing, Present], &["Sleep"]),
        (
            "an Aura that puts something out of use",
            [Missing, Present],
            &[
                "Pacifism",
                "Song of the Dryads",
                "Imprisoned in the Moon",
                "Darksteel Mutation",
            ],
        ),
        (
            "an enchantment that is only there for what it exiles",
            [Missing, Present],
            &[
                "Banishing Light",
                "Oblivion Ring",
                "Grasp of Fate",
                "Detention Sphere",
            ],
        ),
        (
            "lands only",
            [Present, Present],
            &["Stone Rain", "Armageddon"],
        ),
        (
            "the opponent's face will do",
            [Present, Present],
            &["Lightning Bolt", "Fireball"],
        ),
        (
            "a card back from a graveyard",
            [NotAnAnswer, NotAnAnswer],
            &[
                "Animate Dead",
                "Dance of the Dead",
                "Reanimate",
                "Noxious Revival",
                "Living Death",
            ],
        ),
        (
            "exiled to come back",
            [NotAnAnswer, NotAnAnswer],
            &["Cloudshift", "Ephemerate", "Eerie Interlude"],
        ),
        (
            "an Aura for the player's own",
            [NotAnAnswer, NotAnAnswer],
            &["Rancor", "Wild Growth", "Cartouche of Strength"],
        ),
        (
            "a trick for what the player has",
            [NotAnAnswer, NotAnAnswer],
            &["Slip Out the Back", "Glimpse of Tomorrow"],
        ),
        (
            "a spell to counter, which nobody casts here",
            [Missing, Missing],
            &["Counterspell", "Power Sink"],
        ),
        (
            "a creature that also stays to fight",
            [NotAnAnswer, NotAnAnswer],
            &["Ravenous Chupacabra", "Fleshbag Marauder"],
        ),
        (
            "something else as well",
            [NotAnAnswer, NotAnAnswer],
            &[
                "Cryptic Command",
                "Martial Coup",
                "Blot Out the Sky",
                "Mirrodin Besieged",
                "Divination",
            ],
        ),
    ];
    for (class, expected, names) in classes {
        for name in names {
            let found = [&lands[..], &full].map(|theirs| {
                let (turn, hand) = Turn::with(&[], &[name], &[theirs, &mine].concat());
                answer_targets(turn.runner.state(), P0, hand[0])
            });
            assert_eq!(found, expected, "{class}: {name}");
        }
    }
}

/// The bot against someone who only plays lands, over a whole game.
#[test]
fn answers_wait_for_something_to_answer() {
    let settings = settings(
        deck(&[
            (16, "Plains"),
            (14, "Island"),
            (10, "Counterspell"),
            (10, "Swords to Plowshares"),
            (10, "Savannah Lions"),
        ]),
        [lands(99)],
    );
    let (record, _) = play(&settings, 2);
    let mut stuck = 0;
    for name in ["Counterspell", "Swords to Plowshares"] {
        for card in fates(&record, name) {
            assert_eq!(card.kind, CardKind::Spell);
            match card.fate {
                Fate::Stuck { why, .. } => {
                    assert_eq!(why, StuckReason::NothingToAnswer, "{card:?}");
                    stuck += 1;
                }
                Fate::Other => {}
                Fate::Played { .. } => panic!("there is nothing to answer: {card:?}"),
            }
        }
    }
    assert!(stuck >= 2, "{record:?}");
}

#[test]
fn a_spell_that_was_never_affordable() {
    let green = [ManaColor::Green; 5];
    let white = [ManaColor::White; 8];
    for (lands, card) in [
        (&green[..1], "Grizzly Bears"),
        (&green[..], "Colossal Dreadmaw"),
        // Enough mana, but none of it green.
        (&white[..], "Colossal Dreadmaw"),
        // Only for an X of 0.
        (&[], "Walking Ballista"),
        (&[ManaColor::Black; 2], "Exsanguinate"),
    ] {
        assert_eq!(
            why_kept(lands, card, &[]),
            StuckReason::TooExpensive,
            "{card}"
        );
    }
}

#[test]
fn a_castable_card_the_bot_kept() {
    use ManaColor::{Black, Blue, Green, Red, White};
    let theirs = [(P1, "Grizzly Bears")];
    let mine = [(P0, "Grizzly Bears")];
    for (lands, card, battlefield) in [
        (&[Green, Green][..], "Grizzly Bears", &[][..]),
        // The opponent is a target for this one.
        (&[Red], "Lightning Bolt", &[]),
        (&[White], "Swords to Plowshares", &theirs),
        (&[White; 4], "Day of Judgment", &theirs),
        (&[White; 2], "Pacifism", &theirs),
        // It is meant for the player's own creature.
        (&[White], "Cloudshift", &mine),
        // One of its modes draws a card.
        (&[Blue; 4], "Cryptic Command", &[]),
        // An X of 1.
        (&[Green; 2], "Walking Ballista", &[]),
        (&[Black; 3], "Exsanguinate", &[]),
        // A spell without a use, and still a land for the turn.
        (&[], "Shatterskull Smashing", &[]),
    ] {
        assert_eq!(
            why_kept(lands, card, battlefield),
            StuckReason::HeldByBot,
            "{card} with {battlefield:?}"
        );
    }
}

/// Two things decide: whether the mana for it was ever there in the turn, and whether it
/// was still there at the end.
#[test]
fn the_mana_went_to_another_card() {
    use ManaColor::{Green, Red};
    // One of two bears is cast, and the mana is gone.
    let (mut turn, hand) = Turn::with(&[Green; 2], &["Grizzly Bears", "Grizzly Bears"], &[]);
    turn.cast(hand[0]);
    let record = turn.over();
    let stuck = |why| Fate::Stuck { why, turns: 1 };
    let bears = fates(&record, "Grizzly Bears");
    assert_eq!(bears[0].fate, Fate::Played { turn: 1 });
    assert_eq!(bears[1].fate, stuck(StuckReason::ManaWentElsewhere));

    // Neither at the start nor at the end, but in between, with the mana of the ring.
    let (mut turn, hand) = Turn::with(
        &[Green],
        &["Sol Ring", "Azorius Signet", "Azorius Signet"],
        &[],
    );
    turn.cast(hand[0]);
    turn.cast(hand[1]);
    let record = turn.over();
    let signets = fates(&record, "Azorius Signet");
    assert_eq!(signets[0].fate, Fate::Played { turn: 1 });
    assert_eq!(signets[1].fate, stuck(StuckReason::ManaWentElsewhere));

    // The land comes after the spell: there was never enough for the bears.
    let (mut turn, hand) = Turn::with(
        &[Red],
        &[
            "Lightning Bolt",
            "Plains",
            "Grizzly Bears",
            "Raise the Alarm",
        ],
        &[],
    );
    turn.cast_at(hand[0], TargetRef::Player(P1));
    turn.play_land(hand[1]);
    let record = turn.over();
    for never in ["Grizzly Bears", "Raise the Alarm"] {
        let [card] = fates(&record, never)[..] else {
            panic!("one copy of {never}");
        };
        assert_eq!(card.fate, stuck(StuckReason::TooExpensive), "{never}");
    }

    // With a land that comes late, and mana that was enough before it.
    let (mut turn, hand) = Turn::with(
        &[Red, Green],
        &["Lightning Bolt", "Plains", "Grizzly Bears"],
        &[],
    );
    turn.cast_at(hand[0], TargetRef::Player(P1));
    turn.play_land(hand[1]);
    // The land has made up for the bolt.
    let record = turn.over();
    assert_eq!(
        fates(&record, "Grizzly Bears")[0].fate,
        stuck(StuckReason::HeldByBot)
    );
}

/// Eight cards at the end of the turn, and one has to go.
#[test]
fn a_card_thrown_away_because_the_hand_was_too_full() {
    let throw = |turn: &mut Turn, card: ObjectId| {
        turn.idle_until(|state| matches!(state.waiting_for, WaitingFor::DiscardToHandSize { .. }));
        turn.act(GameAction::SelectCards { cards: vec![card] });
    };
    let (mut turn, hand) = Turn::with(&[ManaColor::Green], &["Colossal Dreadmaw"; 8], &[]);
    throw(&mut turn, hand[2]);
    let record = turn.over();
    let expected = Fate::Stuck {
        why: StuckReason::TooExpensive,
        turns: 1,
    };
    assert_eq!(record.cards.len(), 8);
    assert!(record.cards.iter().all(|card| card.fate == expected));

    // A turn later, or the card that was drawn in that turn.
    let (mut turn, hand) = Turn::with(&[], &["Colossal Dreadmaw"; 7], &[]);
    turn.next_own_turn();
    throw(&mut turn, hand[0]);
    let record = turn.over();
    let expected = Fate::Stuck {
        why: StuckReason::TooExpensive,
        turns: 2,
    };
    let kept = fates(&record, "Colossal Dreadmaw");
    assert_eq!(kept.len(), 7);
    assert!(kept.iter().all(|card| card.fate == expected));
    let (mut turn, _) = Turn::with(&[], &["Colossal Dreadmaw"; 7], &[]);
    turn.next_own_turn();
    let drawn = *turn.runner.state().players[0]
        .hand
        .last()
        .expect("a full hand");
    throw(&mut turn, drawn);
    let record = turn.over();
    let drawn = &fates(&record, "A card")[0].fate;
    assert!(matches!(drawn, Fate::Stuck { turns: 1, .. }), "{drawn:?}");

    // A land that nobody played is a land kept, also if it is the one to go.
    let mut hand_of_eight = ["Colossal Dreadmaw"; 8];
    hand_of_eight[0] = "Plains";
    let (mut turn, hand) = Turn::with(&[], &hand_of_eight, &[]);
    throw(&mut turn, hand[0]);
    assert_eq!(turn.over().turns[0].land, LandDrop::LandKept);

    // Thrown away to be brought back from there.
    let (mut turn, hand) = Turn::with(&[], &["Colossal Dreadmaw"; 8], &[]);
    throw(&mut turn, hand[0]);
    let mut events = Vec::new();
    move_to_zone(
        turn.runner.state_mut(),
        hand[0],
        Zone::Battlefield,
        &mut events,
    );
    turn.note(P0, GameAction::PassPriority, events);
    let others = fates(&turn.over(), "Colossal Dreadmaw")
        .iter()
        .filter(|card| card.fate == Fate::Other)
        .count();
    assert_eq!(others, 1);

    // Something happens when a card is discarded, so the turn isn't over with it.
    let (mut turn, hand) = Turn::with(
        &[ManaColor::Green],
        &["Colossal Dreadmaw"; 8],
        &[(P0, "Bone Miser")],
    );
    throw(&mut turn, hand[0]);
    assert_eq!(turn.runner.state().active_player, P0);
    let record = turn.over();
    let expected = Fate::Stuck {
        why: StuckReason::TooExpensive,
        turns: 1,
    };
    assert!(record.cards.iter().all(|card| card.fate == expected));

    // Discarded for an effect, it did something.
    let (mut turn, hand) = Turn::with(
        &[ManaColor::Red],
        &["Faithless Looting", "Colossal Dreadmaw", "Savannah Lions"],
        &[],
    );
    turn.cast(hand[0]);
    let looted = hand[1..].to_vec();
    turn.act(GameAction::SelectCards { cards: looted });
    let record = turn.over();
    for name in ["Colossal Dreadmaw", "Savannah Lions"] {
        assert_eq!(fates(&record, name)[0].fate, Fate::Other, "{name}");
    }
}

/// The reason that held for most turns, and the later one of two that held for as many.
#[test]
fn a_card_with_several_reasons() {
    for (land_in, why) in [(2, StuckReason::HeldByBot), (3, StuckReason::TooExpensive)] {
        let (mut turn, hand) = Turn::with(&[], &["Savannah Lions", "Plains"], &[]);
        for _ in 1..land_in {
            turn.next_own_turn();
        }
        turn.play_land(hand[1]);
        let record = turn.over();
        assert_eq!(
            fates(&record, "Savannah Lions")[0].fate,
            Fate::Stuck {
                why,
                turns: land_in
            },
            "the land comes in turn {land_in}"
        );
    }
}

#[test]
fn a_card_that_comes_back_was_played() {
    let (mut turn, hand) = Turn::with(&[ManaColor::Green; 2], &["Grizzly Bears"], &[]);
    turn.cast(hand[0]);
    let mut events = Vec::new();
    move_to_zone(turn.runner.state_mut(), hand[0], Zone::Hand, &mut events);
    turn.note(P0, GameAction::PassPriority, events);
    let record = turn.over();
    assert_eq!(record.cards.len(), 1, "one copy: {record:?}");
    assert_eq!(record.cards[0].fate, Fate::Played { turn: 1 });
}

#[test]
fn a_card_that_lacks_something_else() {
    // No creature to save.
    assert_eq!(
        why_kept(&[ManaColor::White], "Cloudshift", &[]),
        StuckReason::NotPlayable
    );

    let (mut turn, hand) = Turn::with(&[], &["Plains", "Island"], &[]);
    let card_id = turn.runner.state().objects[&hand[0]].card_id;
    turn.act(GameAction::PlayLand {
        object_id: hand[0],
        card_id,
    });
    let record = turn.over();
    assert_eq!(fates(&record, "Plains")[0].fate, Fate::Played { turn: 1 });
    assert_eq!(
        fates(&record, "Island")[0].fate,
        Fate::Stuck {
            why: StuckReason::NotPlayable,
            turns: 1
        },
        "a second land in the turn is not too expensive"
    );
}

#[test]
fn a_card_drawn_in_the_last_turn_is_not_stuck() {
    let (mut turn, _) = Turn::with(&[ManaColor::Green], &["Grizzly Bears"], &[]);
    turn.idle_until(|state| state.active_player == P1);
    turn.idle_until(|state| state.active_player == P0 && state.phase == Phase::PostCombatMain);
    let record = turn.over();
    assert_eq!(record.own_turns, 2);
    assert_eq!(
        fates(&record, "Grizzly Bears")[0].fate,
        Fate::Stuck {
            why: StuckReason::TooExpensive,
            turns: 2
        }
    );
    let [drawn] = fates(&record, "A card")[..] else {
        panic!("one card is drawn in the second turn: {record:?}");
    };
    assert_eq!((drawn.seen_on, &drawn.fate), (2, &Fate::Other));
}

/// Its last turn is over with the action that begins one more, which is no longer
/// looked at. That can be the very next turn, if it has an extra one.
#[test]
fn the_last_turn_counts_when_the_limit_ends_the_game() {
    let (turn, _) = Turn::with(&[ManaColor::Green], &["Grizzly Bears"], &[]);
    let record = turn.observer.finish(1, Ending::TurnLimit);
    assert_eq!(record.turns.len(), 1);
    let (turn, _) = Turn::with(&[ManaColor::Green], &["Grizzly Bears"], &[]);
    let won = Ending::Won {
        turn: 1,
        reasons: BTreeSet::from([LossReason::LifeTotal]),
        card: None,
    };
    assert!(turn.observer.finish(1, won).turns.is_empty());
}

#[test]
fn a_land_drop() {
    let drop = |record: &GameRecord| match record.turns.as_slice() {
        [turn] => turn.land,
        turns => panic!("one own turn: {turns:?}"),
    };
    let (mut turn, hand) = Turn::with(&[], &["Plains", "Island"], &[]);
    let card_id = turn.runner.state().objects[&hand[1]].card_id;
    turn.act(GameAction::PlayLand {
        object_id: hand[1],
        card_id,
    });
    assert_eq!(drop(&turn.over()), LandDrop::Played);

    let (turn, _) = Turn::with(&[], &["Grizzly Bears"], &[]);
    assert_eq!(drop(&turn.over()), LandDrop::NoLandInHand);

    let (turn, _) = Turn::with(&[], &["Grizzly Bears", "Branchloft Pathway"], &[]);
    assert_eq!(drop(&turn.over()), LandDrop::LandKept);
}

#[test]
fn unused_mana_is_what_the_untapped_sources_could_make() {
    let (mut turn, _) = Turn::with(
        &[ManaColor::White; 3],
        &[],
        &[(P0, "Sol Ring"), (P1, "Sol Ring")],
    );
    let state = turn.runner.state_mut();
    let land = *state
        .battlefield
        .iter()
        .find(|id| state.objects[id].name == "Plains")
        .expect("a land");
    state.objects.get_mut(&land).expect("a land").tapped = true;
    assert_eq!(
        turn.over().turns,
        [TurnRecord {
            land: LandDrop::NoLandInHand,
            mana_unused: 4
        }]
    );

    // Each land gives one more for each doubler.
    let mana = |own: &[&str]| {
        let own: Vec<(PlayerId, &str)> = own.iter().map(|name| (P0, *name)).collect();
        let (turn, _) = Turn::with(&[ManaColor::Green; 2], &[], &own);
        turn.over().turns[0].mana_unused
    };
    assert_eq!(mana(&[]), 2);
    assert_eq!(mana(&["Mirari's Wake"]), 4);
    assert_eq!(mana(&["Mana Reflection"]), 4);
    assert_eq!(mana(&["Mana Reflection", "Sol Ring"]), 8);
    // What other cards could be sacrificed for isn't mana that lay idle.
    assert_eq!(mana(&["Phyrexian Altar", "Grizzly Bears"]), 2);

    // Once for each own turn: all of a land deck's lands stay untapped.
    let (record, _) = play(&settings(lands(60), [lands(60)]), 1);
    assert_eq!(record.turns.len(), TURN_LIMIT as usize);
    let mut in_play = 0;
    for turn in &record.turns {
        in_play += u32::from(turn.land == LandDrop::Played);
        assert_eq!(turn.mana_unused, in_play);
    }
}

/// The turn in which the game is won doesn't come to its end.
#[test]
fn only_whole_turns_are_recorded() {
    let settings = settings(deck(&[(26, "Plains"), (34, "Savannah Lions")]), [lands(99)]);
    let (record, states) = play(&settings, 1);
    let Ending::Won {
        turn, card: None, ..
    } = record.ending
    else {
        panic!("the lions win by attacking: {record:?}");
    };
    assert_eq!(states.last().expect("a game").active_player, P0);
    assert_eq!(record.turns.len() as u32, turn - 1);
}

#[test]
fn damage_is_counted_by_card_and_only_to_opponents() {
    let settings = settings(
        deck(&[
            (26, "Plains"),
            (17, "Savannah Lions"),
            (17, "Raise the Alarm"),
        ]),
        [lands(99)],
    );
    let (record, states) = play(&settings, 1);
    let life = states.last().expect("a game").players[1].life;
    assert_eq!(
        record.damage.values().sum::<u32>() as i32,
        40 - life,
        "{:?}",
        record.damage
    );
    // The tokens go by their own name.
    assert_eq!(
        record.damage.keys().collect::<Vec<_>>(),
        ["Savannah Lions", "Soldier"]
    );

    let (mut turn, _) = Turn::with(&[], &[], &[(P0, "Grizzly Bears"), (P1, "Savannah Lions")]);
    let state = turn.runner.state();
    let named = |name: &str| {
        *state
            .battlefield
            .iter()
            .find(|id| state.objects[id].name == name)
            .expect("it is there")
    };
    let (mine, theirs) = (named("Grizzly Bears"), named("Savannah Lions"));
    let damage = |source_id, target, amount| GameEvent::DamageDealt {
        source_id,
        target,
        amount,
        is_combat: false,
        excess: 0,
        source_incarnation: None,
        target_incarnation: None,
        damage_batch_id: Default::default(),
    };
    turn.note(
        P0,
        GameAction::PassPriority,
        vec![
            damage(mine, TargetRef::Player(P1), 2),
            damage(mine, TargetRef::Player(P1), 3),
            damage(mine, TargetRef::Player(P0), 7),
            damage(mine, TargetRef::Object(theirs), 7),
            damage(theirs, TargetRef::Player(P0), 7),
            damage(theirs, TargetRef::Player(P1), 7),
        ],
    );
    assert_eq!(
        turn.over().damage,
        BTreeMap::from([("Grizzly Bears".to_string(), 5)])
    );

    // A card of the deck keeps the name of its front face, whichever is up.
    let (mut turn, _) = Turn::with(&[], &[], &[(P0, "Branchloft Pathway")]);
    let state = turn.runner.state_mut();
    let pathway = state.battlefield[0];
    let object = state.objects.get_mut(&pathway).expect("the land");
    object.name = "Boulderloft Pathway".to_string();
    let hit = |amount| vec![damage(pathway, TargetRef::Player(P1), amount)];
    turn.note(P0, GameAction::PassPriority, hit(2));
    // More than any number that fits.
    turn.note(P0, GameAction::PassPriority, hit(u32::MAX));
    assert_eq!(
        turn.over().damage,
        BTreeMap::from([("Branchloft Pathway".to_string(), u32::MAX)])
    );
}

#[test]
fn an_own_card_that_loses_the_game_is_named() {
    let (mut turn, _) = Turn::with(&[], &[], &[(P0, "Sol Ring")]);
    let state = turn.runner.state_mut();
    let source_id = state.battlefield[0];
    state.players[0].is_eliminated = true;
    let reasons = BTreeSet::from([LossReason::EffectStatedLoss]);
    turn.note(
        P0,
        GameAction::PassPriority,
        vec![
            GameEvent::EffectResolved {
                kind: EffectKind::LoseTheGame,
                source_id,
                subject: None,
            },
            GameEvent::PlayerLost {
                player_id: P0,
                reasons: reasons.clone(),
            },
        ],
    );
    assert_eq!(
        turn.observer.ending(),
        Some(Ending::LostToOwnCards {
            turn: 1,
            reasons,
            card: Some("Sol Ring".to_string()),
        })
    );
}

#[test]
fn mazes_end_is_named_as_the_deciding_card() {
    let database = &cards().database;
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for _ in 0..3 {
        scenario.add_basic_land(P0, ManaColor::Blue);
    }
    let maze = scenario.add_real_card(P0, "Maze's End", Zone::Battlefield, database);
    for gate in ["Azorius Guildgate", "Boros Guildgate"] {
        scenario.add_real_card(P0, gate, Zone::Battlefield, database);
    }
    for gate in ["1st", "2nd", "3rd", "4th", "5th", "6th", "7th"] {
        scenario
            .add_land(P0, &format!("{gate} Gate"))
            .with_subtypes(vec!["Gate"]);
    }
    let tenth = scenario.add_real_card(P0, "Selesnya Guildgate", Zone::Library, database);
    let mut turn = Turn::of(scenario);
    turn.act(GameAction::ActivateAbility {
        source_id: maze,
        ability_index: 1,
        payment_mode: CastPaymentMode::Auto,
    });
    // Its own return to the hand is a part of the cost.
    turn.act(GameAction::SelectCards { cards: vec![maze] });
    turn.idle_until(|state| matches!(state.waiting_for, WaitingFor::SearchChoice { .. }));
    turn.act(GameAction::SelectCards { cards: vec![tenth] });
    assert_eq!(
        turn.observer.ending(),
        Some(Ending::Won {
            turn: 1,
            reasons: BTreeSet::from([LossReason::OpponentWon]),
            card: Some("Maze's End".to_string()),
        })
    );
}
