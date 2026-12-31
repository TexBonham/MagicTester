//! The three prepared tables, and how a tested card comes to them.
//!
//! Every helper card is a real card of the card file, chosen because it does little by
//! itself: what happens at the table is then the tested card's doing.

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

use engine::ai_support::AiDecisionContract;
use engine::database::{CardDatabase, ComboTable};
use engine::game::deck_loading::{load_and_hydrate_decks, resolve_deck_list, DeckList};
use engine::game::{
    apply, create_debug_cards, debug_card_entry_source, install_card_db, DebugCardCreateRequest,
};
use engine::types::ability::TargetFilter;
use engine::types::actions::{DebugAction, DebugCardCreationKind, DebugTokenRequest, GameAction};
use engine::types::card::{CardFace, LayoutKind};
use engine::types::card_type::CoreType;
use engine::types::counter::CounterType;
use engine::types::format::FormatConfig;
use engine::types::game_state::{ActionResult, GameState};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard};
use engine::types::object_data::AttachTarget;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::proposed_event::TokenCharacteristics;
use engine::types::triggers::TriggerMode;
use engine::types::zones::Zone;
use serde::{Deserialize, Serialize};

/// The player who has the tested card.
pub const ME: PlayerId = PlayerId(0);
pub const FOE: PlayerId = PlayerId(1);

const LIFE: i32 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TableKind {
    /// I say yes to everything and take the most, Foe does next to nothing.
    Willing,
    /// Foe casts spells, attacks into the card, blocks it and kills it; I pay for nothing
    /// that I needn't pay for.
    Hostile,
    /// Permanents and cards of every kind, for the cards that ask for one.
    Rich,
}

impl TableKind {
    pub const ALL: [Self; 3] = [Self::Willing, Self::Hostile, Self::Rich];

    pub fn name(self) -> &'static str {
        match self {
            Self::Willing => "willing",
            Self::Hostile => "hostile",
            Self::Rich => "rich",
        }
    }

    pub(super) fn seed(self) -> u64 {
        self as u64 + 1
    }
}

impl fmt::Display for TableKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for TableKind {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.name() == name)
            .ok_or_else(|| format!("no table is called {name}"))
    }
}

/// What one player has at the start.
struct Seat {
    battlefield: Vec<&'static str>,
    hand: Vec<&'static str>,
    graveyard: Vec<&'static str>,
    exile: Vec<&'static str>,
    /// From the top.
    library: Vec<&'static str>,
}

struct Layout {
    /// Late enough for cards that look at how many turns a player has had.
    turn: u32,
    active: PlayerId,
    /// On the battlefield from the start, and mine.
    commander: Option<&'static str>,
    seats: [(PlayerId, Seat); 2],
}

/// Three of each kind, one of them snow-covered for the cards that ask for snow mana.
const LANDS: [&str; 15] = [
    "Plains",
    "Plains",
    "Snow-Covered Plains",
    "Island",
    "Island",
    "Snow-Covered Island",
    "Swamp",
    "Swamp",
    "Snow-Covered Swamp",
    "Mountain",
    "Mountain",
    "Snow-Covered Mountain",
    "Forest",
    "Forest",
    "Snow-Covered Forest",
];

const LANDS_OF_A_KIND: usize = 3;

/// The only source of colorless mana.
const COLORLESS_MANA: &str = "Ur-Golem's Eye";

/// They look at plainswalk and at Walls, which nothing else at the tables has.
const MY_ENCHANTMENT: &str = "Rolling Stones";
const FOES_ENCHANTMENT: &str = "Great Wall";

/// For the cards that ask for a nonbasic land of another player.
const FOES_LAND: &str = "Boros Guildgate";

pub(super) const FOES_REMOVAL: &str = "Vindicate";
pub(super) const FOES_DAMAGE: &str = "Concentrated Fire";

const PLAIN_LIBRARY: [&str; 9] = [
    "Forest",
    "Hill Giant",
    "Shock",
    "Island",
    "Elvish Warrior",
    "Divination",
    "Fountain of Youth",
    "Pacifism",
    "Shivan Dragon",
];

const RICH_LIBRARY: [&str; 13] = [
    "Forest",
    "Goblin Piker",
    "Shock",
    "Tundra",
    "Bonesplitter",
    "Divination",
    "Holy Strength",
    "Shivan Dragon",
    "Swamp",
    "Jace Beleren",
    "Boggart Shenanigans",
    "Metallic Sliver",
    "Invasion of Zendikar",
];

impl Seat {
    fn new(
        permanents: &[&'static str],
        hand: &[&'static str],
        graveyard: &[&'static str],
        library: &[&'static str],
        library_size: usize,
    ) -> Self {
        Self {
            battlefield: LANDS.iter().chain(permanents).copied().collect(),
            hand: hand.to_vec(),
            graveyard: graveyard.to_vec(),
            exile: Vec::new(),
            library: library.iter().copied().cycle().take(library_size).collect(),
        }
    }

    fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        [
            &self.battlefield,
            &self.hand,
            &self.graveyard,
            &self.exile,
            &self.library,
        ]
        .into_iter()
        .flatten()
        .copied()
    }
}

impl Layout {
    fn of(kind: TableKind) -> Self {
        let plain_graveyard = [
            "Centaur Courser",
            "Shock",
            "Divination",
            "Fountain of Youth",
            "Pacifism",
            "Forest",
        ];
        let plain = |foes: &[&'static str], my_hand: &[&'static str], foes_hand| {
            let mine = [
                COLORLESS_MANA,
                "Centaur Courser",
                "Wind Drake",
                "Eager Cadet",
                "Phyrexian Walker",
                MY_ENCHANTMENT,
            ];
            [
                (
                    ME,
                    Seat::new(&mine, my_hand, &plain_graveyard, &PLAIN_LIBRARY, 36),
                ),
                (
                    FOE,
                    Seat::new(foes, foes_hand, &plain_graveyard, &PLAIN_LIBRARY, 36),
                ),
            ]
        };
        match kind {
            TableKind::Willing => Self {
                turn: 9,
                active: ME,
                commander: None,
                seats: plain(
                    &[
                        "Hill Giant",
                        "Air Elemental",
                        "Walking Corpse",
                        "Rod of Ruin",
                        FOES_ENCHANTMENT,
                        FOES_LAND,
                    ],
                    &[
                        "Swamp",
                        "Coral Merfolk",
                        "Shock",
                        "Divination",
                        "Have a Bite",
                    ],
                    &["Hill Giant", "Swamp", "Shock"],
                ),
            },
            // Foe attacks with the Rats and blocks with the two that deal no damage: the
            // card should get through its fights, and die of what is planned for it.
            TableKind::Hostile => Self {
                turn: 8,
                active: FOE,
                commander: None,
                seats: plain(
                    &[
                        "Muck Rats",
                        "Yoked Ox",
                        "Hover Barrier",
                        "Walking Corpse",
                        "Rod of Ruin",
                        FOES_ENCHANTMENT,
                        FOES_LAND,
                    ],
                    &["Swamp", "Coral Merfolk", "Shock"],
                    &[
                        "Hill Giant",
                        "Shock",
                        "Shock",
                        "Coral Merfolk",
                        "Inspiration",
                        FOES_DAMAGE,
                        FOES_REMOVAL,
                        FOES_REMOVAL,
                    ],
                ),
            },
            TableKind::Rich => Self {
                turn: 9,
                active: ME,
                commander: Some("Isamaru, Hound of Konda"),
                seats: Self::rich(),
            },
        }
    }

    fn rich() -> [(PlayerId, Seat); 2] {
        let graveyard = [
            "Forest",
            "Centaur Courser",
            "Fountain of Youth",
            MY_ENCHANTMENT,
            "Shock",
            "Divination",
            "Jace Beleren",
            "Boggart Shenanigans",
            "Invasion of Zendikar",
        ];
        let mut mine = Seat::new(
            &[
                COLORLESS_MANA,
                "Elvish Warrior",
                "Goblin Piker",
                "Eager Cadet",
                "Scathe Zombies",
                "Shivan Dragon",
                "Metallic Sliver",
                "Kami of Old Stone",
                "Coral Merfolk",
                "Holy Strength",
                "Bonesplitter",
                "Sky Skiff",
                "Jace Beleren",
                "Fountain of Youth",
                MY_ENCHANTMENT,
            ],
            &[
                "Swamp",
                "Barren Moor",
                "Have a Bite",
                "Raise the Alarm",
                "Woodland Changeling",
                "Shock",
                "Inspiration",
                "Holy Strength",
                "Sky Skiff",
            ],
            &graveyard,
            &RICH_LIBRARY,
            39,
        );
        mine.exile = vec!["Hill Giant", "Shock", "Island"];
        let mut foes = Seat::new(
            &[
                "Hill Giant",
                "Air Elemental",
                "Walking Corpse",
                "Goblin Piker",
                "Icy Manipulator",
                "Chandra, Novice Pyromancer",
                FOES_ENCHANTMENT,
                FOES_LAND,
            ],
            &["Coral Merfolk", "Swamp", "Shock", "Shock"],
            &graveyard,
            &RICH_LIBRARY,
            39,
        );
        foes.exile = vec!["Centaur Courser", "Divination"];
        [(ME, mine), (FOE, foes)]
    }
}

/// Every card that one of the tables needs, by its front face.
pub fn helper_cards() -> BTreeSet<&'static str> {
    TableKind::ALL
        .into_iter()
        .map(Layout::of)
        .flat_map(|layout| {
            let seats = layout.seats.into_iter();
            seats
                .flat_map(|(_, seat)| seat.names().collect::<Vec<_>>())
                .chain(layout.commander)
        })
        .collect()
}

/// The face that a card shows in the hand, of which `face` is one.
pub(super) fn front_of<'a>(cards: &'a CardDatabase, face: &'a CardFace) -> &'a CardFace {
    face.scryfall_oracle_id
        .as_deref()
        .and_then(|card| cards.get_face_by_oracle_id(card))
        .unwrap_or(face)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Half {
    Front,
    Back,
}

/// How a face comes to the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Way {
    /// Cast or played as this half of the card.
    Cast(Half),
    /// Cast from the graveyard only: the second half of an aftermath card, and a back face
    /// with disturb on its front.
    FromGraveyard,
    /// The front is put onto the battlefield and transforms.
    Transformed,
    /// The front is put onto the battlefield and is flipped.
    Flipped,
    /// The front is put onto the battlefield and becomes prepared.
    Prepared,
    /// It's put onto the battlefield as it is: what nobody can cast, like the result of a
    /// meld, and a back face that does something as it enters or has to enter attached.
    Placed,
}

impl Way {
    fn of(cards: &CardDatabase, face: &CardFace, front: &CardFace) -> Self {
        let layout = face
            .scryfall_oracle_id
            .as_deref()
            .and_then(|card| cards.get_layout_kind(card));
        if front.name == face.name {
            return if can_only_be_placed(face) {
                Self::Placed
            } else {
                Self::Cast(Half::Front)
            };
        }
        match layout.unwrap_or(LayoutKind::Single) {
            LayoutKind::Single => Self::Cast(Half::Front),
            LayoutKind::Split if face.keywords.contains(&Keyword::Aftermath) => Self::FromGraveyard,
            LayoutKind::Split | LayoutKind::Adventure | LayoutKind::Modal | LayoutKind::Omen => {
                Self::Cast(Half::Back)
            }
            LayoutKind::Transform if has(front, &|k| matches!(k, Keyword::Disturb(_))) => {
                Self::FromGraveyard
            }
            LayoutKind::Transform if enters_as_itself(face) => Self::Placed,
            LayoutKind::Transform => Self::Transformed,
            LayoutKind::Flip => Self::Flipped,
            LayoutKind::Meld => Self::Placed,
            LayoutKind::Prepare => Self::Prepared,
        }
    }
}

fn has(face: &CardFace, is_it: &dyn Fn(&Keyword) -> bool) -> bool {
    face.keywords.iter().any(is_it)
}

/// A permanent without a mana cost, that isn't a land and can't be suspended.
fn can_only_be_placed(face: &CardFace) -> bool {
    let is_permanent = face.card_type.core_types.iter().any(|core| {
        matches!(
            core,
            CoreType::Artifact
                | CoreType::Battle
                | CoreType::Creature
                | CoreType::Enchantment
                | CoreType::Planeswalker
        )
    });
    face.mana_cost == ManaCost::NoCost
        && is_permanent
        && !face.card_type.core_types.contains(&CoreType::Land)
        && !has(face, &|keyword| matches!(keyword, Keyword::Suspend { .. }))
}

/// Whether turning the front over would miss something: an Aura without a host is lost,
/// and what happens as the face enters doesn't happen.
fn enters_as_itself(face: &CardFace) -> bool {
    let is_aura = face.card_type.subtypes.iter().any(|kind| kind == "Aura");
    is_aura
        || face.triggers.iter().any(|trigger| {
            matches!(
                trigger.mode,
                TriggerMode::ChangesZone | TriggerMode::EntersOrAttacks
            ) && trigger.destination == Some(Zone::Battlefield)
                && trigger.valid_card == Some(TargetFilter::SelfRef)
        })
}

/// A table with the tested card in its place.
pub(super) struct Seated {
    pub state: GameState,
    /// The copies of the card. The first one is played first, and the only one that
    /// every table has.
    pub copies: Vec<ObjectId>,
    pub way: Way,
    /// The tested face is a land.
    pub is_land: bool,
}

/// Sets the table, without the tested card. `commander` takes the place of the table's own.
pub(super) fn set(
    cards: &Arc<CardDatabase>,
    kind: TableKind,
    commander: Option<&str>,
) -> Result<GameState, String> {
    let layout = Layout::of(kind);
    let missing: BTreeSet<&str> = layout
        .seats
        .iter()
        .flat_map(|(_, seat)| seat.names())
        .chain(layout.commander)
        .filter(|name| cards.get_face_by_name(name).is_none())
        .collect();
    if !missing.is_empty() {
        let missing: Vec<&str> = missing.into_iter().collect();
        return Err(format!(
            "the {kind} table needs cards that aren't in the file: {}",
            missing.join(", ")
        ));
    }

    // As a real game starts: this fills the lists of creature types and card names.
    let mut decks = DeckList::default();
    let own_commander = commander.is_none().then_some(layout.commander).flatten();
    decks
        .player
        .commander
        .extend(commander.or(own_commander).map(str::to_owned));
    let mut state = GameState::new(FormatConfig::commander().with_sandbox(), 2, kind.seed());
    state.debug_mode = true;
    let payload = resolve_deck_list(cards, &ComboTable::default(), &decks);
    load_and_hydrate_decks(&mut state, &payload, Some(cards));
    state.all_card_names = cards.card_names();
    install_card_db(&mut state, Arc::clone(cards));

    state.turn_number = layout.turn;
    state.players[usize::from(ME.0)].turns_taken = layout.turn.div_ceil(2);
    state.players[usize::from(FOE.0)].turns_taken = layout.turn / 2;
    debug(
        &mut state,
        DebugAction::SetPhase {
            phase: Phase::PreCombatMain,
            active_player: layout.active,
        },
    )?;
    if own_commander.is_some() {
        let object_id = *state
            .command_zone
            .front()
            .ok_or("the commander isn't in the command zone")?;
        move_to_battlefield(&mut state, object_id, Entry::Raw)?;
    }
    for (player, seat) in &layout.seats {
        debug(
            &mut state,
            DebugAction::SetLife {
                player_id: *player,
                life: LIFE,
            },
        )?;
        for (zone, names) in [
            (Zone::Battlefield, &seat.battlefield),
            (Zone::Hand, &seat.hand),
            (Zone::Graveyard, &seat.graveyard),
            (Zone::Exile, &seat.exile),
            (Zone::Library, &seat.library),
        ] {
            for name in names {
                put(&mut state, cards, known(cards, name)?, *player, zone)?;
            }
        }
    }
    if kind == TableKind::Rich {
        decorate(&mut state)?;
    }
    // Everything has been there for a turn.
    for id in state.battlefield.clone() {
        if let Some(permanent) = state.objects.get_mut(&id) {
            permanent.summoning_sick = false;
            permanent.entered_battlefield_turn = Some(layout.turn - 1);
        }
    }
    debug(&mut state, DebugAction::RunStateBasedActions)?;
    Ok(state)
}

/// Attachments, counters and a token.
fn decorate(state: &mut GameState) -> Result<(), String> {
    for (attachment, host) in [
        ("Holy Strength", "Eager Cadet"),
        ("Bonesplitter", "Goblin Piker"),
    ] {
        let object_id = permanent_of(state, ME, attachment)?;
        let target = AttachTarget::Object(permanent_of(state, ME, host)?);
        debug(state, DebugAction::Attach { object_id, target })?;
    }
    for (player, name, counter_type, delta) in [
        (ME, "Scathe Zombies", CounterType::Plus1Plus1, 2),
        (
            ME,
            "Fountain of Youth",
            CounterType::Generic("charge".to_string()),
            3,
        ),
        (FOE, "Walking Corpse", CounterType::Plus1Plus1, 1),
    ] {
        let object_id = permanent_of(state, player, name)?;
        debug(
            state,
            DebugAction::ModifyCounters {
                object_id,
                counter_type,
                delta,
            },
        )?;
    }
    for owner in [ME, FOE] {
        let characteristics = TokenCharacteristics {
            display_name: "Saproling".to_string(),
            power: Some(1),
            toughness: Some(1),
            loyalty: None,
            core_types: vec![CoreType::Creature],
            subtypes: vec!["Saproling".to_string()],
            supertypes: Vec::new(),
            colors: vec![ManaColor::Green],
            keywords: Vec::new(),
        };
        debug(
            state,
            DebugAction::CreateToken {
                request: DebugTokenRequest::Custom {
                    owner,
                    characteristics,
                    enter_with_counters: Vec::new(),
                },
                count: 1,
                run_etb: false,
            },
        )?;
    }
    Ok(())
}

/// Brings the tested face to a copy of the table.
pub(super) fn seat(
    cards: &Arc<CardDatabase>,
    table: &GameState,
    kind: TableKind,
    face: &CardFace,
) -> Result<Seated, String> {
    let front = front_of(cards, face);
    let way = Way::of(cards, face, front);
    let held = if way == Way::Placed { face } else { front };
    let is_rich = kind == TableKind::Rich;
    if is_rich && way == Way::Cast(Half::Front) && works_from(front, Zone::Command) {
        let state = set(cards, kind, Some(&front.name))?;
        if let Some(&commander) = state.command_zone.front() {
            return Ok(Seated {
                state,
                copies: vec![commander],
                way,
                is_land: false,
            });
        }
    }

    let mut state = table.clone();
    for land in more_lands(face) {
        put(
            &mut state,
            cards,
            known(cards, land)?,
            ME,
            Zone::Battlefield,
        )?;
    }
    let start = match way {
        Way::FromGraveyard => Zone::Graveyard,
        Way::Cast(_) | Way::Transformed | Way::Flipped | Way::Prepared | Way::Placed => Zone::Hand,
    };
    let mut copies = vec![put(&mut state, cards, held, ME, start)?];
    if kind == TableKind::Hostile {
        copies.push(put(&mut state, cards, held, ME, start)?);
    }
    if is_rich && way == Way::Cast(Half::Front) {
        // Where its text lets it do something, a copy lies ready.
        for zone in [Zone::Hand, Zone::Graveyard, Zone::Exile] {
            let mut tried = state.clone();
            let copy = put(&mut tried, cards, held, ME, zone)?;
            let does_something = match zone {
                Zone::Hand => offers(&tried, copy).iter().any(|action| {
                    !matches!(
                        action,
                        GameAction::CastSpell { .. } | GameAction::PlayLand { .. }
                    )
                }),
                _ => !offers(&tried, copy).is_empty() || works_from(front, zone),
            };
            if does_something {
                state = tried;
                copies.push(copy);
            }
        }
    }
    Ok(Seated {
        state,
        copies,
        way,
        is_land: face.card_type.core_types.contains(&CoreType::Land),
    })
}

/// Whether an ability of the face looks out from that zone. One that works everywhere,
/// like a changing power, or on the way out of play doesn't count.
fn works_from(face: &CardFace, zone: Zone) -> bool {
    let everywhere = |zones: &[Zone]| zones.contains(&Zone::Library);
    face.triggers.iter().any(|trigger| {
        trigger.trigger_zones.contains(&zone)
            && trigger.destination != Some(Zone::Graveyard)
            && trigger.origin != Some(Zone::Battlefield)
    }) || face
        .static_abilities
        .iter()
        .any(|ability| ability.active_zones.contains(&zone) && !everywhere(&ability.active_zones))
        || face
            .abilities
            .iter()
            .any(|ability| ability.activation_zone == Some(zone))
}

/// What a face needs that costs more than three mana of one color.
fn more_lands(face: &CardFace) -> Vec<&'static str> {
    let ManaCost::Cost { shards, .. } = &face.mana_cost else {
        return Vec::new();
    };
    [
        (ManaCostShard::White, "Plains"),
        (ManaCostShard::Blue, "Island"),
        (ManaCostShard::Black, "Swamp"),
        (ManaCostShard::Red, "Mountain"),
        (ManaCostShard::Green, "Forest"),
    ]
    .into_iter()
    .flat_map(|(color, land)| {
        let needed = shards.iter().filter(|shard| **shard == color).count();
        std::iter::repeat_n(land, needed.saturating_sub(LANDS_OF_A_KIND))
    })
    .collect()
}

/// What I could do now with this object.
fn offers(state: &GameState, id: ObjectId) -> Vec<GameAction> {
    AiDecisionContract::issue(state, ME)
        .candidates
        .into_iter()
        .map(|candidate| candidate.action)
        .filter(|action| action.source_object() == Some(id))
        .collect()
}

fn known<'a>(cards: &'a CardDatabase, name: &str) -> Result<&'a CardFace, String> {
    cards
        .get_face_by_name(name)
        .ok_or_else(|| format!("{name} isn't in the file"))
}

/// Puts a card into a zone. Nothing triggers, and nothing is asked.
fn put(
    state: &mut GameState,
    cards: &CardDatabase,
    face: &CardFace,
    owner: PlayerId,
    zone: Zone,
) -> Result<ObjectId, String> {
    let id = ObjectId(state.next_object_id);
    let request = DebugCardCreateRequest {
        actor: ME,
        source: debug_card_entry_source(cards, face),
        owner,
        zone,
        count: 1,
        attach_to: None,
        run_etb: false,
        nonlegendary: false,
        creation_kind: DebugCardCreationKind::Card,
    };
    create_debug_cards(state, request).map_err(|error| format!("{}: {error}", face.name))?;
    let arrived = state.objects.get(&id).is_some_and(|card| card.zone == zone);
    if arrived {
        Ok(id)
    } else {
        Err(format!("{} didn't come to {zone:?}", face.name))
    }
}

/// How a card is put onto the battlefield without being cast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Entry {
    /// It simply lies there.
    Raw,
    /// It enters, with its triggers and its choices.
    Full,
}

pub(super) fn move_to_battlefield(
    state: &mut GameState,
    object_id: ObjectId,
    entry: Entry,
) -> Result<ActionResult, String> {
    debug(
        state,
        DebugAction::MoveToZone {
            object_id,
            to_zone: Zone::Battlefield,
            library_position: None,
            simulate: entry == Entry::Full,
        },
    )
}

/// What of Foe's an Aura goes to that isn't cast. The engine only asks where a game rule
/// lets it enter, not where the check puts it.
pub(super) fn host_of(state: &GameState, aura: ObjectId) -> Option<AttachTarget> {
    let card = state.objects.get(&aura)?;
    if !card.card_types.subtypes.iter().any(|kind| kind == "Aura") {
        return None;
    }
    let is_for_a_player = card
        .keywords
        .iter()
        .any(|keyword| matches!(keyword, Keyword::Enchant(TargetFilter::Player)));
    if is_for_a_player {
        return Some(AttachTarget::Player(FOE));
    }
    let creature = permanent_of(state, FOE, "Walking Corpse").ok()?;
    Some(AttachTarget::Object(creature))
}

pub(super) fn put_attached(
    state: &mut GameState,
    aura: ObjectId,
    host: AttachTarget,
) -> Result<ActionResult, String> {
    move_to_battlefield(state, aura, Entry::Raw)?;
    debug(
        state,
        DebugAction::Attach {
            object_id: aura,
            target: host,
        },
    )?;
    debug(state, DebugAction::RunStateBasedActions)
}

pub(super) fn debug(state: &mut GameState, action: DebugAction) -> Result<ActionResult, String> {
    apply(state, ME, GameAction::Debug(action)).map_err(|error| error.to_string())
}

fn permanent_of(state: &GameState, player: PlayerId, name: &str) -> Result<ObjectId, String> {
    state
        .battlefield
        .iter()
        .copied()
        .find(|id| {
            state
                .objects
                .get(id)
                .is_some_and(|permanent| permanent.controller == player && permanent.name == name)
        })
        .ok_or_else(|| format!("{name} isn't on the battlefield"))
}
