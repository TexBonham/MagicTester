//! Runs of bot games on this computer: one run at a time, on many threads, each
//! game kept on disk as soon as it ends.
//!
//! [`Bots::stop`] closes the run before it answers. The games that are being
//! played hear of it and give up. One that hangs inside the engine doesn't, and a
//! thread can't be ended from outside: nobody waits for it, and its result, if it
//! ever comes, is thrown away.

pub mod api;
mod connect;
#[cfg(test)]
mod fake;
mod guard;
mod store;
#[cfg(test)]
mod tests;

use std::any::Any;
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use engine::game::deck_loading::{DeckList, PlayerDeckList};
use engine::types::scheduled_event::ScheduledEventRequest;
use phase_ai::game_plan::GamePlan;
use serde::{Deserialize, Serialize};
use solo_bots::plan::PlanChoices;
use solo_bots::report::{
    DeckCards, Ending, GameRecord, GameRecording, RunComparison, RunSettings, RunSummary,
    SettingsProblem, MAX_GAMES, MAX_PLAN_RULES, TURN_LIMIT,
};
use solo_bots::summary::{compare, summarize, PlayedRun};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use self::store::{GamesFile, RunId, Store, StoredRun};
use crate::serve::BUILD_FILE;

/// Goes up when a version learns rules that the one before refuses.
const PLANS: u32 = 1;

/// The part of `solo_bots::GameTable` that a run needs, which brings the deep
/// stack that the engine takes. Tests put a stand-in here, because the real one
/// needs the whole engine and all cards.
pub trait PlayGames: Send + Sync {
    fn check(&self, settings: &RunSettings) -> Result<(), SettingsProblem>;
    fn deck_cards(&self, settings: &RunSettings) -> DeckCards;
    /// For a deck that has passed [`Self::check`].
    fn suggest_plan(&self, deck: &PlayerDeckList) -> GamePlan;
    fn plan_choices(&self, deck: &PlayerDeckList, plan: &GamePlan) -> PlanChoices;
    /// `None` when it was given up, because `cancel` was set in the meantime.
    fn play(&self, settings: &RunSettings, number: u32, cancel: &AtomicBool) -> Option<GameRecord>;
    fn record(&self, settings: &RunSettings, number: u32) -> Result<GameRecording, String>;
}

/// Loads the card data. Says what is missing when it can't.
type OpenTable = Box<dyn Fn() -> Result<Arc<dyn PlayGames>, String> + Send + Sync>;

/// What the list of runs says about each one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunHeader {
    pub id: RunId,
    pub deck_name: String,
    pub opponents: u8,
    pub events: Vec<ScheduledEventRequest>,
    /// How many rules the bot was given for the deck, 0 without a plan. A run from
    /// before there were plans doesn't say.
    #[serde(default)]
    pub plan_rules: u32,
    pub games: u32,
    pub finished: u32,
    /// The finished games that neither crashed nor stalled, which are those the
    /// statistics are about.
    pub counted: u32,
    /// The own turn that ends a game without a win.
    pub turn_limit: u32,
    pub state: RunState,
    /// RFC 3339, in UTC.
    pub started: String,
    pub seconds: u64,
    /// Only while the run goes on, from its first finished game.
    pub seconds_left: Option<u64>,
    /// The build that played the games. Only the same one can play them again.
    pub build: String,
    pub typical_win: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunState {
    /// From the start until the first game begins. Never on the disk.
    LoadingCards,
    Running,
    Done,
    /// Ended before its last game: by the player, or with the program.
    Stopped,
}

impl RunState {
    fn goes_on(self) -> bool {
        match self {
            Self::LoadingCards | Self::Running => true,
            Self::Done | Self::Stopped => false,
        }
    }
}

/// What the program can do, for the page before the first run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct About {
    pub build: String,
    pub threads: usize,
    pub turn_limit: u32,
    pub max_games: u32,
    /// The kind of game plans that it takes. A version from before there were any
    /// says nothing, and would play without the plan.
    pub plans: u32,
    pub max_plan_rules: usize,
}

/// A line of the list of runs.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum ListedRun {
    Readable(RunHeader),
    /// Damaged, or kept by a version of the program that writes another format.
    /// Its folder still says when it was started.
    Unreadable {
        id: RunId,
        started: String,
        state: UnreadableState,
    },
}

/// What takes the place of a [`RunState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum UnreadableState {
    Unreadable,
}

/// A run as its page shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunResults {
    pub header: RunHeader,
    pub summary: RunSummary,
    /// By number.
    pub games: Vec<GameResult>,
}

/// A game that was played again to be watched.
#[derive(Debug, Clone, Serialize)]
pub struct Replay {
    #[serde(flatten)]
    pub recording: GameRecording,
    pub matches: Matches,
}

/// Whether the game came to the same end as the first time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Matches {
    Same,
    Different,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GameResult {
    pub number: u32,
    pub ending: Ending,
}

impl RunResults {
    fn new(header: RunHeader, summary: RunSummary, games: &[GameRecord]) -> Self {
        let mut games: Vec<GameResult> = games
            .iter()
            .map(|game| GameResult {
                number: game.number,
                ending: game.ending.clone(),
            })
            .collect();
        games.sort_unstable_by_key(|game| game.number);
        Self {
            header,
            summary,
            games,
        }
    }
}

/// A question of the page about a plan that it shows.
#[derive(Debug, Clone, Deserialize)]
pub struct DeckAndPlan {
    pub deck_list: DeckList,
    pub plan: GamePlan,
}

/// Why a request isn't carried out, as the page gets it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type")]
pub enum Refusal {
    AnotherRunIsGoingOn {
        id: RunId,
    },
    /// A run has to be stopped before it is deleted, and another copy of the
    /// program has to stop its own.
    StillRunning,
    /// Another build may play the game in another way.
    OtherBuild,
    NotFound,
    /// This version of the program can't read the run.
    Unreadable,
    NotUnderstood {
        reason: String,
    },
    /// Without it no game can be played.
    NoCardData {
        reason: String,
    },
    Failed {
        reason: String,
    },
    #[serde(untagged)]
    Settings(SettingsProblem),
}

/// A panic elsewhere must not take the runs with it: what these locks hold is
/// whole after each step.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The runs of this program and those it finds on disk.
pub struct Bots {
    build: String,
    threads: usize,
    store: Arc<Store>,
    open_table: OpenTable,
    /// Opened by the first run, to not hold up the start of the app: it takes seconds.
    table: Mutex<Option<Arc<dyn PlayGames>>>,
    /// How many runs this program has started, to tell their ids apart.
    started: AtomicU32,
    /// The last run of this program. It stays here after its end.
    latest: Mutex<Option<Arc<Run>>>,
}

impl Bots {
    /// For the app in `app`, with its card data, keeping the runs in `folder`.
    pub fn for_app(app: &Path, folder: PathBuf, threads: usize) -> Self {
        let build = AppBuild::of(app);
        let name = match &build {
            Some(build) => build.name(),
            None => env!("CARGO_PKG_VERSION").to_owned(),
        };
        let app = app.to_owned();
        let open_table = move || {
            let Some(cards) = build.as_ref().and_then(AppBuild::card_file) else {
                return Err(format!(
                    "The file {} in {} doesn't name the card data of the app.",
                    BUILD_FILE,
                    app.display()
                ));
            };
            let file = app.join(cards);
            if !file.is_file() {
                return Err(format!(
                    "There is no card data in {}: the file {cards} is missing.",
                    app.display()
                ));
            }
            connect::open_table(&file)
        };
        Self::new(name, threads, folder, Box::new(open_table))
    }

    fn new(build: String, threads: usize, folder: PathBuf, open_table: OpenTable) -> Self {
        Self {
            build,
            threads,
            store: Arc::new(Store::new(folder)),
            open_table,
            table: Mutex::new(None),
            started: AtomicU32::new(0),
            latest: Mutex::new(None),
        }
    }

    fn table(&self) -> Result<Arc<dyn PlayGames>, Refusal> {
        let mut table = locked(&self.table);
        if let Some(table) = &*table {
            return Ok(Arc::clone(table));
        }
        let opened = (self.open_table)().map_err(|reason| Refusal::NoCardData { reason })?;
        Ok(Arc::clone(table.insert(opened)))
    }

    fn latest(&self) -> Option<Arc<Run>> {
        locked(&self.latest).clone()
    }

    pub fn about(&self) -> About {
        About {
            build: self.build.clone(),
            threads: self.threads,
            turn_limit: TURN_LIMIT,
            max_games: MAX_GAMES,
            plans: PLANS,
            max_plan_rules: MAX_PLAN_RULES,
        }
    }

    pub fn runs(&self) -> Result<Vec<ListedRun>, Refusal> {
        let Some(latest) = self.latest() else {
            return self.store.list(None);
        };
        let mut runs = self.store.list(Some(&latest.id))?;
        runs.insert(0, ListedRun::Readable(latest.header()));
        Ok(runs)
    }

    /// Starts a run. The first one takes seconds, in which the cards are loaded:
    /// it is in the list from the beginning, and gone again if it is refused.
    pub fn start(&self, settings: RunSettings) -> Result<RunHeader, Refusal> {
        let run = self.reserve(settings)?;
        let begun = catch_unwind(AssertUnwindSafe(|| self.begin(&run))).unwrap_or_else(|panic| {
            Err(Refusal::Failed {
                reason: words_of(&*panic),
            })
        });
        if begun.is_err() {
            let mut latest = locked(&self.latest);
            if latest
                .as_ref()
                .is_some_and(|run_there| Arc::ptr_eq(run_there, &run))
            {
                *latest = None;
            }
        }
        begun
    }

    /// Makes this the run that goes on, if there is no other.
    fn reserve(&self, settings: RunSettings) -> Result<Arc<Run>, Refusal> {
        let mut latest = locked(&self.latest);
        if let Some(run) = latest.as_ref().filter(|run| run.goes_on()) {
            return Err(Refusal::AnotherRunIsGoingOn { id: run.id.clone() });
        }
        let count = self.started.fetch_add(1, Ordering::Relaxed) + 1;
        let run = Arc::new(Run::new(&self.store, &self.build, settings, count));
        *latest = Some(Arc::clone(&run));
        Ok(run)
    }

    fn begin(&self, run: &Arc<Run>) -> Result<RunHeader, Refusal> {
        let table = self.table()?;
        table.check(&run.settings).map_err(Refusal::Settings)?;
        let failed = |error: io::Error| Refusal::Failed {
            reason: format!(
                "The run can't be started in {}: {error}",
                self.store.folder().display()
            ),
        };
        let cards = table.deck_cards(&run.settings);
        run.begin(cards).map_err(failed)?;
        let header = run.header();
        for _ in 0..self.threads.min(run.settings.games as usize) {
            let (player, table) = (Arc::clone(run), Arc::clone(&table));
            let started = thread::Builder::new().spawn(move || player.play_games(&*table));
            if let Err(error) = started {
                run.stop();
                let _ = self.store.delete(&run.id);
                return Err(failed(error));
            }
        }
        Ok(header)
    }

    pub fn results(&self, id: &RunId) -> Result<RunResults, Refusal> {
        if let Some(run) = self.latest().filter(|run| run.id == *id) {
            return run.results();
        }
        let StoredRun {
            header, settings, ..
        } = self.store.run(id)?;
        let games = self.store.games(id)?;
        let summary = statistics(&games, &settings.plan)?;
        Ok(RunResults::new(header, summary, &games))
    }

    /// Ends the run with the games that are finished. One that has ended stays as it is.
    pub fn stop(&self, id: &RunId) -> Result<RunHeader, Refusal> {
        if let Some(run) = self.latest().filter(|run| run.id == *id) {
            return Ok(run.stop());
        }
        let header = self.store.run(id)?.header;
        if header.state.goes_on() {
            return Err(Refusal::StillRunning);
        }
        Ok(header)
    }

    pub fn delete(&self, id: &RunId) -> Result<(), Refusal> {
        let mut latest = locked(&self.latest);
        let Some(run) = latest.as_ref().filter(|run| run.id == *id) else {
            return self.store.delete(id);
        };
        if run.goes_on() {
            return Err(Refusal::StillRunning);
        }
        match self.store.delete(id) {
            // It could never be written, and is gone with the memory of it.
            Ok(()) | Err(Refusal::NotFound) => *latest = None,
            Err(refusal) => return Err(refusal),
        }
        Ok(())
    }

    /// Plays a finished game again, as a recording.
    pub fn replay(&self, id: &RunId, number: u32) -> Result<Replay, Refusal> {
        let run = self.store.stored(id)?;
        if run.header.build != self.build {
            return Err(Refusal::OtherBuild);
        }
        let games = self.store.games(id)?;
        let first = games.iter().find(|game| game.number == number);
        let first = first.ok_or(Refusal::NotFound)?;
        let recording = self
            .table()?
            .record(&run.settings, number)
            .map_err(|reason| Refusal::Failed { reason })?;
        let end = |game: &GameRecord| (game.ending.clone(), game.own_turns);
        let matches = if end(first) == end(&recording.record) {
            Matches::Same
        } else {
            Matches::Different
        };
        Ok(Replay { recording, matches })
    }

    /// A first draft of a plan for the player's deck in `deck_list`, or why a run
    /// with it couldn't start.
    pub fn suggest_plan(&self, deck_list: DeckList) -> Result<GamePlan, Refusal> {
        let settings = RunSettings {
            deck_name: String::new(),
            deck_list,
            games: 1,
            plan: GamePlan::default(),
        };
        let table = self.table()?;
        table.check(&settings).map_err(Refusal::Settings)?;
        Ok(table.suggest_plan(&settings.deck_list.player))
    }

    /// What the rules of a plan for the player's deck can name, and what they name in
    /// vain. A deck that no run can start with has an answer too, as its plan can be
    /// changed before the deck is put right.
    pub fn plan_choices(&self, asked: &DeckAndPlan) -> Result<PlanChoices, Refusal> {
        let table = self.table()?;
        Ok(table.plan_choices(&asked.deck_list.player, &asked.plan))
    }

    pub fn compare(&self, first: &RunId, second: &RunId) -> Result<RunComparison, Refusal> {
        let read = |id| Ok((self.store.stored(id)?, self.store.games(id)?));
        let (first, second) = (read(first)?, read(second)?);
        let [first, second] = [&first, &second].map(|(run, games)| PlayedRun {
            settings: &run.settings,
            cards: &run.cards,
            games,
        });
        compare(first, second).ok_or(Refusal::NotFound)
    }
}

/// What the app's own build writes about it (`buildManifest` in `client/vite.config.ts`).
#[derive(Deserialize)]
struct AppBuild {
    build: String,
    /// The address from which the app loads its card data.
    #[serde(default)]
    cards: Option<String>,
}

impl AppBuild {
    fn of(app: &Path) -> Option<Self> {
        serde_json::from_slice(&fs::read(app.join(BUILD_FILE)).ok()?).ok()
    }

    /// The card file, when the app has it in its own folder.
    fn card_file(&self) -> Option<&str> {
        self.cards.as_deref()?.strip_prefix('/')
    }

    /// Names what decides how a game goes: the program, which is built with the
    /// app, and the card data, whose file has its checksum in the name.
    fn name(&self) -> String {
        let build = &self.build;
        let checksum = self
            .card_file()
            .and_then(|file| file.strip_prefix("card-data-")?.strip_suffix(".json"));
        match checksum {
            Some(checksum) => format!("{build}-{checksum}"),
            None => build.clone(),
        }
    }
}

/// A run that this program has started.
struct Run {
    id: RunId,
    settings: Arc<RunSettings>,
    store: Arc<Store>,
    progress: Mutex<Progress>,
    /// Set with the end of the run: the games that are being played are given up.
    ended: AtomicBool,
}

struct Progress {
    /// Its header is complete once the run has ended. Until then
    /// [`Self::header`] fills in the rest.
    stored: StoredRun,
    /// The next game to be played.
    next: u32,
    games: Vec<GameRecord>,
    /// From the first game to the end of the run.
    playing: Option<Playing>,
}

struct Playing {
    file: GamesFile,
    since: Instant,
}

impl Run {
    /// A run whose cards are still to be loaded. It isn't on the disk yet.
    fn new(store: &Arc<Store>, build: &str, settings: RunSettings, count: u32) -> Self {
        let started = OffsetDateTime::now_utc().truncate_to_second();
        let deck_list = &settings.deck_list;
        let header = RunHeader {
            id: store.new_id(started, count),
            deck_name: settings.deck_name.clone(),
            opponents: u8::try_from(1 + deck_list.ai_decks.len()).unwrap_or(u8::MAX),
            events: deck_list.scheduled_events.clone(),
            plan_rules: self::count(settings.plan.rules.len()),
            games: settings.games,
            finished: 0,
            counted: 0,
            turn_limit: TURN_LIMIT,
            state: RunState::LoadingCards,
            started: started.format(&Rfc3339).expect("the year has four digits"),
            seconds: 0,
            seconds_left: None,
            build: build.to_owned(),
            typical_win: None,
        };
        let settings = Arc::new(settings);
        Self {
            id: header.id.clone(),
            settings: Arc::clone(&settings),
            store: Arc::clone(store),
            progress: Mutex::new(Progress {
                stored: StoredRun::new(header, settings),
                next: 1,
                games: Vec::new(),
                playing: None,
            }),
            ended: AtomicBool::new(false),
        }
    }

    /// Puts the run on the disk and lets its games begin, unless it was stopped
    /// while the cards were loaded.
    fn begin(&self, cards: DeckCards) -> io::Result<()> {
        let mut progress = locked(&self.progress);
        if progress.stored.header.state.goes_on() {
            let mut stored = progress.stored.clone();
            stored.header.state = RunState::Running;
            stored.cards = cards;
            let file = self.store.create(&stored)?;
            progress.stored = stored;
            progress.playing = Some(Playing {
                file,
                since: Instant::now(),
            });
        }
        Ok(())
    }

    /// What each thread of the run does.
    fn play_games(&self, table: &dyn PlayGames) {
        while let Some(number) = self.take_number() {
            let played = || table.play(&self.settings, number, &self.ended);
            match catch_unwind(AssertUnwindSafe(played)) {
                Ok(Some(game)) => self.hand_in(game),
                // Given up, because the run has ended.
                Ok(None) => {}
                Err(panic) => self.hand_in(crashed(number, &*panic)),
            }
        }
    }

    fn take_number(&self) -> Option<u32> {
        let mut progress = locked(&self.progress);
        let number = progress.next;
        if progress.playing.is_none() || number > self.settings.games {
            return None;
        }
        progress.next += 1;
        Some(number)
    }

    fn hand_in(&self, game: GameRecord) {
        let mut progress = locked(&self.progress);
        // The run ended while this game was played: its result comes too late.
        let Some(playing) = &mut progress.playing else {
            return;
        };
        if let Err(error) = playing.file.add(&game) {
            tell(format!(
                "A run was stopped, because its games can't be kept: {error}"
            ));
            self.end(&mut progress, RunState::Stopped);
            return;
        }
        progress.games.push(game);
        progress.stored.header.finished += 1;
        if progress.stored.header.finished == self.settings.games {
            self.end(&mut progress, RunState::Done);
        }
    }

    fn goes_on(&self) -> bool {
        locked(&self.progress).stored.header.state.goes_on()
    }

    fn stop(&self) -> RunHeader {
        let mut progress = locked(&self.progress);
        if progress.stored.header.state.goes_on() {
            self.end(&mut progress, RunState::Stopped);
        }
        progress.stored.header.clone()
    }

    fn end(&self, progress: &mut Progress, state: RunState) {
        progress.stored.header = RunHeader {
            state,
            seconds_left: None,
            ..progress.header(typical_win(&progress.games))
        };
        self.ended.store(true, Ordering::Relaxed);
        let kept = match progress.playing {
            Some(_) => self.store.save(&progress.stored),
            // It was stopped while the cards were loaded.
            None => self.store.create(&progress.stored).map(drop),
        };
        // Only now, with its last header on the disk, another copy may have it.
        progress.playing = None;
        // If this fails, `Store::run` works the end out from the games.
        if let Err(error) = kept {
            tell(format!("The end of a run can't be kept: {error}"));
        }
    }

    fn header(&self) -> RunHeader {
        let progress = locked(&self.progress);
        match progress.playing {
            Some(_) => progress.header(typical_win(&progress.games)),
            None => progress.stored.header.clone(),
        }
    }

    fn results(&self) -> Result<RunResults, Refusal> {
        let progress = locked(&self.progress);
        let summary = statistics(&progress.games, &self.settings.plan)?;
        let header = progress.header(summary.typical_win);
        Ok(RunResults::new(header, summary, &progress.games))
    }
}

impl Progress {
    fn header(&self, typical_win: Option<u32>) -> RunHeader {
        let header = self.stored.header.clone();
        let Some(playing) = &self.playing else {
            return header;
        };
        let time = playing.since.elapsed();
        RunHeader {
            counted: counted(&self.games),
            seconds: time.as_secs(),
            seconds_left: seconds_left(time, header.finished, header.games),
            typical_win,
            ..header
        }
    }
}

/// Writes to the program's window, without waiting for it: a click into a Windows
/// console holds up whoever prints there until a key is pressed.
fn tell(message: String) {
    // Without a thread to spare the message is lost, and nothing else.
    let _ = thread::Builder::new().spawn(move || eprintln!("{message}"));
}

/// What `solo_bots` works out of the games. A mistake there may cost the results
/// of a run, but not its end nor its place in the list.
fn statistics(games: &[GameRecord], plan: &GamePlan) -> Result<RunSummary, Refusal> {
    catch_unwind(|| summarize(games, plan)).map_err(|panic| Refusal::Failed {
        reason: words_of(&*panic),
    })
}

/// Whatever the plan was: it only explains why cards stayed in hand.
fn typical_win(games: &[GameRecord]) -> Option<u32> {
    statistics(games, &GamePlan::default()).ok()?.typical_win
}

/// The games that the statistics are about.
fn counted(games: &[GameRecord]) -> u32 {
    let counts = |game: &&GameRecord| match game.ending {
        Ending::Won { .. } | Ending::LostToOwnCards { .. } | Ending::TurnLimit => true,
        Ending::Stalled { .. } | Ending::Crashed { .. } => false,
    };
    count(games.iter().filter(counts).count())
}

/// Neither the games of a run nor the rules of a plan come near the largest number.
fn count(games: usize) -> u32 {
    u32::try_from(games).unwrap_or(u32::MAX)
}

/// If the other games take as long as those that are finished.
fn seconds_left(time: Duration, finished: u32, games: u32) -> Option<u64> {
    let left = f64::from(games.checked_sub(finished)?);
    (finished > 0).then(|| (time.as_secs_f64() / f64::from(finished) * left).ceil() as u64)
}

/// `solo_bots` catches what goes wrong in a game. If something gets past it,
/// one game is lost and not a thread, without which the run would never end.
fn crashed(number: u32, panic: &(dyn Any + Send)) -> GameRecord {
    GameRecord {
        number,
        ending: Ending::Crashed {
            message: words_of(panic),
        },
        own_turns: 0,
        turns: Vec::new(),
        damage: BTreeMap::new(),
        cards: Vec::new(),
    }
}

/// What a panic said.
fn words_of(panic: &(dyn Any + Send)) -> String {
    panic
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| panic.downcast_ref::<&str>().map(|text| (*text).to_owned()))
        .unwrap_or_else(|| "no message".to_owned())
}
