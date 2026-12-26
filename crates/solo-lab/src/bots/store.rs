//! The runs on disk. A run is a folder, named by its id, with `run.json` (its
//! header and settings), `games.jsonl` (one finished game per line) and `lock`
//! (empty, and locked while the run goes on).

use std::collections::HashSet;
use std::fs::{self, File, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use solo_bots::report::{GameRecord, RunSettings};
use time::OffsetDateTime;

use super::{
    count, counted, locked, typical_win, ListedRun, Refusal, RunHeader, RunState, UnreadableState,
};

/// Of `run.json` and `games.jsonl` together. It goes up with every change that
/// makes a version of the program misread the files of another.
const FORMAT: u32 = 1;

const RUN_FILE: &str = "run.json";
/// Becomes `run.json` when it is complete.
const NEW_RUN_FILE: &str = "run.json.new";
const GAMES_FILE: &str = "games.jsonl";
/// Not `games.jsonl` itself: on Windows nobody else can read a locked file.
const LOCK_FILE: &str = "lock";

/// Names a run and its folder: digits and dashes only, so it can't lead out of
/// the folder of the runs.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RunId(String);

impl RunId {
    /// Named after its start, so that ids sort by age.
    fn new(started: OffsetDateTime, count: u32) -> Self {
        let (year, month, day) = started.to_calendar_date();
        let (hour, minute, second) = started.to_hms();
        let month = u8::from(month);
        Self(format!(
            "{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}-{count:02}"
        ))
    }

    /// The start as RFC 3339, for a run of which nothing else is known. `None`
    /// for an id that this program doesn't give.
    fn started(&self) -> Option<String> {
        let mut parts = self.0.splitn(3, '-');
        let (day, time, _count) = (parts.next()?, parts.next()?, parts.next()?);
        let [year, month, day] = [day.get(..4)?, day.get(4..6)?, day.get(6..8)?];
        let [hour, minute, second] = [time.get(..2)?, time.get(2..4)?, time.get(4..6)?];
        Some(format!("{year}-{month}-{day}T{hour}:{minute}:{second}Z"))
    }
}

impl TryFrom<String> for RunId {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let valid = |byte: u8| byte.is_ascii_digit() || byte == b'-';
        if !text.is_empty() && text.bytes().all(valid) {
            Ok(Self(text))
        } else {
            Err("the id of a run has only digits and dashes")
        }
    }
}

impl From<RunId> for String {
    fn from(id: RunId) -> Self {
        id.0
    }
}

/// `run.json`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredRun {
    format: u32,
    pub header: RunHeader,
    pub settings: Arc<RunSettings>,
    /// The tested deck by the cards' own names, so that two runs can be compared
    /// without the card data. Empty for a run that was stopped before it was loaded.
    pub cards: Vec<String>,
}

impl StoredRun {
    pub fn new(header: RunHeader, settings: Arc<RunSettings>) -> Self {
        Self {
            format: FORMAT,
            header,
            settings,
            cards: Vec::new(),
        }
    }
}

/// The files of a run that goes on. Until this is dropped, no other copy of the
/// program takes the run for one that was cut off.
#[derive(Debug)]
pub struct GamesFile {
    games: File,
    lock: File,
}

impl GamesFile {
    /// Hands the whole line to the system at once, so that a finished game
    /// outlives the program.
    pub fn add(&mut self, game: &GameRecord) -> io::Result<()> {
        let mut line = serde_json::to_vec(game)?;
        line.push(b'\n');
        self.games.write_all(&line)
    }
}

impl Drop for GamesFile {
    fn drop(&mut self) {
        // Windows takes its time to unlock a file that is only closed.
        let _ = self.lock.unlock();
    }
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

#[derive(Debug)]
pub struct Store {
    folder: PathBuf,
    /// Held while the files of a run that has ended are changed.
    changing: Mutex<()>,
    /// The ended runs whose games were read once. They don't change any more.
    readable: Mutex<HashSet<RunId>>,
}

impl Store {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            changing: Mutex::new(()),
            readable: Mutex::new(HashSet::new()),
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// An id that no run on the disk has, for a run that is the `count`th of this program.
    pub fn new_id(&self, started: OffsetDateTime, count: u32) -> RunId {
        (count..)
            .map(|count| RunId::new(started, count))
            .find(|id| !self.folder_of(id).exists())
            .expect("a second has fewer runs than there are numbers")
    }

    /// Makes the folder of a new run and its files, or leaves nothing of it.
    pub fn create(&self, run: &StoredRun) -> io::Result<GamesFile> {
        let folder = self.folder_of(&run.header.id);
        fs::create_dir_all(&self.folder)?;
        fs::create_dir(&folder)?;
        let files = self.create_files(&folder, run);
        if files.is_err() {
            clear(&folder);
        }
        files
    }

    /// `run.json` comes last: with it the folder is a run, and by then it is locked.
    fn create_files(&self, folder: &Path, run: &StoredRun) -> io::Result<GamesFile> {
        let games = File::create_new(folder.join(GAMES_FILE))?;
        let lock = File::create_new(folder.join(LOCK_FILE))?;
        // A disk that knows no locks keeps runs all the same.
        let _ = lock.try_lock();
        self.save(run)?;
        Ok(GamesFile { games, lock })
    }

    /// Replaces `run.json` in one step, so that there is always a whole one.
    pub fn save(&self, run: &StoredRun) -> io::Result<()> {
        let folder = self.folder_of(&run.header.id);
        let new = folder.join(NEW_RUN_FILE);
        let mut file = File::create(&new)?;
        file.write_all(&serde_json::to_vec(run)?)?;
        file.sync_all()?;
        drop(file);
        fs::rename(new, folder.join(RUN_FILE))
    }

    /// The runs, newest first, without the one that the caller knows better. A
    /// folder without a `run.json` isn't one.
    pub fn list(&self, except: Option<&RunId>) -> Result<Vec<ListedRun>, Refusal> {
        let folders = match found(fs::read_dir(&self.folder)) {
            Ok(folders) => folders,
            Err(Refusal::NotFound) => return Ok(Vec::new()),
            Err(refusal) => return Err(refusal),
        };
        let mut ids: Vec<RunId> = folders
            .filter_map(|folder| {
                let name = folder.ok()?.file_name().into_string().ok()?;
                RunId::try_from(name).ok()
            })
            .filter(|id| Some(id) != except)
            .collect();
        ids.sort_unstable_by(|a, b| b.cmp(a));
        let listed = |id: RunId| match self.run(&id) {
            Ok(run) => Some(ListedRun::Readable(run.header)),
            Err(Refusal::Unreadable) => Some(ListedRun::Unreadable {
                started: id.started()?,
                id,
                state: UnreadableState::Unreadable,
            }),
            // It was deleted, or something holds its files just now: the next
            // list has it again.
            Err(_) => None,
        };
        Ok(ids.into_iter().filter_map(listed).collect())
    }

    /// A run with its header as it is now. Only one that is really going on, in
    /// another copy of the program, says so: if `run.json` says it of any other,
    /// the program was killed or couldn't write the end, and the header is worked
    /// out from the games.
    pub fn run(&self, id: &RunId) -> Result<StoredRun, Refusal> {
        let mut run = self.stored(id)?;
        if run.header.state.goes_on() && self.is_played(id) {
            self.count_games(&mut run)?;
        } else if run.header.state.goes_on() {
            let _one_at_a_time = locked(&self.changing);
            // It may have ended since it was read.
            run = self.stored(id)?;
            if run.header.state.goes_on() {
                self.count_games(&mut run)?;
                run.header.state = if run.header.finished == run.header.games {
                    RunState::Done
                } else {
                    RunState::Stopped
                };
                // If it can't be kept, it is worked out again the next time.
                let _ = self.save(&run);
            }
        }
        // A header mustn't promise games that nobody can read.
        if !run.header.state.goes_on() && !locked(&self.readable).contains(id) {
            self.games(id)?;
            locked(&self.readable).insert(id.clone());
        }
        Ok(run)
    }

    /// What `run.json` says. Of a run that goes on, that is from its start.
    pub fn stored(&self, id: &RunId) -> Result<StoredRun, Refusal> {
        #[derive(Deserialize)]
        struct Format {
            format: u32,
        }
        let text = found(fs::read(self.folder_of(id).join(RUN_FILE)))?;
        let mut run = serde_json::from_slice(&text)
            .ok()
            .filter(|found: &Format| found.format == FORMAT)
            .and_then(|_| serde_json::from_slice::<StoredRun>(&text).ok())
            .ok_or(Refusal::Unreadable)?;
        run.header.id = id.clone();
        Ok(run)
    }

    /// Whether another copy of the program plays this run at this moment. One
    /// that was killed has lost its lock.
    fn is_played(&self, id: &RunId) -> bool {
        File::open(self.folder_of(id).join(LOCK_FILE))
            .is_ok_and(|lock| matches!(lock.try_lock_shared(), Err(TryLockError::WouldBlock)))
    }

    fn count_games(&self, run: &mut StoredRun) -> Result<(), Refusal> {
        let games = self.games(&run.header.id)?;
        run.header.finished = count(games.len());
        run.header.counted = counted(&games);
        run.header.typical_win = typical_win(&games);
        // `run.json` was written at the start and the other file after each game.
        let folder = self.folder_of(&run.header.id);
        let written = |file| fs::metadata(folder.join(file)).and_then(|file| file.modified());
        if let (Ok(start), Ok(end)) = (written(RUN_FILE), written(GAMES_FILE)) {
            run.header.seconds = end.duration_since(start).map_or(0, |time| time.as_secs());
        }
        Ok(())
    }

    /// The finished games of a run, in the order they ended. When the program is
    /// killed while it writes one, that line is cut off and the game doesn't count.
    /// It is the last one then: any other was written as a whole.
    pub fn games(&self, id: &RunId) -> Result<Vec<GameRecord>, Refusal> {
        self.stored(id)?;
        let lines = match found(fs::read(self.folder_of(id).join(GAMES_FILE))) {
            Err(Refusal::NotFound) => return Err(Refusal::Unreadable),
            lines => lines?,
        };
        let mut lines = lines.split(|byte| *byte == b'\n');
        let last = lines.next_back().unwrap_or_default();
        let read = |line| serde_json::from_slice::<GameRecord>(line);
        let whole: Result<Vec<GameRecord>, _> = lines.map(read).collect();
        let mut games = whole.map_err(|_| Refusal::Unreadable)?;
        games.extend(read(last));
        let mut numbers = HashSet::new();
        games.retain(|game| numbers.insert(game.number));
        Ok(games)
    }

    /// Without its `run.json` it is no run any more, even if something else stays.
    pub fn delete(&self, id: &RunId) -> Result<(), Refusal> {
        let _one_at_a_time = locked(&self.changing);
        if self.is_played(id) {
            return Err(Refusal::StillRunning);
        }
        let folder = self.folder_of(id);
        found(fs::remove_file(folder.join(RUN_FILE)))?;
        clear(&folder);
        Ok(())
    }

    fn folder_of(&self, id: &RunId) -> PathBuf {
        self.folder.join(&id.0)
    }
}

/// Removes what this program writes for a run and nothing else, as far as it can.
fn clear(folder: &Path) {
    for file in [RUN_FILE, NEW_RUN_FILE, GAMES_FILE, LOCK_FILE] {
        let _ = fs::remove_file(folder.join(file));
    }
    let _ = fs::remove_dir(folder);
}
