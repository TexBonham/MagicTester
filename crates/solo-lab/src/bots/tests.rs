use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant, SystemTime};

use engine::game::deck_loading::{DeckList, PlayerDeckList};
use phase_ai::game_plan::{GamePlan, PlanRule, Until};
use solo_bots::report::{
    CardFate, CardKind, Change, Ending, Fate, GameRecord, RunSettings, SettingsProblem, StuckReason,
};
use tempfile::{tempdir, TempDir};

use super::fake::{game, never_ends, settings, until, won, Fake};
use super::store::{RunId, Store};
use super::{
    seconds_left, Bots, DeckAndPlan, ListedRun, Matches, Refusal, RunHeader, RunState,
    UnreadableState,
};

/// The runs in the list, all of which can be read.
fn headers(bots: &Bots) -> Vec<RunHeader> {
    let runs = bots.runs().unwrap().into_iter();
    runs.map(|run| match run {
        ListedRun::Readable(header) => header,
        ListedRun::Unreadable { id, .. } => panic!("{id:?} can't be read"),
    })
    .collect()
}

fn folder_of(folder: &Path, id: &RunId) -> PathBuf {
    folder.join(String::from(id.clone()))
}

/// The files as they are now, which is what a program leaves that is killed.
fn left_by_a_kill(folder: &Path) -> TempDir {
    let copy = tempdir().unwrap();
    for run in fs::read_dir(folder).unwrap() {
        let run = run.unwrap();
        fs::create_dir(copy.path().join(run.file_name())).unwrap();
        for file in ["run.json", "games.jsonl"] {
            let to = copy.path().join(run.file_name()).join(file);
            fs::copy(run.path().join(file), to).unwrap();
        }
        // Windows doesn't let anybody copy this one while the run goes on.
        File::create(copy.path().join(run.file_name()).join("lock")).unwrap();
    }
    copy
}

fn wait_for_the_end(bots: &Bots, id: &RunId) -> RunHeader {
    let header = || bots.results(id).unwrap().header;
    until("the end of the run", || header().state != RunState::Running);
    header()
}

/// Until the threads of the latest run have left it.
fn wait_for_its_threads(bots: &Bots) {
    let run = bots.latest().unwrap();
    until("its threads are gone", || Arc::strong_count(&run) == 2);
}

#[test]
fn a_run_plays_each_game_once_and_side_by_side() {
    let folder = tempdir().unwrap();
    // Four games wait for each other each time, so that three threads would hang.
    let together = Barrier::new(4);
    let fake = Fake::new(folder.path(), 4, move |number| {
        together.wait();
        won(number % 7 + 5)
    });
    let started = fake.bots.start(settings(40)).unwrap();
    assert_eq!(started.state, RunState::Running);
    assert_eq!((started.games, started.opponents), (40, 2));
    assert_eq!(started.deck_name, "Goblins");
    assert_eq!(started.events, settings(40).deck_list.scheduled_events);

    let ended = wait_for_the_end(&fake.bots, &started.id);
    assert_eq!((ended.state, ended.finished), (RunState::Done, 40));
    assert_eq!(ended.seconds_left, None);
    let results = fake.bots.results(&started.id).unwrap();
    let numbers: Vec<u32> = results.games.iter().map(|game| game.number).collect();
    assert_eq!(numbers, (1..=40).collect::<Vec<_>>());
    assert_eq!((results.summary.games, results.summary.won), (40, 40));
    assert_eq!(ended.typical_win, results.summary.typical_win);

    // The same from the disk, one line for each game.
    let games = folder
        .path()
        .join(String::from(started.id.clone()))
        .join("games.jsonl");
    assert_eq!(fs::read_to_string(games).unwrap().lines().count(), 40);
    let later = Fake::new(folder.path(), 4, won);
    assert_eq!(headers(&later.bots), [ended]);
    assert_eq!(later.bots.results(&started.id).unwrap(), results);
    assert_eq!(later.loaded(), 0);
}

#[test]
fn stop_does_not_wait_for_a_game_that_never_ends() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 2, |number| match number {
        3 => never_ends(),
        _ => won(8),
    });
    let id = fake.bots.start(settings(10)).unwrap().id;
    let finished = || fake.bots.results(&id).unwrap().header;
    until("the other nine games", || finished().finished == 9);
    assert_eq!(finished().state, RunState::Running);

    let stopped = fake.bots.stop(&id).unwrap();
    assert_eq!((stopped.state, stopped.finished), (RunState::Stopped, 9));
    assert_eq!(stopped.typical_win, Some(8));
    assert_eq!(fake.bots.stop(&id).unwrap(), stopped);
    // The next run doesn't wait for it either.
    let next = fake.bots.start(settings(2)).unwrap().id;
    assert_eq!(
        wait_for_the_end(&fake.bots, &next).state,
        RunState::Done,
        "a run after one with an endless game"
    );
}

/// The page takes the answer to a stop as the last word on the run.
#[test]
fn a_game_that_ends_after_the_stop_is_left_out() {
    let folder = tempdir().unwrap();
    let go = Arc::new(AtomicBool::new(false));
    let [begun, ended] = [(); 2].map(|()| Arc::new(AtomicUsize::new(0)));
    let gate = Arc::clone(&go);
    let counts = (Arc::clone(&begun), Arc::clone(&ended));
    let fake = Fake::new(folder.path(), 2, move |number| {
        counts.0.fetch_add(1, Ordering::SeqCst);
        if number > 1 {
            until("the gate opens", || gate.load(Ordering::SeqCst));
        }
        counts.1.fetch_add(1, Ordering::SeqCst);
        // The late ones would change the typical win too.
        won(if number > 1 { 3 } else { 8 })
    });
    let id = fake.bots.start(settings(100)).unwrap().id;
    let results = || fake.bots.results(&id).unwrap();
    until("one game to have ended and two to go on", || {
        results().header.finished == 1 && begun.load(Ordering::SeqCst) == 3
    });
    let stopped = fake.bots.stop(&id).unwrap();
    assert_eq!((stopped.state, stopped.finished), (RunState::Stopped, 1));
    assert_eq!((stopped.counted, stopped.typical_win), (1, Some(8)));
    let files = || {
        let run = folder.path().join(String::from(id.clone()));
        ["run.json", "games.jsonl"].map(|file| fs::read_to_string(run.join(file)).unwrap())
    };
    let kept = files();
    assert_eq!(kept[1].lines().count(), 1);

    go.store(true, Ordering::SeqCst);
    wait_for_its_threads(&fake.bots);
    // The two that were being played have ended, and no other was begun.
    let counts = [&begun, &ended].map(|count| count.load(Ordering::SeqCst));
    assert_eq!(counts, [3, 3]);
    assert_eq!(files(), kept);
    assert_eq!(results().header, stopped);
    assert_eq!((results().games.len(), results().summary.games), (1, 1));
    let later = Fake::new(folder.path(), 2, won);
    assert_eq!(later.bots.results(&id).unwrap(), results());
}

#[test]
fn a_second_start_is_refused_with_the_first_id() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 1, |_| never_ends());
    let id = fake.bots.start(settings(5)).unwrap().id;
    let refusal = fake.bots.start(settings(5)).unwrap_err();
    assert_eq!(refusal, Refusal::AnotherRunIsGoingOn { id: id.clone() });
    assert_eq!(headers(&fake.bots).len(), 1);
    assert_eq!(fake.bots.delete(&id), Err(Refusal::StillRunning));
    fake.bots.stop(&id).unwrap();
    assert!(fake.bots.start(settings(5)).is_ok());
}

#[test]
fn only_one_of_many_starts_at_once_starts() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 1, |_| never_ends());
    let started = std::thread::scope(|scope| {
        let starts: Vec<_> = (0..8)
            .map(|_| scope.spawn(|| fake.bots.start(settings(5))))
            .collect();
        let starts = starts.into_iter().map(|start| start.join().unwrap());
        starts.filter(Result::is_ok).count()
    });
    assert_eq!(started, 1);
    assert_eq!(headers(&fake.bots).len(), 1);
    assert_eq!(fake.loaded(), 1);
}

#[test]
fn a_run_goes_on_after_a_game_that_crashes_or_stalls() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 2, |number| match number {
        2 => Ending::Stalled {
            reason: "no move".to_owned(),
        },
        5 => panic!("a hole in the engine"),
        _ => won(8),
    });
    let id = fake.bots.start(settings(8)).unwrap().id;
    let ended = wait_for_the_end(&fake.bots, &id);
    assert_eq!((ended.state, ended.finished), (RunState::Done, 8));
    let results = fake.bots.results(&id).unwrap();
    assert_eq!(results.summary.stalled, [2]);
    assert_eq!(results.summary.crashed, [5]);
    // These two say nothing about the deck.
    assert_eq!((ended.counted, ended.typical_win), (6, Some(8)));
    assert_eq!(
        results.games[4].ending,
        Ending::Crashed {
            message: "a hole in the engine".to_owned()
        }
    );
}

/// Without a win there is no typical win either. Only this one has games to say so.
#[test]
fn no_win_is_told_from_no_result() {
    let folder = tempdir().unwrap();
    let of = |ending: Ending| {
        let fake = Fake::new(folder.path(), 1, move |_| ending.clone());
        let id = fake.bots.start(settings(3)).unwrap().id;
        let header = wait_for_the_end(&fake.bots, &id);
        assert_eq!((header.turn_limit, header.finished), (20, 3));
        (header.counted, header.typical_win)
    };
    assert_eq!(of(Ending::TurnLimit), (3, None));
    let message = "a hole".to_owned();
    assert_eq!(of(Ending::Crashed { message }), (0, None));
}

/// Loading takes seconds, in which the page shows what the program does.
#[test]
fn a_run_is_there_while_the_cards_are_loaded() {
    let folder = tempdir().unwrap();
    let loaded = Arc::new(AtomicBool::new(false));
    let gate = Arc::clone(&loaded);
    let load = move || until("the cards are there", || gate.load(Ordering::SeqCst));
    let fake = Fake::loading("aaa", folder.path(), 1, load, won);
    let run = std::thread::scope(|scope| {
        let start = scope.spawn(|| fake.bots.start(settings(4)));
        let runs = || headers(&fake.bots);
        until("the run is listed", || !runs().is_empty());
        let [header] = runs().try_into().unwrap();
        assert_eq!((header.state, header.finished), (RunState::LoadingCards, 0));
        assert_eq!((header.seconds, header.seconds_left), (0, None));
        assert_eq!(fake.bots.results(&header.id).unwrap().header, header);
        // Neither waits for the cards.
        let second = fake.bots.start(settings(4)).unwrap_err();
        let id = header.id.clone();
        assert_eq!(second, Refusal::AnotherRunIsGoingOn { id: id.clone() });
        assert_eq!(fake.bots.delete(&id), Err(Refusal::StillRunning));
        loaded.store(true, Ordering::SeqCst);
        let started = start.join().unwrap().unwrap();
        assert_eq!((started.id, started.state), (id, RunState::Running));
        header
    });
    assert_eq!(wait_for_the_end(&fake.bots, &run.id).state, RunState::Done);
}

#[test]
fn a_run_stopped_while_the_cards_are_loaded_plays_nothing() {
    let folder = tempdir().unwrap();
    let loaded = Arc::new(AtomicBool::new(false));
    let gate = Arc::clone(&loaded);
    let load = move || until("the cards are there", || gate.load(Ordering::SeqCst));
    let fake = Fake::loading("aaa", folder.path(), 1, load, |_| panic!("it was stopped"));
    let stopped = std::thread::scope(|scope| {
        let start = scope.spawn(|| fake.bots.start(settings(4)));
        until("the run is listed", || !headers(&fake.bots).is_empty());
        let id = headers(&fake.bots)[0].id.clone();
        let stopped = fake.bots.stop(&id).unwrap();
        assert_eq!((stopped.state, stopped.finished), (RunState::Stopped, 0));
        loaded.store(true, Ordering::SeqCst);
        assert_eq!(start.join().unwrap().unwrap(), stopped);
        stopped
    });
    wait_for_its_threads(&fake.bots);
    let later = Fake::new(folder.path(), 1, won);
    for bots in [&fake.bots, &later.bots] {
        assert_eq!(headers(bots), std::slice::from_ref(&stopped));
    }
}

#[test]
fn a_crash_while_loading_does_not_hold_up_the_next_run() {
    let folder = tempdir().unwrap();
    let first = AtomicBool::new(true);
    let load = move || assert!(!first.swap(false, Ordering::SeqCst), "a torn card file");
    let fake = Fake::loading("aaa", folder.path(), 1, load, won);
    let Err(Refusal::Failed { reason }) = fake.bots.start(settings(2)) else {
        panic!("a run without cards");
    };
    assert_eq!(reason, "a torn card file");
    assert_eq!(headers(&fake.bots), []);
    let id = fake.bots.start(settings(2)).unwrap().id;
    assert_eq!(wait_for_the_end(&fake.bots, &id).state, RunState::Done);
}

/// Nobody may watch another game than the one in the results without a word.
#[test]
fn a_replay_says_whether_it_is_the_same_game() {
    let folder = tempdir().unwrap();
    let played = AtomicUsize::new(0);
    let fake = Fake::new(folder.path(), 1, move |number| {
        // The run plays three games, and what comes after that is a replay.
        let again = played.fetch_add(1, Ordering::SeqCst) >= 3;
        match number {
            1 => Ending::Crashed {
                message: "a hole in the engine".to_owned(),
            },
            2 if again => won(9),
            _ => won(8),
        }
    });
    let id = fake.bots.start(settings(3)).unwrap().id;
    wait_for_the_end(&fake.bots, &id);
    let replay = |number| fake.bots.replay(&id, number).unwrap();
    assert_eq!(replay(3).matches, Matches::Same);
    assert_eq!(replay(2).matches, Matches::Different);
    assert_eq!(replay(2).recording.record.ending, won(9));
    // One that crashed can be watched too, up to the crash.
    assert_eq!(replay(1).matches, Matches::Same);
}

/// There is nothing it could be compared with.
#[test]
fn a_game_that_was_not_finished_has_no_replay() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 1, |number| match number {
        2 => never_ends(),
        _ => won(8),
    });
    let id = fake.bots.start(settings(3)).unwrap().id;
    let finished = || fake.bots.results(&id).unwrap().header.finished;
    until("the first game", || finished() == 1);
    fake.bots.stop(&id).unwrap();
    assert!(fake.bots.replay(&id, 1).is_ok());
    assert_eq!(fake.bots.replay(&id, 3).unwrap_err(), Refusal::NotFound);
}

/// Playing a game again takes seconds, and must not cost the run any.
#[test]
fn a_replay_and_the_run_go_on_side_by_side() {
    let folder = tempdir().unwrap();
    let (played, seconds) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let fake = Fake::new(folder.path(), 1, move |number| {
        // The second time is the replay: it ends after three more games of the run.
        if number == 2 && seconds.fetch_add(1, Ordering::SeqCst) == 1 {
            let before = played.load(Ordering::SeqCst);
            let more = || played.load(Ordering::SeqCst) >= before + 3;
            until("the run goes on beside the replay", more);
        }
        std::thread::sleep(Duration::from_millis(5));
        played.fetch_add(1, Ordering::SeqCst);
        won(8)
    });
    let id = fake.bots.start(settings(5_000)).unwrap().id;
    let header = || fake.bots.results(&id).unwrap().header;
    until("game 2", || header().finished >= 2);
    assert_eq!(
        fake.bots
            .replay(&id, 2)
            .unwrap()
            .recording
            .replay
            .header
            .seed,
        2
    );
    assert_eq!(header().state, RunState::Running);
    fake.bots.stop(&id).unwrap();
}

#[test]
fn results_can_be_read_while_the_run_goes_on() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 1, |number| match number {
        4 => never_ends(),
        _ => won(8),
    });
    let id = fake.bots.start(settings(10)).unwrap().id;
    let results = || fake.bots.results(&id).unwrap();
    until("three games", || results().header.finished == 3);
    assert_eq!(results().summary.games, 3);
    assert_eq!(results().header.counted, 3);
    assert_eq!(results().header.typical_win, Some(8));
    assert!(results().header.seconds_left.is_some());
    assert_eq!(headers(&fake.bots)[0].finished, 3);
}

#[test]
fn a_run_that_the_program_did_not_end_is_stopped_with_what_it_finished() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 1, |number| match number {
        4 => never_ends(),
        _ => won(8),
    });
    let id = fake.bots.start(settings(10)).unwrap().id;
    until("three games", || {
        fake.bots.results(&id).unwrap().header.finished == 3
    });
    // The window is closed in the middle of writing the fourth.
    let games = folder
        .path()
        .join(String::from(id.clone()))
        .join("games.jsonl");
    let half = r#"{"number":4,"ending":{"type":"Won","turn":9,"card":"Éom"#;
    let cut = &half.as_bytes()[..half.len() - 3];
    let mut kept = fs::read(&games).unwrap();
    kept.extend_from_slice(cut);
    fs::write(&games, kept).unwrap();
    let folder = left_by_a_kill(folder.path());

    let later = Fake::of_build("bbb", folder.path(), 1, won);
    let [header] = headers(&later.bots).try_into().unwrap();
    assert_eq!((header.state, header.finished), (RunState::Stopped, 3));
    assert_eq!((header.counted, header.typical_win), (3, Some(8)));
    assert_eq!(header.build, "aaa");
    let results = later.bots.results(&id).unwrap();
    assert_eq!((results.header, results.games.len()), (header, 3));
    // It stays that way, and nothing is played for it.
    let again = Fake::new(folder.path(), 1, won);
    assert_eq!(headers(&again.bots), headers(&later.bots));
    assert_eq!(later.loaded(), 0);
}

#[test]
fn a_run_that_was_finished_but_not_closed_is_done() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 1, |_| never_ends());
    let id = fake.bots.start(settings(2)).unwrap().id;
    let games = folder.path().join(String::from(id)).join("games.jsonl");
    let lines =
        [game(2, won(7)), game(1, won(9))].map(|game| serde_json::to_string(&game).unwrap() + "\n");
    fs::write(games, lines.concat()).unwrap();
    let folder = left_by_a_kill(folder.path());
    let later = Fake::new(folder.path(), 1, won);
    let header = &headers(&later.bots)[0];
    assert_eq!((header.state, header.finished), (RunState::Done, 2));
}

#[test]
fn what_is_not_a_run_is_left_alone() {
    let folder = tempdir().unwrap();
    for other in ["20261225-210000-01", "photos", "2026-12-25"] {
        fs::create_dir(folder.path().join(other)).unwrap();
    }
    fs::write(folder.path().join("photos/run.json"), "{").unwrap();
    fs::write(folder.path().join("2026-12-25/run.json"), "{").unwrap();
    fs::write(folder.path().join("notes.txt"), "mine").unwrap();
    let fake = Fake::new(folder.path(), 1, won);
    assert_eq!(fake.bots.runs().unwrap(), []);
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 4);
}

/// After a change of the format a run must not vanish without a word.
#[test]
fn a_run_this_version_can_not_read_is_in_the_list() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 1, won);
    let [other_format, damaged, newer_plan, good] = [(); 4].map(|()| {
        let id = fake.bots.start(settings(2)).unwrap().id;
        wait_for_the_end(&fake.bots, &id);
        id
    });
    let file = |id| folder_of(folder.path(), id).join("run.json");
    let text = fs::read_to_string(file(&other_format)).unwrap();
    let changed = text.replace(r#""format":1"#, r#""format":2"#);
    assert_ne!(changed, text, "{text}");
    fs::write(file(&other_format), changed).unwrap();
    fs::write(file(&damaged), &text[..text.len() / 2]).unwrap();
    // Without that rule it would be a run with another plan than it was played with.
    let rule = r#""plan":{"rules":[{"type":"PlayLate","card":"Mountain"}]}"#;
    let changed = text.replace(r#""plan":{"rules":[]}"#, rule);
    assert_ne!(changed, text, "{text}");
    fs::write(file(&newer_plan), changed).unwrap();

    let bots = Fake::new(folder.path(), 1, won).bots;
    let [ListedRun::Readable(first), rest @ ..] = &bots.runs().unwrap()[..] else {
        panic!("the good run is gone");
    };
    assert_eq!((&first.id, first.finished), (&good, 2));
    let unreadable = [&newer_plan, &damaged, &other_format].map(|id| ListedRun::Unreadable {
        id: id.clone(),
        started: started_of(id),
        state: UnreadableState::Unreadable,
    });
    assert_eq!(rest, unreadable);
    for id in [&other_format, &damaged, &newer_plan] {
        assert_eq!(bots.results(id), Err(Refusal::Unreadable));
        assert_eq!(bots.stop(id), Err(Refusal::Unreadable));
        assert_eq!(bots.replay(id, 1).unwrap_err(), Refusal::Unreadable);
        assert_eq!(bots.compare(&good, id), Err(Refusal::Unreadable));
        assert_eq!(bots.delete(id), Ok(()));
    }
    assert_eq!(headers(&bots).len(), 1);
}

/// Runs as version 1 of the format keeps them, with every kind of ending and of
/// fate. If this fails, a type of the engine or of `report.rs` has changed what
/// players have on their disks: raise `FORMAT` in `store.rs`, keep the files of
/// the new one beside these, and let the old runs be `Unreadable`.
#[test]
fn runs_of_format_1_can_be_read() {
    let folder = tempdir().unwrap();
    let run = folder.path().join("20261226-112207-01");
    fs::create_dir(&run).unwrap();
    fs::write(run.join("run.json"), include_str!("format-1/run.json")).unwrap();
    fs::write(
        run.join("games.jsonl"),
        include_str!("format-1/games.jsonl"),
    )
    .unwrap();
    let bots = Fake::new(folder.path(), 1, won).bots;
    let [header] = headers(&bots).try_into().unwrap();
    assert_eq!((header.state, header.finished), (RunState::Done, 6));
    assert_eq!((header.opponents, header.events.len()), (3, 2));
    // There were no plans when this was played.
    assert_eq!(header.plan_rules, 0);
    let results = bots.results(&header.id).unwrap();
    assert_eq!((results.summary.games, results.summary.won), (6, 2));
    assert_eq!(results.summary.lost_to_own_cards, 1);
    assert_eq!(
        (results.summary.stalled, results.summary.crashed),
        (vec![6], vec![5])
    );
    assert_eq!(results.games.len(), 6);
    let compared = bots.compare(&header.id, &header.id).unwrap();
    assert_eq!(compared.games, 4);
    assert_eq!(compared.change.plan, Change::Same);
    // What is written today is the same format.
    let id = bots.start(settings(1)).unwrap().id;
    wait_for_the_end(&bots, &id);
    let new = fs::read_to_string(folder_of(folder.path(), &id).join("run.json")).unwrap();
    assert!(new.starts_with(r#"{"format":1,"#), "{new}");
}

/// "500 games finished" over an empty page would be a lie.
#[test]
fn a_run_whose_games_can_not_be_read_is_unreadable() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 1, won);
    let [cut, foreign] = [(); 2].map(|()| {
        let id = fake.bots.start(settings(3)).unwrap().id;
        wait_for_the_end(&fake.bots, &id);
        id
    });
    let games = |id| folder_of(folder.path(), id).join("games.jsonl");
    let text = fs::read_to_string(games(&cut)).unwrap();
    // The last line may be cut off, by a kill. Any other is as it was written.
    fs::write(games(&cut), &text[..text.len() - 9]).unwrap();
    fs::write(games(&foreign), text.replacen("LifeTotal", "OutOfLife", 1)).unwrap();

    let bots = Fake::new(folder.path(), 1, won).bots;
    let [ListedRun::Unreadable { id, .. }, ListedRun::Readable(header)] = &bots.runs().unwrap()[..]
    else {
        panic!("{:?}", bots.runs());
    };
    assert_eq!((id, &header.id), (&foreign, &cut));
    assert_eq!(bots.results(&foreign), Err(Refusal::Unreadable));
    assert_eq!(bots.results(&cut).unwrap().games.len(), 2);
}

/// A scanner may hold it for a moment. The page offers to delete what this
/// version can't read, so that must not be said of a good run.
#[test]
fn a_run_that_can_not_be_opened_just_now_is_not_unreadable() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 1, won);
    let id = fake.bots.start(settings(2)).unwrap().id;
    wait_for_the_end(&fake.bots, &id);
    let file = folder_of(folder.path(), &id).join("run.json");
    let aside = folder.path().join("aside");
    fs::rename(&file, &aside).unwrap();
    // A folder can't be opened as a file.
    fs::create_dir(&file).unwrap();
    let bots = Fake::new(folder.path(), 1, won).bots;
    assert_eq!(bots.runs().unwrap(), []);
    let results = bots.results(&id);
    assert!(
        matches!(results, Err(Refusal::Failed { .. })),
        "{results:?}"
    );
    fs::remove_dir(&file).unwrap();
    fs::rename(&aside, &file).unwrap();
    assert_eq!(headers(&bots).len(), 1);
}

/// It costs the results of this run. The run still ends, and the others are listed.
#[cfg(debug_assertions)]
#[test]
fn a_mistake_in_the_statistics_does_not_hold_up_a_run() {
    let folder = tempdir().unwrap();
    // The turns in which these cards were played, which no game comes to, are more
    // than the sum can hold. That is a panic in a build with checks.
    let fake = Fake::of_records(folder.path(), 1, |number| match number {
        3 => never_ends(),
        _ => GameRecord {
            cards: vec![CardFate {
                card: "Mountain".to_string(),
                kind: CardKind::Land,
                seen_on: 0,
                fate: Fate::Played { turn: u32::MAX },
            }],
            ..game(number, won(8))
        },
    });
    let id = fake.bots.start(settings(3)).unwrap().id;
    until("two games", || headers(&fake.bots)[0].finished == 2);
    let results = fake.bots.results(&id);
    assert!(
        matches!(results, Err(Refusal::Failed { .. })),
        "{results:?}"
    );
    let stopped = fake.bots.stop(&id).unwrap();
    assert_eq!((stopped.state, stopped.counted), (RunState::Stopped, 2));
    assert_eq!(
        fake.bots.start(settings(0)),
        Err(Refusal::Settings(SettingsProblem::Games))
    );
    assert_eq!(headers(&fake.bots), [stopped]);

    // Nor one that ends by itself, or that is worked out after a kill.
    let id = fake.bots.start(settings(2)).unwrap().id;
    until("its end", || headers(&fake.bots)[0].state == RunState::Done);
    let killed = left_by_a_kill(folder.path());
    let later = Fake::new(killed.path(), 1, won);
    assert_eq!(headers(&later.bots).len(), 2);
    assert_eq!(later.bots.delete(&id), Ok(()));
}

/// 20261225-213045-01 was started at 2026-12-25T21:30:45Z.
fn started_of(id: &RunId) -> String {
    let id = String::from(id.clone());
    let part = |from: usize, to: usize| id[from..to].to_owned();
    let day = [part(0, 4), part(4, 6), part(6, 8)].join("-");
    let time = [part(9, 11), part(11, 13), part(13, 15)].join(":");
    format!("{day}T{time}Z")
}

#[test]
fn a_game_that_is_there_twice_counts_once() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 1, won);
    let id = fake.bots.start(settings(3)).unwrap().id;
    wait_for_the_end(&fake.bots, &id);
    let games = folder_of(folder.path(), &id).join("games.jsonl");
    let lines = fs::read_to_string(&games).unwrap();
    fs::write(&games, format!("{lines}{lines}")).unwrap();
    let later = Fake::new(folder.path(), 1, won);
    let results = later.bots.results(&id).unwrap();
    let numbers: Vec<u32> = results.games.iter().map(|game| game.number).collect();
    assert_eq!((results.summary.games, numbers), (3, vec![1, 2, 3]));
}

/// A full disk, or a scanner that holds the file. The next start takes the
/// run's place in the memory of the program.
#[test]
fn a_run_whose_end_can_not_be_written_has_ended_all_the_same() {
    let folder = tempdir().unwrap();
    let blocked = Arc::new(AtomicBool::new(false));
    let gate = Arc::clone(&blocked);
    let fake = Fake::new(folder.path(), 1, move |number| {
        until("the end is blocked", || gate.load(Ordering::SeqCst));
        match number {
            4 => never_ends(),
            _ => won(8),
        }
    });
    for (games, state) in [(3, RunState::Done), (10, RunState::Stopped)] {
        let id = fake.bots.start(settings(games)).unwrap().id;
        // Nothing can take the place of a folder.
        let blocker = folder_of(folder.path(), &id).join("run.json.new");
        fs::create_dir(&blocker).unwrap();
        blocked.store(true, Ordering::SeqCst);
        until("three games", || {
            fake.bots.results(&id).unwrap().header.finished == 3
        });
        let ended = fake.bots.stop(&id).unwrap();
        assert_eq!((ended.state, ended.finished), (state, 3));

        assert!(fake.bots.start(settings(0)).is_err());
        let restarted = Fake::new(folder.path(), 1, won);
        for bots in [&fake.bots, &restarted.bots] {
            let listed = headers(bots)[0].clone();
            assert_eq!((listed.state, listed.finished), (state, 3));
            assert_eq!((listed.counted, listed.typical_win), (3, Some(8)));
            assert_eq!(bots.stop(&id).unwrap(), listed);
            let results = bots.results(&id).unwrap();
            assert_eq!((results.header, results.summary.games), (listed, 3));
            assert_eq!(bots.compare(&id, &id).unwrap().games, 3);
        }
        blocked.store(false, Ordering::SeqCst);
        // With room again it is written, by whoever asks first.
        fs::remove_dir(&blocker).unwrap();
        let listed = headers(&fake.bots)[0].clone();
        let file = fs::read_to_string(folder_of(folder.path(), &id).join("run.json")).unwrap();
        let written: serde_json::Value = serde_json::from_str(&file).unwrap();
        assert_eq!(written["header"], serde_json::to_value(listed).unwrap());
    }
}

/// A folder in `parent` that takes no run. Linux allows 4,095 bytes for a path:
/// enough for `games.jsonl` in the folder of a run, one too few for `run.json.new`.
#[cfg(target_os = "linux")]
fn unwritable(parent: &Path) -> PathBuf {
    let end = "/20261225-210000-01/games.jsonl".len();
    let mut path = parent.to_str().unwrap().to_owned();
    while 4_095 - end - path.len() > 200 {
        path = path + "/" + &"d".repeat(99);
    }
    let rest = 4_095 - end - path.len() - 1;
    PathBuf::from(path + "/" + &"d".repeat(rest))
}

/// What stays would be listed nowhere and deleted by nobody.
#[cfg(target_os = "linux")]
#[test]
fn a_start_that_can_not_be_written_leaves_nothing_behind() {
    let folder = tempdir().unwrap();
    let runs = unwritable(folder.path());
    let fake = Fake::new(&runs, 1, won);
    let Err(Refusal::Failed { reason }) = fake.bots.start(settings(2)) else {
        panic!("a run that can't be written");
    };
    assert!(reason.contains("too long"), "{reason}");
    assert_eq!(fake.bots.runs().unwrap(), []);
    assert_eq!(fs::read_dir(runs).unwrap().count(), 0);
}

#[cfg(target_os = "linux")]
#[test]
fn a_run_that_was_never_written_can_be_deleted() {
    let folder = tempdir().unwrap();
    let loaded = Arc::new(AtomicBool::new(false));
    let gate = Arc::clone(&loaded);
    let load = move || until("the cards are there", || gate.load(Ordering::SeqCst));
    let fake = Fake::loading("aaa", &unwritable(folder.path()), 1, load, won);
    std::thread::scope(|scope| {
        scope.spawn(|| fake.bots.start(settings(4)));
        until("the run is listed", || !headers(&fake.bots).is_empty());
        let id = headers(&fake.bots)[0].id.clone();
        assert_eq!(fake.bots.stop(&id).unwrap().state, RunState::Stopped);
        assert_eq!(headers(&fake.bots).len(), 1);
        assert_eq!(fake.bots.delete(&id), Ok(()));
        assert_eq!(headers(&fake.bots), []);
        loaded.store(true, Ordering::SeqCst);
    });
    assert_eq!(headers(&fake.bots), []);
}

/// So that it can be said later what the bot was told, and the games come out
/// the same when they are played again.
#[test]
fn a_run_is_kept_with_its_plan() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 1, won);
    let plan = GamePlan {
        rules: vec![
            PlanRule::PlayEarly {
                card: "Krenko, Mob Boss".to_owned(),
            },
            PlanRule::StopAtLife {
                card: "Mountain".to_owned(),
                life: 10,
            },
        ],
    };
    let [without, with] = [GamePlan::default(), plan.clone()].map(|plan| {
        let settings = RunSettings {
            plan,
            ..settings(2)
        };
        let id = fake.bots.start(settings).unwrap().id;
        wait_for_the_end(&fake.bots, &id)
    });
    assert_eq!((without.plan_rules, with.plan_rules), (0, 2));

    let kept = Store::new(folder.path().into()).stored(&with.id).unwrap();
    assert_eq!(kept.settings.plan, plan);
    let later = Fake::new(folder.path(), 1, won).bots;
    assert_eq!(headers(&later), [with.clone(), without.clone()]);
    let plan = |first: &RunHeader, second: &RunHeader| {
        let compared = later.compare(&first.id, &second.id).unwrap();
        compared.change.plan
    };
    assert_eq!(plan(&without, &with), Change::Different);
    assert_eq!(plan(&with, &with), Change::Same);
}

/// The games are kept as every version of the program can read them, without a word of the plan.
#[test]
fn the_results_say_which_cards_the_plan_has_saved() {
    let folder = tempdir().unwrap();
    let held = Fate::Stuck {
        why: StuckReason::HeldByBot,
        turns: 3,
    };
    let record = move |number| GameRecord {
        cards: vec![CardFate {
            card: "Overrun".to_owned(),
            kind: CardKind::Spell,
            seen_on: 0,
            fate: held.clone(),
        }],
        ..game(number, won(8))
    };
    let fake = Fake::of_records(folder.path(), 1, record);
    let settings = RunSettings {
        plan: GamePlan {
            rules: vec![PlanRule::SaveUntil {
                card: "Overrun".to_owned(),
                until: Until::ItWins,
            }],
        },
        ..settings(2)
    };
    let id = fake.bots.start(settings).unwrap().id;
    wait_for_the_end(&fake.bots, &id);
    let later = Fake::new(folder.path(), 1, won).bots;
    for bots in [&fake.bots, &later] {
        let cards = bots.results(&id).unwrap().summary.cards;
        assert_eq!(cards[0].stuck, [(StuckReason::SavedByPlan, 2)].into());
    }
    let kept = fs::read_to_string(folder_of(folder.path(), &id).join("games.jsonl")).unwrap();
    assert_eq!(kept.matches("HeldByBot").count(), 2);
    assert!(!kept.contains("SavedByPlan"), "{kept}");
}

#[test]
fn a_run_is_deleted_whatever_else_is_in_its_folder() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 1, won);
    let [half_written, with_notes] = [(); 2].map(|()| {
        let id = fake.bots.start(settings(2)).unwrap().id;
        wait_for_the_end(&fake.bots, &id);
        id
    });
    let [half_written, with_notes] = [half_written, with_notes].map(|id| {
        let run = folder_of(folder.path(), &id);
        (id, run)
    });
    fs::write(half_written.1.join("run.json.new"), "").unwrap();
    fs::write(with_notes.1.join("notes.txt"), "mine").unwrap();
    for (id, _) in [&half_written, &with_notes] {
        assert_eq!(fake.bots.delete(id), Ok(()));
    }
    assert_eq!(fake.bots.runs().unwrap(), []);
    assert!(!half_written.1.exists());
    let left: Vec<_> = fs::read_dir(&with_notes.1).unwrap().collect();
    assert_eq!(left.len(), 1);
}

#[test]
fn a_run_deleted_while_the_cards_are_loaded_does_not_come_back() {
    let folder = tempdir().unwrap();
    let loaded = Arc::new(AtomicBool::new(false));
    let gate = Arc::clone(&loaded);
    let load = move || until("the cards are there", || gate.load(Ordering::SeqCst));
    let fake = Fake::loading("aaa", folder.path(), 1, load, won);
    std::thread::scope(|scope| {
        let start = scope.spawn(|| fake.bots.start(settings(4)));
        until("the run is listed", || !headers(&fake.bots).is_empty());
        let id = headers(&fake.bots)[0].id.clone();
        fake.bots.stop(&id).unwrap();
        // The next run waits for the same cards. The first is still there.
        let next = scope.spawn(|| fake.bots.start(settings(4)));
        until("both are listed", || headers(&fake.bots).len() == 2);
        assert_eq!(fake.bots.delete(&id), Ok(()));
        assert_eq!(headers(&fake.bots).len(), 1);
        loaded.store(true, Ordering::SeqCst);
        assert_eq!(start.join().unwrap().unwrap().state, RunState::Stopped);
        let next = next.join().unwrap().unwrap().id;
        wait_for_the_end(&fake.bots, &next);
        let left: Vec<RunId> = headers(&fake.bots).into_iter().map(|run| run.id).collect();
        assert_eq!(left, [next]);
    });
}

/// Started by hand on another port. The runs are in the same folder.
#[test]
fn a_second_copy_of_the_program_leaves_a_run_alone() {
    let folder = tempdir().unwrap();
    let go = Arc::new(AtomicBool::new(false));
    let gate = Arc::clone(&go);
    let first = Fake::new(folder.path(), 1, move |number| {
        if number > 2 {
            until("the gate opens", || gate.load(Ordering::SeqCst));
        }
        won(8)
    });
    let id = first.bots.start(settings(5)).unwrap().id;
    let header = || first.bots.results(&id).unwrap().header;
    until("two games", || header().finished == 2);

    let second = Fake::new(folder.path(), 1, won);
    let seen = headers(&second.bots)[0].clone();
    assert_eq!((seen.state, seen.finished), (RunState::Running, 2));
    assert_eq!(second.bots.results(&id).unwrap().summary.games, 2);
    assert_eq!(second.bots.delete(&id), Err(Refusal::StillRunning));
    assert_eq!(second.bots.stop(&id), Err(Refusal::StillRunning));

    go.store(true, Ordering::SeqCst);
    let ended = wait_for_the_end(&first.bots, &id);
    assert_eq!((ended.state, ended.finished), (RunState::Done, 5));
    assert_eq!(headers(&second.bots), [ended]);
    assert_eq!(second.bots.delete(&id), Ok(()));
}

#[test]
fn a_stopped_run_gives_the_processors_back() {
    let folder = tempdir().unwrap();
    let begun = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&begun);
    let endless = move |_, cancel: &AtomicBool| {
        count.fetch_add(1, Ordering::SeqCst);
        while !cancel.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(1));
        }
        None
    };
    let fake = Fake::cancellable("aaa", folder.path(), 2, || {}, endless);
    let id = fake.bots.start(settings(10)).unwrap().id;
    until("two games", || begun.load(Ordering::SeqCst) == 2);
    assert_eq!(fake.bots.stop(&id).unwrap().finished, 0);
    wait_for_its_threads(&fake.bots);
    assert_eq!(begun.load(Ordering::SeqCst), 2);
    // The next run isn't given up with it.
    let next = fake.bots.start(settings(10)).unwrap().id;
    until("two more", || begun.load(Ordering::SeqCst) == 4);
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(headers(&fake.bots)[0].state, RunState::Running);
    assert_eq!(begun.load(Ordering::SeqCst), 4);
    fake.bots.stop(&next).unwrap();
}

#[test]
fn the_newest_run_is_the_first() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 1, won);
    let ids = [(); 3].map(|()| {
        let id = fake.bots.start(settings(1)).unwrap().id;
        wait_for_the_end(&fake.bots, &id);
        id
    });
    let listed: Vec<RunId> = headers(&fake.bots).into_iter().map(|run| run.id).collect();
    assert_eq!(listed, [ids[2].clone(), ids[1].clone(), ids[0].clone()]);
}

#[test]
fn a_refused_run_leaves_nothing_behind() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 1, won);
    assert_eq!(
        fake.bots.start(settings(0)),
        Err(Refusal::Settings(SettingsProblem::Games))
    );
    assert_eq!(headers(&fake.bots), []);
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
    assert!(fake.bots.start(settings(1)).is_ok());
}

#[test]
fn the_card_data_is_loaded_once_and_not_before_the_first_run() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 3, won);
    let about = fake.bots.about();
    assert_eq!((about.threads, about.turn_limit), (3, 20));
    assert_eq!(about.max_games, 5_000);
    assert_eq!(headers(&fake.bots), []);
    assert_eq!(fake.loaded(), 0);
    for _ in 0..2 {
        let id = fake.bots.start(settings(2)).unwrap().id;
        wait_for_the_end(&fake.bots, &id);
        assert_eq!(fake.loaded(), 1);
    }
}

#[test]
fn a_deleted_run_is_gone() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 1, won);
    let [kept, latest] = [(); 2].map(|()| {
        let id = fake.bots.start(settings(2)).unwrap().id;
        wait_for_the_end(&fake.bots, &id);
        id
    });
    fake.bots.delete(&latest).unwrap();
    assert_eq!(fake.bots.results(&latest), Err(Refusal::NotFound));
    assert_eq!(fake.bots.delete(&latest), Err(Refusal::NotFound));
    assert_eq!(headers(&fake.bots).len(), 1);
    fake.bots.delete(&kept).unwrap();
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
}

#[test]
fn a_game_is_only_played_again_by_the_build_that_played_it() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 1, won);
    let id = fake.bots.start(settings(3)).unwrap().id;
    wait_for_the_end(&fake.bots, &id);
    let replay = |fake: &Fake, number| fake.bots.replay(&id, number);
    assert_eq!(replay(&fake, 2).unwrap().recording.replay.header.seed, 2);
    for number in [0, 4] {
        assert_eq!(replay(&fake, number).unwrap_err(), Refusal::NotFound);
    }

    let same = Fake::new(folder.path(), 1, won);
    assert_eq!(replay(&same, 3).unwrap().recording.replay.header.seed, 3);
    let other = Fake::of_build("bbb", folder.path(), 1, won);
    assert_eq!(replay(&other, 3).unwrap_err(), Refusal::OtherBuild);
    assert_eq!(other.loaded(), 0);
}

/// Comparing two decks takes their cards, and must not take the card data.
#[test]
fn a_run_is_kept_with_the_cards_of_its_deck() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 1, won);
    let id = fake.bots.start(settings(2)).unwrap().id;
    wait_for_the_end(&fake.bots, &id);
    let kept = Store::new(folder.path().into()).stored(&id).unwrap();
    assert_eq!(kept.cards.commanders, ["Krenko, Mob Boss"]);
    assert_eq!(kept.cards.cards.len(), 100);
    assert_eq!(kept.cards.cards[..2], ["Krenko, Mob Boss", "Mountain"]);

    let later = Fake::new(folder.path(), 1, won);
    assert_eq!(later.bots.compare(&id, &id).unwrap().games, 2);
    assert_eq!(later.loaded(), 0);
}

#[test]
fn runs_are_compared_by_the_games_they_share() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 1, |number| match number {
        1..=3 => won(8),
        _ => never_ends(),
    });
    let run = |games| {
        let id = fake.bots.start(settings(games)).unwrap().id;
        until("the games of the run", || {
            fake.bots.results(&id).unwrap().header.finished == games.min(3)
        });
        fake.bots.stop(&id).unwrap();
        id
    };
    let (two, three) = (run(2), run(5));
    assert_eq!(fake.bots.compare(&two, &three).unwrap().games, 2);

    let hangs = Fake::new(folder.path(), 1, |_| never_ends());
    let none = hangs.bots.start(settings(2)).unwrap().id;
    assert_eq!(hangs.bots.compare(&two, &none), Err(Refusal::NotFound));
}

#[test]
fn without_card_data_a_start_says_what_is_missing() {
    let folder = tempdir().unwrap();
    let app = folder.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::write(app.join("card-data-fedcba9876543210.json"), "{}").unwrap();
    let reason = || {
        let bots = Bots::for_app(&app, folder.path().join("runs"), 2);
        assert_eq!(bots.about().threads, 2);
        let Err(Refusal::NoCardData { reason }) = bots.start(settings(2)) else {
            panic!("a run without card data");
        };
        assert_eq!(headers(&bots), []);
        assert!(reason.contains(app.to_str().unwrap()), "{reason}");
        reason
    };
    // Another file isn't taken in its place.
    assert!(reason().contains("build.json"), "{}", reason());
    let build = r#"{"build":"ee2b9ef6","cards":"/card-data-0123456789abcdef.json"}"#;
    fs::write(app.join("build.json"), build).unwrap();
    let missing = "card-data-0123456789abcdef.json";
    assert!(reason().contains(missing), "{}", reason());
    let elsewhere = r#"{"build":"ee2b9ef6","cards":"https://example.com/card-data-0.json"}"#;
    fs::write(app.join("build.json"), elsewhere).unwrap();
    assert!(reason().contains("build.json"), "{}", reason());
}

/// The card data decides how a game goes as much as the program does. The bots
/// play with the file that the app names, whatever else lies beside it.
#[test]
fn a_build_is_named_by_the_app_and_its_card_data() {
    let folder = tempdir().unwrap();
    let app = folder.path();
    let old = File::create(app.join("card-data-0123456789abcdef.json")).unwrap();
    fs::write(app.join("card-data-fedcba9876543210.json"), "{}").unwrap();
    // An older download that was unzipped over a newer one.
    let hour = Duration::from_secs(3600);
    old.set_modified(SystemTime::now() - hour).unwrap();
    let build = r#"{"build":"ee2b9ef6","cards":"/card-data-0123456789abcdef.json"}"#;
    fs::write(app.join("build.json"), build).unwrap();
    let bots = Bots::for_app(app, app.join("runs"), 1);
    assert_eq!(bots.about().build, "ee2b9ef6-0123456789abcdef");
}

#[test]
fn the_time_left_follows_from_the_finished_games() {
    let minute = Duration::from_secs(60);
    assert_eq!(seconds_left(minute, 0, 500), None);
    assert_eq!(seconds_left(minute, 100, 500), Some(240));
    assert_eq!(seconds_left(minute, 500, 500), Some(0));
}

/// An app folder with the card data of `names` from the engine's fixture. Its
/// lines are put together here, because the engine's own reader for them is a
/// feature with which the Windows build would compile the engine a second time.
fn app_with(folder: &Path, names: &[&str]) {
    let fixture = "../engine/tests/fixtures/integration_cards";
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join(fixture);
    let keys: Vec<String> = names
        .iter()
        .map(|name| format!(r#"{{"key":"{name}","#).to_lowercase())
        .collect();
    let mut cards = serde_json::Map::new();
    for shard in fs::read_dir(fixture).unwrap() {
        let shard = shard.unwrap().path();
        if shard.extension().is_none_or(|kind| kind != "jsonl") {
            continue;
        }
        let shard = fs::read_to_string(shard).unwrap();
        let wanted = |line: &&str| keys.iter().any(|key| line.starts_with(key));
        for line in shard.lines().filter(wanted) {
            let mut line: serde_json::Value = serde_json::from_str(line).unwrap();
            let key = line["key"].as_str().unwrap().to_owned();
            cards.insert(key, line["card"].take());
        }
    }
    assert_eq!(cards.len(), names.len(), "every card is in the fixture");
    let file = "card-data-0123456789abcdef.json";
    fs::write(folder.join(file), serde_json::to_vec(&cards).unwrap()).unwrap();
    let build = serde_json::json!({ "build": "ee2b9ef6", "cards": format!("/{file}") });
    fs::write(folder.join("build.json"), build.to_string()).unwrap();
}

/// The one test with the engine and the bot. How they play is tested in `solo-bots`.
#[test]
fn three_real_games_are_played_kept_replayed_and_compared() {
    let folder = tempdir().unwrap();
    app_with(folder.path(), &["Isamaru, Hound of Konda", "Plains"]);
    let deck = PlayerDeckList {
        main_deck: vec!["Plains".to_owned(); 99],
        commander: vec!["Isamaru, Hound of Konda".to_owned()],
        ..PlayerDeckList::default()
    };
    let settings = |games| RunSettings {
        deck_name: "Hounds".to_owned(),
        deck_list: DeckList {
            player: deck.clone(),
            opponent: deck.clone(),
            ..DeckList::default()
        },
        games,
        plan: Default::default(),
    };
    // One after the other and side by side, the same games come out.
    let [alone, together] = [1, 3].map(|threads| {
        let bots = Bots::for_app(folder.path(), folder.path().join("runs"), threads);
        let refused = bots.start(settings(0));
        assert_eq!(refused, Err(Refusal::Settings(SettingsProblem::Games)));
        let id = bots.start(settings(3)).unwrap().id;
        let end = Instant::now() + Duration::from_secs(600);
        while bots.results(&id).unwrap().header.state == RunState::Running {
            assert!(Instant::now() < end, "three games in ten minutes");
            std::thread::sleep(Duration::from_millis(50));
        }
        (bots, id)
    });
    let results = |(bots, id): &(Bots, RunId)| bots.results(id).unwrap();
    let (first, second) = (results(&alone), results(&together));
    assert_eq!(
        (first.header.state, first.header.counted),
        (RunState::Done, 3)
    );
    assert_eq!(first.summary, second.summary);
    assert_eq!(first.games, second.games);
    assert_eq!(first.summary.won, 3, "{:?}", first.games);

    let replay = alone.0.replay(&alone.1, 2).unwrap();
    assert_eq!(replay.matches, Matches::Same);
    let actions = replay.recording.replay.actions.len();
    assert!(actions > 0 && actions == replay.recording.log.len());

    let deck_list = || settings(1).deck_list;
    let asked = DeckAndPlan {
        deck_list: deck_list(),
        plan: GamePlan {
            rules: vec![PlanRule::PlayEarly {
                card: "Greed".to_owned(),
            }],
        },
    };
    let choices = alone.0.plan_choices(&asked).unwrap();
    assert_eq!(choices.missing, [["Greed"]]);
    assert_eq!(choices.cards, ["Isamaru, Hound of Konda", "Plains"]);
    assert_eq!(choices.subtypes, ["Dog", "Plains"]);
    let suggested = alone.0.suggest_plan(deck_list()).unwrap();
    assert_eq!(suggested.cards()[0], "Isamaru, Hound of Konda");
    let refused = alone.0.suggest_plan(DeckList {
        ai_decks: vec![deck.clone(); 3],
        ..deck_list()
    });
    assert_eq!(refused, Err(Refusal::Settings(SettingsProblem::Opponents)));

    let compared = alone.0.compare(&alone.1, &together.1).unwrap();
    assert_eq!((compared.games, compared.turns.value), (3, 0.0));
    assert!(compared.change.cards_in.is_empty());
    let kept = Store::new(folder.path().join("runs"))
        .stored(&alone.1)
        .unwrap();
    assert_eq!(kept.cards.cards.len(), 100);
}

#[test]
fn an_id_can_not_lead_out_of_the_folder() {
    for id in [
        "",
        "..",
        "../runs",
        "1/2",
        "1\\2",
        "C:",
        "20261225-210000-01 ",
        "é",
    ] {
        assert!(RunId::try_from(id.to_owned()).is_err(), "{id:?}");
    }
    let id = RunId::try_from("20261225-210000-01".to_owned()).unwrap();
    assert_eq!(serde_json::to_value(&id).unwrap(), "20261225-210000-01");
    assert!(serde_json::from_str::<RunId>(r#""../1""#).is_err());
}
