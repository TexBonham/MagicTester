use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};

use solo_bots::report::{Ending, SettingsProblem};
use tempfile::tempdir;

use super::fake::{game, never_ends, settings, until, won, Fake};
use super::store::{RunId, Store};
use super::{Bots, Refusal, RunHeader, RunState};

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

#[test]
fn a_game_that_ends_after_the_stop_is_left_out() {
    let folder = tempdir().unwrap();
    let go = Arc::new(AtomicBool::new(false));
    let played = Arc::new(AtomicUsize::new(0));
    let (gate, count) = (Arc::clone(&go), Arc::clone(&played));
    let fake = Fake::new(folder.path(), 2, move |number| {
        if number > 4 {
            until("the gate opens", || gate.load(Ordering::SeqCst));
        }
        count.fetch_add(1, Ordering::SeqCst);
        won(8)
    });
    let id = fake.bots.start(settings(100)).unwrap().id;
    let results = || fake.bots.results(&id).unwrap();
    until("four games", || results().header.finished == 4);
    let stopped = fake.bots.stop(&id).unwrap();
    go.store(true, Ordering::SeqCst);
    wait_for_its_threads(&fake.bots);
    // The two that were being played, and no other.
    assert_eq!(played.load(Ordering::SeqCst), 6);
    assert_eq!(results().header, stopped);
    assert_eq!(results().games.len(), 4);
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
    assert_eq!(
        results.games[4].ending,
        Ending::Crashed {
            message: "a hole in the engine".to_owned()
        }
    );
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
    assert_eq!(header.typical_win, Some(8));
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
    assert_eq!(replay(&fake, 2).unwrap().header.seed, 2);
    for number in [0, 4] {
        assert_eq!(replay(&fake, number).unwrap_err(), Refusal::NotFound);
    }

    let same = Fake::new(folder.path(), 1, won);
    assert_eq!(replay(&same, 3).unwrap().header.seed, 3);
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
    std::fs::write(app.join("card-data-0123456789abcdef.json"), "{}").unwrap();
    assert_eq!(build(), "ee2b9ef6-0123456789abcdef");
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
