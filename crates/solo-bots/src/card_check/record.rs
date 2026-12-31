//! Writes a game down: the log, what changed on the table, and what of the card was used.

use std::collections::{BTreeMap, HashSet};

use engine::game::game_object::GameObject;
use engine::game::object_reads::Reader;
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::card_type::Supertype;
use engine::types::events::GameEvent;
use engine::types::game_state::{ActionResult, GameState, StackEntryKind};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::log::{GameLogEntry, LogBoundary, LogCategory, LogImportance, LogSegment};
use engine::types::object_data::AttachTarget;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

use super::table::{FOE, ME};
use super::Board;

/// Beyond this a game has nothing new to say. A game that goes in circles reaches it.
const MOST_LINES: usize = 600;
const LONGEST_ANSWER: usize = 160;

/// Of the engine's log: the running total of mana spent, and the end of each effect.
const SAYS_LITTLE: [&str; 2] = [" expended (cumulative ", "'s effect resolves"];

pub(super) struct Recorder {
    /// The tested card's copies, starred in the log.
    copies: Vec<ObjectId>,
    log: Vec<String>,
    left_out: usize,
    prompts: Vec<String>,
    boards: Vec<Board>,
    last_rows: Vec<String>,
    used: BTreeMap<String, u32>,
    fired: BTreeMap<String, u32>,
    /// What was on the stack before, to count each trigger once.
    stacked: HashSet<ObjectId>,
    /// What triggers after it never resolves, so it doesn't count.
    last_turn: u32,
    /// Whatever paid for something with its mana so far.
    mana_sources: HashSet<ObjectId>,
    /// The turn in which the log named the card for the last time.
    last_seen: u32,
}

/// What the recorder hands over at the end.
pub(super) struct Written {
    pub log: Vec<String>,
    pub prompts: Vec<String>,
    pub boards: Vec<Board>,
    pub abilities_used: BTreeMap<String, u32>,
    pub triggers_fired: BTreeMap<String, u32>,
}

impl Recorder {
    pub fn new(state: &GameState, copies: &[ObjectId], last_turn: u32) -> Self {
        Self {
            copies: copies.to_vec(),
            log: Vec::new(),
            left_out: 0,
            prompts: Vec::new(),
            boards: vec![Board {
                when: "before".to_string(),
                players: players(state),
                new: Vec::new(),
                gone: Vec::new(),
            }],
            last_rows: rows(state),
            used: BTreeMap::new(),
            fired: BTreeMap::new(),
            stacked: HashSet::new(),
            last_turn,
            mana_sources: HashSet::new(),
            last_seen: state.turn_number,
        }
    }

    pub fn last_seen(&self) -> u32 {
        self.last_seen
    }

    fn line(&mut self, line: String) {
        if self.log.len() < MOST_LINES {
            self.log.push(line);
        } else {
            self.left_out += 1;
        }
    }

    /// Something that the check itself did or found out.
    pub fn note(&mut self, state: &GameState, text: &str) {
        self.line(format!("{} > {text}", moment(state)));
    }

    /// A player was asked and answered.
    pub fn answer(&mut self, state: &GameState, player: PlayerId, action: &GameAction) {
        let asked = state.waiting_for.variant_name();
        if !self.prompts.iter().any(|known| known == asked) {
            self.prompts.push(asked.to_string());
        }
        let answer = self.describe(state, action);
        self.line(format!(
            "{} ? {} {asked} -> {answer}",
            moment(state),
            name_of(player)
        ));
    }

    pub fn use_of(&mut self, ability: String) {
        *self.used.entry(ability).or_default() += 1;
    }

    /// What the engine did with an action. `state` is the state after it.
    pub fn result(&mut self, state: &GameState, result: &ActionResult) {
        for event in &result.events {
            if let GameEvent::ManaAdded { source_id, .. } = event {
                self.mana_sources.insert(*source_id);
                if self.copies.contains(source_id) {
                    self.use_of("mana".to_string());
                }
            }
        }
        // The engine tells of a trigger only when another ability looks at triggers.
        let is_over = state.turn_number > self.last_turn;
        for entry in state.stack.iter().filter(|_| !is_over) {
            let StackEntryKind::TriggeredAbility {
                source_id,
                description,
                ..
            } = &entry.kind
            else {
                continue;
            };
            if self.stacked.insert(entry.id) && self.copies.contains(source_id) {
                let text = description
                    .clone()
                    .unwrap_or_else(|| "a trigger without a text".to_string());
                *self.fired.entry(text).or_default() += 1;
            }
        }
        for entry in &result.log_entries {
            if entry.turn > self.last_turn || self.is_noise(entry) {
                continue;
            }
            if self.names_the_card(entry) {
                self.last_seen = entry.turn;
            }
            let price = result
                .events
                .iter()
                .find_map(|event| self.price(state, event, entry))
                .unwrap_or_default();
            let line = self.format(entry);
            self.line(line + &price);
        }
    }

    fn names_the_card(&self, entry: &GameLogEntry) -> bool {
        entry.segments.iter().any(|segment| {
            matches!(segment, LogSegment::CardName { object_id, .. } if self.copies.contains(object_id))
        })
    }

    /// Steps, priority, the mana for a payment, and that an effect is through.
    /// What was paid for a spell, for the line that says who cast it. Of the table's own
    /// spells only what they usually don't cost.
    fn price(&self, state: &GameState, event: &GameEvent, entry: &GameLogEntry) -> Option<String> {
        let GameEvent::SpellCast {
            object_id: spell,
            cast_mana_value,
            cast_mana_spent: Some(spent),
            ..
        } = event
        else {
            return None;
        };
        let has = |is_it: &dyn Fn(&LogSegment) -> bool| entry.segments.iter().any(is_it);
        let is_its_line = has(&|part| matches!(part, LogSegment::Text(text) if text == " casts "))
            && has(
                &|part| matches!(part, LogSegment::CardName { object_id, .. } if object_id == spell),
            );
        let from = state
            .objects
            .get(spell)
            .and_then(|card| card.cast_from_zone);
        let is_usual = !self.copies.contains(spell)
            && from == Some(Zone::Hand)
            && *cast_mana_value == Some(*spent);
        (is_its_line && !is_usual).then(|| format!(" for {spent} mana"))
    }

    fn is_noise(&self, entry: &GameLogEntry) -> bool {
        let says_little = entry.segments.iter().any(|segment| {
            matches!(segment, LogSegment::Text(text)
                if SAYS_LITTLE.iter().any(|little| text.contains(little)))
        });
        if says_little || entry.presentation.boundary == LogBoundary::Phase {
            return true;
        }
        if self.names_the_card(entry) {
            return false;
        }
        match entry.category {
            LogCategory::Turn => entry.presentation.importance == LogImportance::Detail,
            LogCategory::Mana => true,
            LogCategory::State => {
                matches!(entry.segments.first(), Some(LogSegment::CardName { object_id, .. })
                    if self.mana_sources.contains(object_id))
            }
            _ => false,
        }
    }

    fn format(&self, entry: &GameLogEntry) -> String {
        let text: String = entry
            .segments
            .iter()
            .map(|segment| match segment {
                LogSegment::Text(text) | LogSegment::Mana(text) | LogSegment::Keyword(text) => {
                    text.clone()
                }
                LogSegment::CardName { name, object_id } => self.star(name, *object_id),
                LogSegment::PlayerName { player_id, .. } => name_of(*player_id).to_string(),
                LogSegment::Number(number) => number.to_string(),
                LogSegment::Zone(zone) => format!("{zone:?}"),
            })
            .collect();
        format!("T{} {:?}: {text}", entry.turn, entry.phase)
    }

    fn star(&self, name: &str, id: ObjectId) -> String {
        let name = or_face_down(name);
        if self.copies.contains(&id) {
            format!("*{name}*")
        } else {
            name.to_string()
        }
    }

    /// An object as an answer names it.
    fn object(&self, state: &GameState, id: ObjectId) -> String {
        match state.objects.get(&id) {
            Some(object) => {
                let name = self.star(&object.name, id);
                match object.controller {
                    FOE => format!("{name} (Foe)"),
                    _ => name,
                }
            }
            None => "something gone".to_string(),
        }
    }

    fn target(&self, state: &GameState, target: &TargetRef) -> String {
        match target {
            TargetRef::Object(id) => self.object(state, *id),
            TargetRef::Player(player) => name_of(*player).to_string(),
        }
    }

    fn list<T>(&self, items: &[T], name: impl Fn(&T) -> String) -> String {
        if items.is_empty() {
            return "nothing".to_string();
        }
        items.iter().map(name).collect::<Vec<_>>().join(", ")
    }

    fn describe(&self, state: &GameState, action: &GameAction) -> String {
        match action {
            GameAction::DecideOptionalEffect { accept: true } => "yes".to_string(),
            GameAction::DecideOptionalEffect { accept: false } => "no".to_string(),
            GameAction::ChooseTarget { target } => target
                .as_ref()
                .map_or("no target".to_string(), |target| self.target(state, target)),
            GameAction::SelectTargets { targets } => {
                self.list(targets, |target| self.target(state, target))
            }
            GameAction::SelectCards { cards } => self.list(cards, |id| self.object(state, *id)),
            GameAction::ChooseOption { choice } => choice.clone(),
            GameAction::ChooseX { value } => format!("X = {value}"),
            GameAction::ChooseDamageSource { source } => self.object(state, *source),
            GameAction::ChooseModalFace { back_face: false }
            | GameAction::ChooseAdventureFace { creature: true } => "the front".to_string(),
            GameAction::ChooseModalFace { back_face: true }
            | GameAction::ChooseAdventureFace { creature: false } => "the back".to_string(),
            GameAction::SubmitPayAmount { amount } => amount.to_string(),
            GameAction::SelectModes { indices } => {
                let modes: Vec<String> = indices.iter().map(|i| (i + 1).to_string()).collect();
                format!("mode {}", modes.join(" and "))
            }
            GameAction::CrewVehicle { creature_ids, .. }
            | GameAction::SaddleMount { creature_ids, .. } => {
                self.list(creature_ids, |id| self.object(state, *id))
            }
            GameAction::ActivateStation {
                creature_id: Some(id),
                ..
            } => self.object(state, *id),
            GameAction::OrderTriggers { order } => format!("{order:?}"),
            GameAction::DeclareAttackers { attacks, .. } => {
                self.list(attacks, |(attacker, _)| self.object(state, *attacker))
            }
            GameAction::DeclareBlockers { assignments } => self.list(assignments, |(a, b)| {
                format!(
                    "{} blocks {}",
                    self.object(state, *a),
                    self.object(state, *b)
                )
            }),
            other => self.with_names(state, &format!("{other:?}")),
        }
    }

    /// The engine's own words for an action, with names in place of numbers.
    fn with_names(&self, state: &GameState, text: &str) -> String {
        let mut parts = text.split("ObjectId(");
        let mut named = parts.next().unwrap_or_default().to_string();
        for part in parts {
            let Some((number, rest)) = part.split_once(')') else {
                named.push_str(part);
                continue;
            };
            match number.parse() {
                Ok(number) => named.push_str(&self.object(state, ObjectId(number))),
                Err(_) => named.push_str(number),
            }
            named.push_str(rest);
        }
        named.chars().take(LONGEST_ANSWER).collect()
    }

    pub fn board(&mut self, state: &GameState, when: &str) {
        let rows = rows(state);
        self.boards.push(Board {
            when: when.to_string(),
            players: players(state),
            new: without(&rows, &self.last_rows),
            gone: without(&self.last_rows, &rows),
        });
        self.last_rows = rows;
    }

    pub fn finish(mut self) -> Written {
        if self.left_out > 0 {
            self.log.push(format!("... {} lines more", self.left_out));
        }
        Written {
            log: self.log,
            prompts: self.prompts,
            boards: self.boards,
            abilities_used: self.used,
            triggers_fired: self.fired,
        }
    }
}

/// The turn and the step, as each line of the log begins.
fn moment(state: &GameState) -> String {
    format!("T{} {:?}:", state.turn_number, state.phase)
}

/// A card that lies face down has no name.
pub(super) fn or_face_down(name: &str) -> &str {
    if name.is_empty() {
        "a face-down card"
    } else {
        name
    }
}

pub(super) fn name_of(player: PlayerId) -> &'static str {
    match player {
        ME => "Me",
        _ => "Foe",
    }
}

/// `these` without `those`, each as often as it is there.
fn without(these: &[String], those: &[String]) -> Vec<String> {
    let mut those = those.to_vec();
    these
        .iter()
        .filter(|row| match those.iter().position(|other| other == *row) {
            Some(index) => {
                those.swap_remove(index);
                false
            }
            None => true,
        })
        .cloned()
        .collect()
}

/// Every permanent but the basic lands that are nothing else.
fn rows(state: &GameState) -> Vec<String> {
    let mut rows: Vec<String> = state
        .battlefield
        .iter()
        .filter_map(|id| state.objects.get(id))
        .filter(|permanent| {
            !permanent.card_types.supertypes.contains(&Supertype::Basic)
                || permanent.power(Reader::Outside).is_some()
                || !permanent.counters(Reader::Outside).is_empty()
        })
        .map(|permanent| row(state, permanent))
        .collect();
    rows.sort();
    rows
}

/// The keyword, without the engine's own notation of its details.
fn keyword(keyword: &Keyword) -> String {
    let text = keyword.to_string();
    if text.contains(": ") {
        let end = text.find(['(', ' ']).unwrap_or(text.len());
        return text[..end].to_string();
    }
    text
}

fn row(state: &GameState, permanent: &GameObject) -> String {
    let name = or_face_down(&permanent.name);
    let mut row = format!("{}: {name}", name_of(permanent.controller));
    if let (Some(power), Some(toughness)) = (
        permanent.power(Reader::Outside),
        permanent.toughness(Reader::Outside),
    ) {
        row += &format!(" {power}/{toughness}");
    }
    if !permanent.keywords.is_empty() {
        let mut keywords: Vec<String> = permanent.keywords.iter().map(keyword).collect();
        keywords.sort();
        row += &format!(" [{}]", keywords.join(", "));
    }
    let mut counters: Vec<String> = permanent
        .counters(Reader::Outside)
        .iter()
        .map(|(kind, count)| format!("{count} {}", kind.as_str()))
        .collect();
    counters.sort();
    if !counters.is_empty() {
        row += &format!(", counters: {}", counters.join(", "));
    }
    match permanent.attached_to {
        Some(AttachTarget::Object(host)) => {
            if let Some(host) = state.objects.get(&host) {
                row += &format!(", on {}: {}", name_of(host.controller), host.name);
            }
        }
        Some(AttachTarget::Player(player)) => row += &format!(", on {}", name_of(player)),
        None => {}
    }
    for (is_so, word) in [
        (permanent.tapped, "tapped"),
        (
            permanent.face_down && !permanent.name.is_empty(),
            "face down",
        ),
        (permanent.is_phased_out(), "phased out"),
        (permanent.is_token, "token"),
    ] {
        if is_so {
            row += &format!(", {word}");
        }
    }
    row
}

fn players(state: &GameState) -> String {
    let line = |who: PlayerId| {
        let player = &state.players[usize::from(who.0)];
        let mut line = format!(
            "{} life {} hand {} library {} graveyard {}",
            name_of(who),
            player.life,
            player.hand.len(),
            player.library.len(),
            player.graveyard.len()
        );
        for (count, word) in [
            (player.poison_counters, "poison"),
            (player.energy, "energy"),
        ] {
            if count > 0 {
                line += &format!(" {word} {count}");
            }
        }
        line
    };
    format!("{}; {}; exile {}", line(ME), line(FOE), state.exile.len())
}
