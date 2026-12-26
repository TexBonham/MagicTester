//! The runs on disk. A run is a folder, named by its id, with `run.json` (its
//! header and settings) and `games.jsonl` (one finished game per line).

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use solo_bots::report::{GameRecord, RunSettings};
use time::OffsetDateTime;

use super::connect::summarize;
use super::{counted, RunHeader, RunState};

const RUN_FILE: &str = "run.json";
/// Becomes `run.json` when it is complete.
const NEW_RUN_FILE: &str = "run.json.new";
const GAMES_FILE: &str = "games.jsonl";

/// Names a run and its folder: digits and dashes only, so it can't lead out of
/// the folder of the runs.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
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
    pub header: RunHeader,
    pub settings: Arc<RunSettings>,
}

/// The `games.jsonl` of a run that goes on.
#[derive(Debug)]
pub struct GamesFile(File);

impl GamesFile {
    /// Hands the whole line to the system at once, so that a finished game
    /// outlives the program.
    pub fn add(&mut self, game: &GameRecord) -> io::Result<()> {
        let mut line = serde_json::to_vec(game)?;
        line.push(b'\n');
        self.0.write_all(&line)
    }
}

#[derive(Debug, Clone)]
pub struct Store {
    folder: PathBuf,
}

impl Store {
    /// The runs in `folder`. One that was going on when the program ended is
    /// closed here, with the games it had finished.
    pub fn open(folder: PathBuf) -> Self {
        let store = Self { folder };
        for header in store.list().unwrap_or_default() {
            if header.state.goes_on() {
                if let Err(error) = store.close(&header.id) {
                    let folder = store.folder_of(&header.id);
                    eprintln!("A run in {} can't be closed: {error}", folder.display());
                }
            }
        }
        store
    }

    fn close(&self, id: &RunId) -> io::Result<()> {
        let mut run = self.run(id)?;
        let games = self.games(id)?;
        run.header.finished = u32::try_from(games.len()).unwrap_or(u32::MAX);
        run.header.state = if run.header.finished == run.header.games {
            RunState::Done
        } else {
            RunState::Stopped
        };
        let summary = summarize(&games);
        run.header.counted = counted(&summary);
        run.header.typical_win = summary.typical_win;
        // `run.json` was written at the start and the other file after each game.
        let written = |file| fs::metadata(self.folder_of(id).join(file))?.modified();
        run.header.seconds = written(GAMES_FILE)?
            .duration_since(written(RUN_FILE)?)
            .map_or(0, |time| time.as_secs());
        self.save(&run)
    }

    /// An id that no run on the disk has, for a run that is the `count`th of this program.
    pub fn new_id(&self, started: OffsetDateTime, count: u32) -> RunId {
        (count..)
            .map(|count| RunId::new(started, count))
            .find(|id| !self.folder_of(id).exists())
            .expect("a second has fewer runs than there are numbers")
    }

    /// Makes the folder of a new run, and the file for its games.
    pub fn create(&self, run: &StoredRun) -> io::Result<GamesFile> {
        let folder = self.folder_of(&run.header.id);
        fs::create_dir_all(&self.folder)?;
        fs::create_dir(&folder)?;
        let games = File::create_new(folder.join(GAMES_FILE))?;
        self.save(run)?;
        Ok(GamesFile(games))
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

    /// The runs, newest first. A folder without a readable `run.json` isn't one.
    pub fn list(&self) -> io::Result<Vec<RunHeader>> {
        let folders = match fs::read_dir(&self.folder) {
            Ok(folders) => folders,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut runs: Vec<RunHeader> = folders
            .filter_map(|folder| {
                let name = folder.ok()?.file_name().into_string().ok()?;
                let id = RunId::try_from(name).ok()?;
                Some(self.run(&id).ok()?.header)
            })
            .collect();
        runs.sort_unstable_by(|a, b| b.id.cmp(&a.id));
        Ok(runs)
    }

    pub fn run(&self, id: &RunId) -> io::Result<StoredRun> {
        let mut run: StoredRun =
            serde_json::from_slice(&fs::read(self.folder_of(id).join(RUN_FILE))?)?;
        run.header.id = id.clone();
        Ok(run)
    }

    /// The finished games of a run, in the order they ended. When the program is
    /// killed while it writes one, that line is cut off and the game doesn't count.
    pub fn games(&self, id: &RunId) -> io::Result<Vec<GameRecord>> {
        let lines = fs::read(self.folder_of(id).join(GAMES_FILE))?;
        Ok(lines
            .split(|byte| *byte == b'\n')
            .filter_map(|line| serde_json::from_slice(line).ok())
            .collect())
    }

    /// Deletes what this program has written and nothing else. Without its
    /// `run.json` it is no run any more, even if the rest can't be deleted.
    pub fn delete(&self, id: &RunId) -> io::Result<()> {
        let folder = self.folder_of(id);
        fs::remove_file(folder.join(RUN_FILE))?;
        fs::remove_file(folder.join(GAMES_FILE))?;
        fs::remove_dir(folder)
    }

    fn folder_of(&self, id: &RunId) -> PathBuf {
        self.folder.join(&id.0)
    }
}
