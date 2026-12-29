//! How fast a deck wins, for whoever works on the bot: is it better with a change than
//! without it, and what does it still do wrong?
//!
//! ```text
//! measure CARDS DECK.json GAMES THREADS [--plan PLAN.json] [--opponents N]
//!         [--save GAMES.jsonl] [--against OTHER.jsonl]
//! measure CARDS DECK.json --watch GAME [--why TURN[-TURN]] [--plan PLAN.json] [--opponents N]
//! ```
//!
//! `CARDS` is the app's card file, `DECK.json` a list with `main_deck` and `commander`.
//! The opponents only play lands. `--save` keeps the games, and `--against` compares
//! with games kept earlier, number by number. `--watch` prints one game as it goes, and
//! `--why` adds, for those turns of the game, what each move was worth to the bot.

// The engine's types nest deeper than the default allows.
#![recursion_limit = "512"]

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use engine::ai_support::build_decision_context;
use engine::game::deck_loading::{DeckList, PlayerDeckList};
use engine::game::hand_card::can_cast_from_hand;
use engine::game::scheduled_events::PLAYER;
use engine::types::actions::GameAction;
use engine::types::card_type::CoreType;
use engine::types::game_state::{GameState, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::log::{GameLogEntry, LogCategory, LogSegment};
use engine::types::phase::Phase;
use phase_ai::answers::{answer_targets, AnswerTargets};
use phase_ai::auto_play::AiActionResult;
use phase_ai::config::AiConfig;
use phase_ai::context::AiContext;
use phase_ai::game_plan::GamePlan;
use phase_ai::search::{emit_trace_for_candidate, score_candidates_for_parallel_worker};
use phase_ai::session::AiSession;
use serde::{Deserialize, Serialize};
use solo_bots::play::{tested_seat, GameTable, ACTION_CAP};
use solo_bots::report::{DeckCards, GameRecord, RunSettings, TurnSummary, TURN_LIMIT};
use solo_bots::summary::{compare, summarize, PlayedRun};

fn main() {
    if let Err(problem) = run(std::env::args().skip(1).collect()) {
        eprintln!("{problem}");
        std::process::exit(1);
    }
}

fn run(arguments: Vec<String>) -> Result<(), String> {
    let order = Order::read(arguments)?;
    let table = GameTable::open(&order.cards)?;
    let settings = order.settings()?;
    table
        .check(&settings)
        .map_err(|problem| format!("{}: {problem:?}", order.deck.display()))?;
    match order.task {
        Task::Measure {
            threads,
            save,
            against,
        } => {
            let games = play_all(&table, &settings, threads);
            if let Some(file) = save {
                keep(&file, &games)?;
            }
            let before = against.map(|file| kept(&file)).transpose()?;
            print_results(&settings, &games, before.as_deref());
        }
        Task::Watch { game, why } => watch(&table, &settings, game, why),
    }
    Ok(())
}

struct Order {
    cards: PathBuf,
    deck: PathBuf,
    games: u32,
    opponents: usize,
    plan: Option<PathBuf>,
    task: Task,
}

enum Task {
    Measure {
        threads: u32,
        save: Option<PathBuf>,
        against: Option<PathBuf>,
    },
    Watch {
        game: u32,
        why: Option<RangeInclusive<u32>>,
    },
}

impl Order {
    fn read(arguments: Vec<String>) -> Result<Self, String> {
        let mut plain = Vec::new();
        let mut options = BTreeMap::new();
        let mut arguments = arguments.into_iter();
        while let Some(argument) = arguments.next() {
            match argument.strip_prefix("--") {
                Some(option) => {
                    let value = arguments
                        .next()
                        .ok_or(format!("--{option} needs a value"))?;
                    options.insert(option.to_string(), value);
                }
                None => plain.push(argument),
            }
        }
        let mut path = |option: &str| options.remove(option).map(PathBuf::from);
        let (plan, save, against) = (path("plan"), path("save"), path("against"));
        let opponents = options.remove("opponents").map_or(Ok(1), |n| number(&n))?;
        let watched = options.remove("watch").map(|n| number(&n)).transpose()?;
        let why = options
            .remove("why")
            .map(|turns| span(&turns))
            .transpose()?;
        if let Some(unknown) = options.keys().next() {
            return Err(format!("there is no --{unknown}"));
        }
        let mut plain = plain.into_iter();
        let mut next = |what: &str| plain.next().ok_or(format!("{what} is missing"));
        let (cards, deck) = (next("CARDS")?.into(), next("DECK.json")?.into());
        let (games, task) = match watched {
            Some(game) => (1, Task::Watch { game, why }),
            None => (
                number(&next("GAMES")?)?,
                Task::Measure {
                    threads: number(&next("THREADS")?)?,
                    save,
                    against,
                },
            ),
        };
        Ok(Self {
            cards,
            deck,
            games,
            opponents: opponents.max(1) as usize,
            plan,
            task,
        })
    }

    fn settings(&self) -> Result<RunSettings, String> {
        let nobody: PlayerDeckList = read_json(
            r#"{"main_deck": [], "commander": ["Kenrith, the Returned King"]}"#,
            Path::new("the opponent"),
        )?;
        let lands = ["Plains", "Island", "Swamp", "Mountain", "Forest"];
        let opponent = PlayerDeckList {
            main_deck: lands
                .into_iter()
                .cycle()
                .take(99)
                .map(str::to_string)
                .collect(),
            ..nobody
        };
        Ok(RunSettings {
            deck_name: self.deck.display().to_string(),
            deck_list: DeckList {
                player: read_json(&read(&self.deck)?, &self.deck)?,
                ai_decks: vec![opponent.clone(); self.opponents - 1],
                opponent,
                ..Default::default()
            },
            games: self.games,
            plan: match &self.plan {
                Some(file) => read_json::<GamePlan>(&read(file)?, file)?,
                None => GamePlan::default(),
            },
        })
    }
}

fn number(text: &str) -> Result<u32, String> {
    text.parse()
        .map_err(|_| format!("{text} isn't a whole number"))
}

/// `7` or `7-9`.
fn span(text: &str) -> Result<RangeInclusive<u32>, String> {
    let (from, to) = text.split_once('-').unwrap_or((text, text));
    Ok(number(from)?..=number(to)?)
}

fn read(file: &Path) -> Result<String, String> {
    std::fs::read_to_string(file).map_err(|error| format!("{}: {error}", file.display()))
}

fn read_json<T: for<'a> Deserialize<'a>>(text: &str, from: &Path) -> Result<T, String> {
    serde_json::from_str(text).map_err(|error| format!("{}: {error}", from.display()))
}

/// One finished game.
#[derive(Serialize, Deserialize)]
struct Played {
    record: GameRecord,
    /// On this computer, with whatever else it did.
    seconds: f64,
    /// For each card, how many own turns ended with a copy in hand that could have been
    /// paid at some moment of the turn and had something to do.
    waited: BTreeMap<String, u32>,
}

fn play_all(table: &GameTable, settings: &RunSettings, threads: u32) -> Vec<Played> {
    let next = AtomicU32::new(1);
    let games = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..threads.max(1) {
            scope.spawn(|| loop {
                let number = next.fetch_add(1, Ordering::Relaxed);
                if number > settings.games {
                    break;
                }
                let game = play_one(table, settings, number);
                games.lock().expect("no game panics").push(game);
            });
        }
    });
    let mut games = games.into_inner().expect("no game panics");
    games.sort_by_key(|game| game.record.number);
    games
}

fn play_one(table: &GameTable, settings: &RunSettings, number: u32) -> Played {
    let begun = Instant::now();
    let mut waiting = Waiting::default();
    let never = AtomicBool::new(false);
    let record = table
        .play_observed(settings, number, ACTION_CAP, &never, &mut |done| {
            waiting.note(&done.state);
        })
        .expect("nobody cancels it");
    Played {
        record,
        seconds: begun.elapsed().as_secs_f64(),
        waited: waiting.turns,
    }
}

/// Counts the turns that cards wait in hand although they could be paid.
#[derive(Default)]
struct Waiting {
    turn: u32,
    /// What could be cast at some moment of the own turn that is going on.
    payable: BTreeMap<ObjectId, String>,
    turns: BTreeMap<String, u32>,
}

impl Waiting {
    fn note(&mut self, state: &GameState) {
        if state.turn_number != self.turn {
            self.turn = state.turn_number;
            for (card, name) in std::mem::take(&mut self.payable) {
                if my_hand(state).any(|id| id == card) {
                    *self.turns.entry(name).or_default() += 1;
                }
            }
        }
        if !is_my_main_phase(state) {
            return;
        }
        for card in my_hand(state) {
            if !self.payable.contains_key(&card)
                && can_cast_from_hand(state, PLAYER, card)
                && answer_targets(state, PLAYER, card) != AnswerTargets::Missing
            {
                self.payable.insert(card, name(state, card));
            }
        }
    }
}

fn my_hand(state: &GameState) -> impl Iterator<Item = ObjectId> + '_ {
    let me = &state.players[usize::from(PLAYER.0)];
    me.hand.iter().copied()
}

fn has_my_priority(state: &GameState) -> bool {
    matches!(state.waiting_for, WaitingFor::Priority { player } if player == PLAYER)
}

fn is_my_main_phase(state: &GameState) -> bool {
    has_my_priority(state)
        && state.active_player == PLAYER
        && state.stack.is_empty()
        && matches!(state.phase, Phase::PreCombatMain | Phase::PostCombatMain)
}

fn name(state: &GameState, id: ObjectId) -> String {
    state
        .objects
        .get(&id)
        .map_or_else(|| format!("{id:?}"), |object| object.name.clone())
}

fn keep(file: &Path, games: &[Played]) -> Result<(), String> {
    let failed = |error: std::io::Error| format!("{}: {error}", file.display());
    let mut out = File::create(file).map_err(failed)?;
    for game in games {
        let line = serde_json::to_string(game).map_err(|error| error.to_string())?;
        writeln!(out, "{line}").map_err(failed)?;
    }
    Ok(())
}

fn kept(file: &Path) -> Result<Vec<Played>, String> {
    let failed = |error: std::io::Error| format!("{}: {error}", file.display());
    BufReader::new(File::open(file).map_err(failed)?)
        .lines()
        .map(|line| read_json(&line.map_err(failed)?, file))
        .collect()
}

fn print_results(settings: &RunSettings, games: &[Played], before: Option<&[Played]>) {
    let records: Vec<GameRecord> = games.iter().map(|game| game.record.clone()).collect();
    let summary = summarize(&records, &settings.plan);
    let seconds: f64 = games.iter().map(|game| game.seconds).sum();
    println!(
        "{} games: {} won, {} no win, {} lost to own cards, stalled {:?}, crashed {:?}, {:.1} s a game",
        summary.games,
        summary.won,
        summary.no_win,
        summary.lost_to_own_cards,
        summary.stalled,
        summary.crashed,
        seconds / games.len().max(1) as f64,
    );
    println!("won by turn: {:?}", summary.won_by_turn);
    if let Some(mean) = summary.average_win {
        println!(
            "mean {:.2} ± {:.2}, half by turn {:?}, no win counts as {}",
            mean.value,
            mean.margin.unwrap_or(f64::NAN),
            summary.typical_win,
            TURN_LIMIT + 1,
        );
    }
    let unused = |turn: &TurnSummary| format!("{:.1}", turn.mana_unused);
    println!(
        "mana unused by turn: {}",
        summary
            .turns
            .iter()
            .map(unused)
            .collect::<Vec<_>>()
            .join(" ")
    );
    let mut waited: BTreeMap<&str, u32> = BTreeMap::new();
    for game in games {
        for (card, turns) in &game.waited {
            *waited.entry(card).or_default() += turns;
        }
    }
    let mut waited: Vec<_> = waited.into_iter().collect();
    waited.sort_by_key(|&(card, turns)| (std::cmp::Reverse(turns), card));
    println!("turns that cards waited while they could be paid:");
    for (card, turns) in waited.into_iter().take(10) {
        println!("  {turns:4}  {card}");
    }
    let Some(before) = before else { return };
    let before: Vec<GameRecord> = before.iter().map(|game| game.record.clone()).collect();
    // The deck is the same: what changed is the bot or the plan.
    let cards = DeckCards::default();
    let run = |games| PlayedRun {
        settings,
        cards: &cards,
        games,
    };
    if let Some(change) = compare(run(&before), run(&records)) {
        println!(
            "against the other: {:+.2} ± {:.2} turns over {} games ({:?})",
            change.turns.value,
            change.turns.margin.unwrap_or(f64::NAN),
            change.games,
            change.turns_difference,
        );
    }
}

fn watch(table: &GameTable, settings: &RunSettings, game: u32, why: Option<RangeInclusive<u32>>) {
    if why.is_some() {
        // The policies' reasons are only told as a trace.
        tracing_subscriber::fmt()
            .with_env_filter("phase_ai::decision_trace=debug")
            .with_target(false)
            .without_time()
            .with_ansi(false)
            .init();
    }
    let seat = tested_seat(settings, game);
    let mut session = None;
    let mut turn = 0;
    let never = AtomicBool::new(false);
    let record = table
        .play_observed(settings, game, ACTION_CAP, &never, &mut |done| {
            let state = &done.state;
            let session = session.get_or_insert_with(|| AiSession::arc_from_game(state));
            if state.turn_number != turn {
                turn = state.turn_number;
                print_board(state);
            }
            print_log(done);
            let asked = why.as_ref().is_some_and(|turns| turns.contains(&turn));
            if asked && has_my_priority(state) {
                print_choice(state, &seat, session);
            }
        })
        .expect("nobody cancels it");
    println!("END {:?}", record.ending);
}

fn print_board(state: &GameState) {
    let mine: Vec<_> = state
        .battlefield
        .iter()
        .filter_map(|id| state.objects.get(id))
        .filter(|object| object.controller == PLAYER)
        .collect();
    let is_land = |types: &[CoreType]| types.contains(&CoreType::Land);
    let (lands, rest): (Vec<_>, Vec<_>) = mine
        .into_iter()
        .partition(|object| is_land(&object.card_types.core_types));
    let names = |objects: &[&engine::game::game_object::GameObject]| {
        objects
            .iter()
            .map(|object| object.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let me = &state.players[usize::from(PLAYER.0)];
    let theirs: Vec<i32> = state
        .players
        .iter()
        .filter(|player| player.id != PLAYER)
        .map(|player| player.life)
        .collect();
    println!(
        "=== turn {} of player {} | life {} against {theirs:?} | library {} | {} lands: {} | board: {} | hand: {}",
        state.turn_number,
        state.active_player.0,
        me.life,
        me.library.len(),
        lands.len(),
        names(&lands),
        names(&rest),
        my_hand(state)
            .map(|id| name(state, id))
            .collect::<Vec<_>>()
            .join(", "),
    );
}

fn print_log(done: &AiActionResult) {
    let is_told =
        |entry: &&GameLogEntry| !matches!(entry.category, LogCategory::Mana | LogCategory::Debug);
    for entry in done.log_entries.iter().filter(is_told) {
        let text: String = entry
            .segments
            .iter()
            .map(|segment| match segment {
                LogSegment::Text(text) | LogSegment::Mana(text) | LogSegment::Keyword(text) => {
                    text.clone()
                }
                LogSegment::CardName { name, .. } => name.clone(),
                LogSegment::PlayerName { player_id, .. } => format!("P{}", player_id.0),
                LogSegment::Number(number) => number.to_string(),
                LogSegment::Zone(zone) => format!("{zone:?}"),
            })
            .collect();
        println!("  {:?}/{:?} {text}", entry.phase, entry.category);
    }
}

/// What each move is worth to the bot now, and the policies' reasons.
fn print_choice(state: &GameState, seat: &AiConfig, session: &Arc<AiSession>) {
    let decision = build_decision_context(state);
    if decision.candidates.len() < 2 {
        return;
    }
    let scored = score_candidates_for_parallel_worker(state, PLAYER, seat, Some(session));
    let mut context = AiContext::empty(&seat.weights);
    context.session = Arc::clone(session);
    context.player = PLAYER;
    println!("  ? {:?}, {} on the stack", state.phase, state.stack.len());
    for candidate in &decision.candidates {
        let score = scored
            .iter()
            .find(|(action, _)| *action == candidate.action)
            .map_or_else(|| "refused".to_string(), |(_, score)| format!("{score:.2}"));
        let action = match &candidate.action {
            GameAction::CastSpell { object_id, .. } => format!("cast {}", name(state, *object_id)),
            GameAction::PlayLand { object_id, .. } => format!("land {}", name(state, *object_id)),
            GameAction::ActivateAbility {
                source_id,
                ability_index,
                ..
            } => format!("activate {} #{ability_index}", name(state, *source_id)),
            other => format!("{other:?}").chars().take(80).collect(),
        };
        println!("    {score:>8} {action}");
        emit_trace_for_candidate(state, &decision, candidate, PLAYER, seat, &context);
    }
}
