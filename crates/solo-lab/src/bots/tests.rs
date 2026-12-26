use std::fs::File;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::time::{Duration, SystemTime};

use solo_bots::report::{Ending, SettingsProblem};
use tempfile::tempdir;

use super::fake::{game, never_ends, settings, until, won, Fake};
use super::store::{RunId, Store};
use super::{seconds_left, Bots, Refusal, RunHeader, RunState};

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
    assert_eq!(std::fs::read_to_string(games).unwrap().lines().count(), 40);
    let later = Fake::new(folder.path(), 4, won);
    assert_eq!(later.bots.runs().unwrap(), [ended]);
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
        ["run.json", "games.jsonl"].map(|file| std::fs::read_to_string(run.join(file)).unwrap())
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
    assert_eq!(fake.bots.runs().unwrap().len(), 1);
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
    assert_eq!(fake.bots.runs().unwrap().len(), 1);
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
        let runs = || fake.bots.runs().unwrap();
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
        until("the run is listed", || {
            !fake.bots.runs().unwrap().is_empty()
        });
        let id = fake.bots.runs().unwrap()[0].id.clone();
        let stopped = fake.bots.stop(&id).unwrap();
        assert_eq!((stopped.state, stopped.finished), (RunState::Stopped, 0));
        loaded.store(true, Ordering::SeqCst);
        assert_eq!(start.join().unwrap().unwrap(), stopped);
        stopped
    });
    wait_for_its_threads(&fake.bots);
    let later = Fake::new(folder.path(), 1, won);
    for bots in [&fake.bots, &later.bots] {
        assert_eq!(bots.runs().unwrap(), std::slice::from_ref(&stopped));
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
    assert_eq!(fake.bots.runs().unwrap(), []);
    let id = fake.bots.start(settings(2)).unwrap().id;
    assert_eq!(wait_for_the_end(&fake.bots, &id).state, RunState::Done);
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
    assert_eq!(fake.bots.replay(&id, 2).unwrap().replay.header.seed, 2);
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
    assert_eq!(fake.bots.runs().unwrap()[0].finished, 3);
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
    let mut kept = std::fs::read(&games).unwrap();
    kept.extend_from_slice(cut);
    std::fs::write(&games, kept).unwrap();

    let later = Fake::of_build("bbb", folder.path(), 1, won);
    let [header] = later.bots.runs().unwrap().try_into().unwrap();
    assert_eq!((header.state, header.finished), (RunState::Stopped, 3));
    assert_eq!((header.counted, header.typical_win), (3, Some(8)));
    assert_eq!(header.build, "aaa");
    let results = later.bots.results(&id).unwrap();
    assert_eq!((results.header, results.games.len()), (header, 3));
    // It stays that way, and nothing is played for it.
    assert_eq!(Store::open(folder.path().into()).list().unwrap().len(), 1);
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
    std::fs::write(games, lines.concat()).unwrap();
    let later = Fake::new(folder.path(), 1, won);
    let header = &later.bots.runs().unwrap()[0];
    assert_eq!((header.state, header.finished), (RunState::Done, 2));
}

#[test]
fn what_is_not_a_run_is_left_alone() {
    let folder = tempdir().unwrap();
    for other in ["20261225-210000-01", "photos", "20261225-220000-01"] {
        std::fs::create_dir(folder.path().join(other)).unwrap();
    }
    let unreadable = folder.path().join("20261225-220000-01/run.json");
    std::fs::write(&unreadable, "{").unwrap();
    std::fs::write(folder.path().join("notes.txt"), "mine").unwrap();
    let fake = Fake::new(folder.path(), 1, won);
    assert_eq!(fake.bots.runs().unwrap(), []);
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 4);
    assert_eq!(std::fs::read_to_string(unreadable).unwrap(), "{");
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
    let listed: Vec<RunId> = fake
        .bots
        .runs()
        .unwrap()
        .into_iter()
        .map(|run| run.id)
        .collect();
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
    assert_eq!(fake.bots.runs().unwrap(), []);
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
    assert!(fake.bots.start(settings(1)).is_ok());
}

#[test]
fn the_card_data_is_loaded_once_and_not_before_the_first_run() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 3, won);
    let about = fake.bots.about();
    assert_eq!((about.threads, about.turn_limit), (3, 20));
    assert_eq!(about.max_games, 5_000);
    assert_eq!(fake.bots.runs().unwrap(), []);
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
    assert_eq!(fake.bots.runs().unwrap().len(), 1);
    fake.bots.delete(&kept).unwrap();
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
}

#[test]
fn a_game_is_only_played_again_by_the_build_that_played_it() {
    let folder = tempdir().unwrap();
    let fake = Fake::new(folder.path(), 1, won);
    let id = fake.bots.start(settings(3)).unwrap().id;
    wait_for_the_end(&fake.bots, &id);
    let replay = |fake: &Fake, number| fake.bots.replay(&id, number);
    assert_eq!(replay(&fake, 2).unwrap().replay.header.seed, 2);
    for number in [0, 4] {
        assert_eq!(replay(&fake, number).unwrap_err(), Refusal::NotFound);
    }

    let same = Fake::new(folder.path(), 1, won);
    assert_eq!(replay(&same, 3).unwrap().replay.header.seed, 3);
    let other = Fake::of_build("bbb", folder.path(), 1, won);
    assert_eq!(replay(&other, 3).unwrap_err(), Refusal::OtherBuild);
    assert_eq!(other.loaded(), 0);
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
    std::fs::create_dir(&app).unwrap();
    std::fs::write(app.join("card-data-meta.json"), "{}").unwrap();
    let bots = Bots::for_app(&app, folder.path().join("runs"), 2);
    assert_eq!(bots.about().threads, 2);
    assert_eq!(bots.runs().unwrap(), []);
    let Err(Refusal::NoCardData { reason }) = bots.start(settings(2)) else {
        panic!("a run without card data");
    };
    assert!(reason.contains("card data"), "{reason}");
    assert!(reason.contains(app.to_str().unwrap()), "{reason}");
    assert_eq!(bots.runs().unwrap(), []);
}

/// The card data decides how a game goes as much as the program does.
#[test]
fn a_build_is_named_by_the_app_and_its_card_data() {
    let folder = tempdir().unwrap();
    let app = folder.path();
    let build = || Bots::for_app(app, app.join("runs"), 1).about().build;
    std::fs::write(app.join("build.json"), r#"{"build":"ee2b9ef6"}"#).unwrap();
    let first = File::create(app.join("card-data-0123456789abcdef.json")).unwrap();
    assert_eq!(build(), "ee2b9ef6-0123456789abcdef");
    // A newer download that was unzipped over the old one.
    let hour = Duration::from_secs(3600);
    first.set_modified(SystemTime::now() - hour).unwrap();
    std::fs::write(app.join("card-data-0000000000000000.json"), "{}").unwrap();
    assert_eq!(build(), "ee2b9ef6-0000000000000000");
}

#[test]
fn the_time_left_follows_from_the_finished_games() {
    let minute = Duration::from_secs(60);
    assert_eq!(seconds_left(minute, 0, 500), None);
    assert_eq!(seconds_left(minute, 100, 500), Some(240));
    assert_eq!(seconds_left(minute, 500, 500), Some(0));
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
