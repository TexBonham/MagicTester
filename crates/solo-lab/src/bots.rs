//! Runs of bot games on this computer: one run at a time, on many threads, each
//! game kept on disk as soon as it ends.
//!
//! A game can't be stopped from outside. So [`Bots::stop`] closes the run at
//! once: the threads leave after the game they are in, and its result, if it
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
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use engine::types::scheduled_event::ScheduledEventRequest;
use serde::{Deserialize, Serialize};
use solo_bots::report::{
    Ending, GameRecord, RunComparison, RunSettings, RunSummary, SettingsProblem, MAX_GAMES,
    TURN_LIMIT,
};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use self::connect::{compare, summarize, GameRecording};
use self::store::{GamesFile, RunId, Store, StoredRun};
use crate::serve::BUILD_FILE;

/// The part of `solo_bots::GameTable` that a run needs, which brings the deep
/// stack that the engine takes. Tests put a stand-in here, because the real one
/// needs the whole engine and all cards.
pub trait PlayGames: Send + Sync {
    fn check(&self, settings: &RunSettings) -> Result<(), SettingsProblem>;
    fn play(&self, settings: &RunSettings, number: u32) -> GameRecord;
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
}

/// A run as its page shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunResults {
    pub header: RunHeader,
    pub summary: RunSummary,
    /// By number.
    pub games: Vec<GameResult>,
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

/// Why a request isn't carried out, as the page gets it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type")]
pub enum Refusal {
    AnotherRunIsGoingOn {
        id: RunId,
    },
    /// A run has to be stopped before it is deleted.
    StillRunning,
    /// Another build may play the game in another way.
    OtherBuild,
    NotFound,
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

/// What was read of a run, or that there is no such run.
fn found<T>(read: io::Result<T>) -> Result<T, Refusal> {
    read.map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => Refusal::NotFound,
        _ => Refusal::Failed {
            reason: error.to_string(),
        },
    })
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
    folder: PathBuf,
    /// Opened by the first request, to not hold up the start of the app.
    store: OnceLock<Store>,
    open_table: OpenTable,
    /// Opened by the first run, for the same reason: it takes seconds.
    table: Mutex<Option<Arc<dyn PlayGames>>>,
    /// How many runs this program has started, to tell their ids apart.
    started: AtomicU32,
    /// The last run of this program. It stays here after its end.
    latest: Mutex<Option<Arc<Run>>>,
}

impl Bots {
    /// For the app in `app`, with its card data, keeping the runs in `folder`.
    pub fn for_app(app: &Path, folder: PathBuf, threads: usize) -> Self {
        let cards = CardData::find(app);
        let build = build_of(app, cards.as_ref());
        let missing = format!(
            "There is no card data in {}: the file card-data-<checksum>.json is missing.",
            app.display()
        );
        let open_table = move || match &cards {
            Some(cards) => connect::open_table(&cards.path),
            None => Err(missing.clone()),
        };
        Self::new(build, threads, folder, Box::new(open_table))
    }

    fn new(build: String, threads: usize, folder: PathBuf, open_table: OpenTable) -> Self {
        Self {
            build,
            threads,
            folder,
            store: OnceLock::new(),
            open_table,
            table: Mutex::new(None),
            started: AtomicU32::new(0),
            latest: Mutex::new(None),
        }
    }

    fn store(&self) -> &Store {
        self.store.get_or_init(|| Store::open(self.folder.clone()))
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
        }
    }

    pub fn runs(&self) -> Result<Vec<RunHeader>, Refusal> {
        let mut runs = found(self.store().list())?;
        // What the disk says about it is from its start.
        if let Some(latest) = self.latest() {
            runs.retain(|run| run.id != latest.id);
            runs.insert(0, latest.header());
        }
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
        let run = Arc::new(Run::new(self.store(), &self.build, settings, count));
        *latest = Some(Arc::clone(&run));
        Ok(run)
    }

    fn begin(&self, run: &Arc<Run>) -> Result<RunHeader, Refusal> {
        let table = self.table()?;
        table.check(&run.settings).map_err(Refusal::Settings)?;
        let failed = |error: io::Error| Refusal::Failed {
            reason: format!(
                "The run can't be started in {}: {error}",
                self.folder.display()
            ),
        };
        run.begin().map_err(failed)?;
        let header = run.header();
        for _ in 0..self.threads.min(run.settings.games as usize) {
            let (player, table) = (Arc::clone(run), Arc::clone(&table));
            let started = thread::Builder::new().spawn(move || player.play_games(&*table));
            if let Err(error) = started {
                run.stop();
                return Err(failed(error));
            }
        }
        Ok(header)
    }

    pub fn results(&self, id: &RunId) -> Result<RunResults, Refusal> {
        if let Some(run) = self.latest().filter(|run| run.id == *id) {
            return Ok(run.results());
        }
        let header = found(self.store().run(id))?.header;
        let games = found(self.store().games(id))?;
        Ok(RunResults::new(header, summarize(&games), &games))
    }

    /// Ends the run with the games that are finished. One that has ended stays as it is.
    pub fn stop(&self, id: &RunId) -> Result<RunHeader, Refusal> {
        match self.latest().filter(|run| run.id == *id) {
            Some(run) => Ok(run.stop()),
            None => found(self.store().run(id)).map(|run| run.header),
        }
    }

    pub fn delete(&self, id: &RunId) -> Result<(), Refusal> {
        let mut latest = locked(&self.latest);
        if let Some(run) = latest.as_ref().filter(|run| run.id == *id) {
            if run.goes_on() {
                return Err(Refusal::StillRunning);
            }
            *latest = None;
        }
        found(self.store().delete(id))
    }

    /// Plays a game again, as a recording.
    pub fn replay(&self, id: &RunId, number: u32) -> Result<GameRecording, Refusal> {
        let run = found(self.store().run(id))?;
        if run.header.build != self.build {
            return Err(Refusal::OtherBuild);
        }
        if !(1..=run.header.games).contains(&number) {
            return Err(Refusal::NotFound);
        }
        self.table()?
            .record(&run.settings, number)
            .map_err(|reason| Refusal::Failed { reason })
    }

    pub fn compare(&self, first: &RunId, second: &RunId) -> Result<RunComparison, Refusal> {
        let games = |id| found(self.store().games(id));
        compare(&games(first)?, &games(second)?).ok_or(Refusal::NotFound)
    }
}

/// The card data in the folder of the app.
struct CardData {
    path: PathBuf,
    /// The part of its name that says what is in it.
    checksum: String,
}

impl CardData {
    /// An app that was unzipped over an older one has two of them. The later one is its own.
    fn find(app: &Path) -> Option<Self> {
        let files = fs::read_dir(app).ok()?.filter_map(Result::ok);
        files
            .filter_map(|file| {
                let name = file.file_name().into_string().ok()?;
                let checksum = name.strip_prefix("card-data-")?.strip_suffix(".json")?;
                let is_checksum =
                    checksum.len() == 16 && checksum.bytes().all(|byte| byte.is_ascii_hexdigit());
                let changed = file.metadata().ok()?.modified().ok()?;
                is_checksum.then(|| {
                    let checksum = checksum.to_owned();
                    let path = file.path();
                    (changed, Self { path, checksum })
                })
            })
            .max_by_key(|(changed, _)| *changed)
            .map(|(_, cards)| cards)
    }
}

/// Names what decides how a game goes: the program, which is built with the app, and the card data.
fn build_of(app: &Path, cards: Option<&CardData>) -> String {
    #[derive(Deserialize)]
    struct BuildFile {
        build: String,
    }
    let named = fs::read(app.join(BUILD_FILE))
        .ok()
        .and_then(|file| serde_json::from_slice::<BuildFile>(&file).ok());
    let build = named.map_or_else(|| env!("CARGO_PKG_VERSION").to_owned(), |file| file.build);
    match cards {
        Some(cards) => format!("{build}-{}", cards.checksum),
        None => build,
    }
}

/// A run that this program has started.
struct Run {
    id: RunId,
    settings: Arc<RunSettings>,
    store: Store,
    progress: Mutex<Progress>,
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
    fn new(store: &Store, build: &str, settings: RunSettings, count: u32) -> Self {
        let started = OffsetDateTime::now_utc().truncate_to_second();
        let deck_list = &settings.deck_list;
        let header = RunHeader {
            id: store.new_id(started, count),
            deck_name: settings.deck_name.clone(),
            opponents: u8::try_from(1 + deck_list.ai_decks.len()).unwrap_or(u8::MAX),
            events: deck_list.scheduled_events.clone(),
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
            store: store.clone(),
            progress: Mutex::new(Progress {
                stored: StoredRun { header, settings },
                next: 1,
                games: Vec::new(),
                playing: None,
            }),
        }
    }

    /// Puts the run on the disk and lets its games begin, unless it was stopped
    /// while the cards were loaded.
    fn begin(&self) -> io::Result<()> {
        let mut progress = locked(&self.progress);
        let goes_on = progress.stored.header.state.goes_on();
        if goes_on {
            progress.stored.header.state = RunState::Running;
        }
        let file = self.store.create(&progress.stored)?;
        progress.playing = goes_on.then(|| Playing {
            file,
            since: Instant::now(),
        });
        Ok(())
    }

    /// What each thread of the run does.
    fn play_games(&self, table: &dyn PlayGames) {
        while let Some(number) = self.take_number() {
            let game = catch_unwind(AssertUnwindSafe(|| table.play(&self.settings, number)))
                .unwrap_or_else(|panic| crashed(number, &*panic));
            self.hand_in(game);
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
            eprintln!("A run was stopped, because its games can't be kept: {error}");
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
            ..progress.header(&summarize(&progress.games))
        };
        // A run that never played gets to the disk in `begin`.
        if progress.playing.take().is_some() {
            // If this fails, the next start of the program closes the run from its games.
            if let Err(error) = self.store.save(&progress.stored) {
                eprintln!("The end of a run can't be kept: {error}");
            }
        }
    }

    fn header(&self) -> RunHeader {
        let progress = locked(&self.progress);
        match progress.playing {
            Some(_) => progress.header(&summarize(&progress.games)),
            None => progress.stored.header.clone(),
        }
    }

    fn results(&self) -> RunResults {
        let progress = locked(&self.progress);
        let summary = summarize(&progress.games);
        RunResults::new(progress.header(&summary), summary, &progress.games)
    }
}

impl Progress {
    fn header(&self, summary: &RunSummary) -> RunHeader {
        let header = self.stored.header.clone();
        let Some(playing) = &self.playing else {
            return header;
        };
        let time = playing.since.elapsed();
        RunHeader {
            counted: counted(summary),
            seconds: time.as_secs(),
            seconds_left: seconds_left(time, header.finished, header.games),
            typical_win: summary.typical_win,
            ..header
        }
    }
}

/// The games that the statistics are about.
fn counted(summary: &RunSummary) -> u32 {
    let without_an_end = summary.stalled.len() + summary.crashed.len();
    summary
        .games
        .saturating_sub(u32::try_from(without_an_end).unwrap_or(u32::MAX))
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
