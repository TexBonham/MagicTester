//! The API of the bot runs, under `/solo/bots`, for the app on this computer.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{middleware, Json, Router};
use serde::de::DeserializeOwned;
use serde::Deserialize;

use super::guard::only_the_app;
use super::store::RunId;
use super::{About, Bots, Refusal};

const PATH: &str = "/solo/bots";
/// Four decks with their names and pictures are a small part of it.
const LARGEST_BODY: usize = 1 << 20;

/// Adds the API to the server of the app, which the browser opens on `port`, and
/// keeps both out of the frames of other websites.
pub fn with_bots(app: Router, bots: Arc<Bots>, port: u16) -> Router {
    let api = Router::new()
        .route("/", get(about))
        .route("/runs", get(runs).post(start))
        .route("/runs/{id}", get(results).delete(delete))
        .route("/runs/{id}/stop", post(stop))
        .route("/runs/{id}/games/{number}/replay", get(replay))
        .route("/compare", get(compare))
        .route("/plan", post(suggest_plan))
        .route("/plan/choices", post(plan_choices))
        .fallback(|| async { Refusal::NotFound })
        .layer(DefaultBodyLimit::max(LARGEST_BODY))
        // The last layer is the first to see a request.
        .layer(middleware::from_fn_with_state(port, only_the_app))
        .with_state(bots);
    app.nest(PATH, api)
        .layer(middleware::map_response(only_in_its_own_frame))
}

/// Another website could show the app in an invisible frame and lead the
/// player's click to a button of it.
async fn only_in_its_own_frame(mut response: Response) -> Response {
    let policy = HeaderValue::from_static("frame-ancestors 'self'");
    response
        .headers_mut()
        .insert(header::CONTENT_SECURITY_POLICY, policy);
    response
}

/// Does `work` beside the server's own threads and makes its answer there: it
/// reads the disk, loads the cards or plays a game, and the answer can be a few
/// megabytes. It is finished even if the page doesn't wait for it.
async fn aside<T: IntoResponse>(
    bots: Arc<Bots>,
    work: impl FnOnce(&Bots) -> Result<T, Refusal> + Send + 'static,
) -> Response {
    tokio::task::spawn_blocking(move || work(&bots).into_response())
        .await
        .unwrap_or_else(|error| {
            let reason = error.to_string();
            Refusal::Failed { reason }.into_response()
        })
}

/// An id that can't be one is the id of no run.
fn id_of(text: String) -> Result<RunId, Refusal> {
    RunId::try_from(text).map_err(|_| Refusal::NotFound)
}

async fn about(State(bots): State<Arc<Bots>>) -> Json<About> {
    Json(bots.about())
}

async fn runs(State(bots): State<Arc<Bots>>) -> Response {
    aside(bots, |bots| bots.runs().map(Json)).await
}

fn understood<T: DeserializeOwned>(body: &Bytes) -> Result<T, Refusal> {
    serde_json::from_slice(body).map_err(|error| Refusal::NotUnderstood {
        reason: error.to_string(),
    })
}

async fn suggest_plan(State(bots): State<Arc<Bots>>, body: Bytes) -> Response {
    aside(bots, move |bots| {
        bots.suggest_plan(understood(&body)?).map(Json)
    })
    .await
}

async fn plan_choices(State(bots): State<Arc<Bots>>, body: Bytes) -> Response {
    aside(bots, move |bots| {
        bots.plan_choices(&understood(&body)?).map(Json)
    })
    .await
}

async fn start(State(bots): State<Arc<Bots>>, body: Bytes) -> Response {
    aside(bots, move |bots| {
        let run = bots.start(understood(&body)?)?;
        Ok((StatusCode::CREATED, Json(run)))
    })
    .await
}

async fn results(State(bots): State<Arc<Bots>>, Path(id): Path<String>) -> Response {
    aside(bots, |bots| bots.results(&id_of(id)?).map(Json)).await
}

async fn stop(State(bots): State<Arc<Bots>>, Path(id): Path<String>) -> Response {
    aside(bots, |bots| bots.stop(&id_of(id)?).map(Json)).await
}

async fn delete(State(bots): State<Arc<Bots>>, Path(id): Path<String>) -> Response {
    aside(bots, |bots| {
        bots.delete(&id_of(id)?)?;
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

async fn replay(
    State(bots): State<Arc<Bots>>,
    Path((id, number)): Path<(String, u32)>,
) -> Response {
    aside(bots, move |bots| bots.replay(&id_of(id)?, number).map(Json)).await
}

#[derive(Deserialize)]
struct TwoRuns {
    first: String,
    second: String,
}

async fn compare(State(bots): State<Arc<Bots>>, Query(runs): Query<TwoRuns>) -> Response {
    aside(bots, |bots| {
        let (first, second) = (id_of(runs.first)?, id_of(runs.second)?);
        bots.compare(&first, &second).map(Json)
    })
    .await
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        let status = match self {
            Self::Settings(_) | Self::NotUnderstood { .. } => StatusCode::BAD_REQUEST,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::AnotherRunIsGoingOn { .. }
            | Self::StillRunning
            | Self::OtherBuild
            | Self::Unreadable => StatusCode::CONFLICT,
            Self::NoCardData { .. } => StatusCode::SERVICE_UNAVAILABLE,
            Self::Failed { .. } => StatusCode::INTERNAL_SERVER_ERROR,
        };
        (status, Json(self)).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::super::fake::{never_ends, settings, until, won, Fake};
    use super::*;
    use crate::serve::app_router;
    use axum::body::Body;
    use axum::http::{header, HeaderMap, Method, Request, StatusCode};
    use http_body_util::BodyExt;
    use serde_json::{json, Value};
    use solo_bots::report::Ending;
    use tempfile::TempDir;
    use tower::ServiceExt;

    const PORT: u16 = 5180;
    const HERE: &str = "localhost:5180";

    struct Site {
        folder: TempDir,
        fake: Fake,
    }

    struct Answer {
        status: StatusCode,
        headers: HeaderMap,
        text: String,
    }

    impl Answer {
        fn json(&self) -> Value {
            serde_json::from_str(&self.text).unwrap_or_else(|_| panic!("not JSON: {}", self.text))
        }
    }

    impl Site {
        fn new(play: impl Fn(u32) -> Ending + Send + Sync + 'static) -> Self {
            let folder = tempfile::tempdir().unwrap();
            std::fs::create_dir(folder.path().join("app")).unwrap();
            std::fs::write(folder.path().join("app/index.html"), "<title>phase</title>").unwrap();
            let fake = Fake::new(&folder.path().join("runs"), 1, play);
            Self { folder, fake }
        }

        async fn send(&self, request: Request<Body>) -> Answer {
            self.send_on(PORT, request).await
        }

        async fn send_on(&self, port: u16, request: Request<Body>) -> Answer {
            let app = app_router(self.folder.path().join("app"));
            let response = with_bots(app, Arc::clone(&self.fake.bots), port)
                .oneshot(request)
                .await
                .unwrap();
            let (head, body) = response.into_parts();
            let bytes = body.collect().await.unwrap().to_bytes();
            Answer {
                status: head.status,
                headers: head.headers,
                text: String::from_utf8(bytes.to_vec()).unwrap(),
            }
        }

        async fn get(&self, path: &str) -> Answer {
            let request = Request::get(path).header(header::HOST, HERE);
            self.send(request.body(Body::empty()).unwrap()).await
        }

        async fn change(&self, method: Method, path: &str, body: impl Into<Body>) -> Answer {
            let headers = [
                ("host", HERE),
                ("origin", "http://localhost:5180"),
                ("content-type", "application/json"),
            ];
            self.send(request(method, path, &headers, body)).await
        }

        async fn start(&self, games: u32) -> Answer {
            let body = serde_json::to_string(&settings(games)).unwrap();
            self.change(Method::POST, "/solo/bots/runs", body).await
        }

        async fn start_id(&self, games: u32) -> String {
            let id = self.start(games).await.json()["id"].clone();
            id.as_str().unwrap().to_owned()
        }

        async fn wait_until_done(&self, id: &str) {
            let id = super::super::RunId::try_from(id.to_owned()).unwrap();
            until("the end of the run", || {
                self.fake
                    .bots
                    .results(&id)
                    .unwrap()
                    .header
                    .seconds_left
                    .is_none()
                    && self.fake.bots.results(&id).unwrap().header.finished > 0
            });
        }
    }

    fn request(
        method: Method,
        path: &str,
        headers: &[(&str, &str)],
        body: impl Into<Body>,
    ) -> Request<Body> {
        let mut request = Request::builder().method(method).uri(path);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        request.body(body.into()).unwrap()
    }

    #[tokio::test]
    async fn the_program_says_what_it_can_do() {
        let site = Site::new(won);
        let answer = site.get("/solo/bots").await;
        assert_eq!(answer.status, StatusCode::OK);
        assert_eq!(
            answer.json(),
            json!({
                "build": "aaa",
                "threads": 1,
                "turn_limit": 20,
                "max_games": 5000,
                "plans": 1,
                "max_plan_rules": 100,
            })
        );
        assert_eq!(answer.headers[header::CACHE_CONTROL], "no-store");
    }

    #[tokio::test]
    async fn a_run_is_started_read_and_deleted() {
        let site = Site::new(|_| never_ends());
        assert_eq!(site.get("/solo/bots/runs").await.json(), json!([]));

        let started = site.start(3).await;
        assert_eq!(started.status, StatusCode::CREATED);
        let header = started.json();
        let id = header["id"].as_str().unwrap();
        let time = header["started"].as_str().unwrap();
        assert_eq!(
            header,
            json!({
                "id": id,
                "deck_name": "Goblins",
                "opponents": 2,
                "events": [{ "after_turn": 6, "card": "Wrath of God", "aim": "BestTarget" }],
                "plan_rules": 0,
                "games": 3,
                "finished": 0,
                "counted": 0,
                "turn_limit": 20,
                "state": "Running",
                "started": time,
                "seconds": 0,
                "seconds_left": null,
                "build": "aaa",
                "typical_win": null,
            })
        );
        // 2026-12-25T21:30:45Z and 20261225-213045-01
        assert!(time.len() == 20 && time.ends_with('Z'), "{time}");
        assert_eq!(
            id,
            time.replace(['-', ':', 'Z'], "").replace('T', "-") + "-01"
        );

        let path = format!("/solo/bots/runs/{id}");
        let second = site.start(3).await;
        assert_eq!(second.status, StatusCode::CONFLICT);
        let going_on = json!({ "type": "AnotherRunIsGoingOn", "id": id });
        assert_eq!(second.json(), going_on);
        let deleted = site.change(Method::DELETE, &path, "").await;
        assert_eq!(deleted.status, StatusCode::CONFLICT);
        assert_eq!(deleted.json(), json!({ "type": "StillRunning" }));

        let stopped = site.change(Method::POST, &format!("{path}/stop"), "").await;
        assert_eq!(stopped.status, StatusCode::OK);
        assert_eq!(stopped.json()["state"], "Stopped");
        assert_eq!(
            site.get("/solo/bots/runs").await.json(),
            json!([stopped.json()])
        );
        let deleted = site.change(Method::DELETE, &path, "").await;
        assert_eq!(
            (deleted.status, deleted.text.as_str()),
            (StatusCode::NO_CONTENT, "")
        );
        assert_eq!(site.get(&path).await.status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn results_a_replay_and_a_comparison_are_answered() {
        let site = Site::new(won);
        let id = site.start_id(2).await;
        site.wait_until_done(&id).await;
        let results = site.get(&format!("/solo/bots/runs/{id}")).await.json();
        assert_eq!(results["header"]["state"], "Done");
        assert_eq!(results["summary"]["won"], 2);
        let ending =
            |turn| json!({ "type": "Won", "turn": turn, "reasons": ["LifeTotal"], "card": null });
        assert_eq!(
            results["games"],
            json!([
                { "number": 1, "ending": ending(1) },
                { "number": 2, "ending": ending(2) },
            ])
        );

        let replay = site
            .get(&format!("/solo/bots/runs/{id}/games/2/replay"))
            .await;
        assert_eq!(replay.status, StatusCode::OK);
        assert_eq!(replay.json()["replay"]["header"]["seed"], 2);
        assert_eq!(replay.json()["log"], json!([[]]));
        assert_eq!(replay.json()["turn_starts"], json!([0]));
        assert_eq!(replay.json()["record"]["ending"], ending(2));
        assert_eq!(replay.json()["matches"], "Same");
        let missing = site
            .get(&format!("/solo/bots/runs/{id}/games/3/replay"))
            .await;
        assert_eq!(missing.status, StatusCode::NOT_FOUND);

        let compared = site
            .get(&format!("/solo/bots/compare?first={id}&second={id}"))
            .await;
        assert_eq!(compared.status, StatusCode::OK);
        let compared = compared.json();
        assert_eq!(compared["games"], 2);
        assert_eq!(compared["turns_difference"], "NotClear");
        assert_eq!(compared["change"]["events"], "Same");
    }

    #[tokio::test]
    async fn settings_that_can_not_be_played_are_a_problem() {
        let site = Site::new(won);
        let refused = site.start(0).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST);
        assert_eq!(refused.json(), json!({ "type": "Games" }));
        let mut long = serde_json::to_value(settings(1)).unwrap();
        let rule = json!({ "type": "PlayEarly", "card": "Krenko, Mob Boss" });
        long["plan"] = json!({ "rules": vec![rule; 101] });
        let refused = site
            .change(Method::POST, "/solo/bots/runs", long.to_string())
            .await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST);
        assert_eq!(refused.json(), json!({ "type": "PlanRules" }));
        for body in ["", "{", r#"{"games":5}"#] {
            let refused = site.change(Method::POST, "/solo/bots/runs", body).await;
            assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{body}");
            assert_eq!(refused.json()["type"], "NotUnderstood", "{body}");
        }
        let long = " ".repeat(2 << 20);
        let refused = site.change(Method::POST, "/solo/bots/runs", long).await;
        assert_eq!(refused.status, StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(site.get("/solo/bots/runs").await.json(), json!([]));
    }

    /// Goblins, as `settings` has them.
    fn deck() -> Value {
        serde_json::to_value(settings(1).deck_list).unwrap()
    }

    #[tokio::test]
    async fn a_plan_is_suggested_and_chosen_from_the_deck() {
        let site = Site::new(|_| never_ends());
        // Also while a run goes on.
        site.start(3).await;
        let suggested = site
            .change(Method::POST, "/solo/bots/plan", deck().to_string())
            .await;
        assert_eq!(suggested.status, StatusCode::OK);
        assert_eq!(
            suggested.json(),
            json!({ "rules": [{ "type": "PlayEarly", "card": "Krenko, Mob Boss" }] })
        );
        let question = json!({ "deck_list": deck(), "plan": suggested.json() });
        let choices = site
            .change(
                Method::POST,
                "/solo/bots/plan/choices",
                question.to_string(),
            )
            .await;
        assert_eq!(choices.status, StatusCode::OK);
        assert_eq!(
            choices.json(),
            json!({
                "cards": ["Krenko, Mob Boss", "Mountain"],
                "subtypes": ["Goblin"],
                "missing": [[]],
            })
        );
        assert_eq!(site.fake.loaded(), 1);
    }

    #[tokio::test]
    async fn a_plan_is_refused_for_what_a_run_is_refused_for() {
        let site = Site::new(won);
        let mut empty = deck();
        empty["player"]["main_deck"] = json!([]);
        let refused = site
            .change(Method::POST, "/solo/bots/plan", empty.to_string())
            .await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST);
        assert_eq!(
            refused.json(),
            json!({ "type": "NotACommanderDeck", "reason": "no cards" })
        );
        for path in ["/solo/bots/plan", "/solo/bots/plan/choices"] {
            for body in ["", "{", "[]", "5"] {
                let refused = site.change(Method::POST, path, body).await;
                assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{path} {body}");
                assert_eq!(refused.json()["type"], "NotUnderstood", "{path} {body}");
            }
        }
        assert_eq!(site.get("/solo/bots/runs").await.json(), json!([]));
    }

    /// Without this rule the run would say something about another plan than the
    /// one that the player sees.
    #[tokio::test]
    async fn a_plan_with_a_rule_that_this_version_does_not_know_is_refused() {
        let site = Site::new(won);
        let with = |rules: Value| {
            let mut body = serde_json::to_value(settings(1)).unwrap();
            body["plan"] = json!({ "rules": rules });
            body.to_string()
        };
        let known = json!({ "type": "PlayEarly", "card": "Krenko, Mob Boss" });
        for unknown in [
            json!({ "type": "PlayLate", "card": "Mountain" }),
            json!({ "type": "PlayEarly" }),
            json!({ "type": "SaveUntil", "card": "Mountain", "until": { "type": "Never" } }),
        ] {
            let body = with(json!([known, unknown]));
            let refused = site.change(Method::POST, "/solo/bots/runs", body).await;
            assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{unknown}");
            assert_eq!(refused.json()["type"], "NotUnderstood", "{unknown}");
        }
        assert_eq!(site.get("/solo/bots/runs").await.json(), json!([]));

        let body = with(json!([known]));
        let started = site.change(Method::POST, "/solo/bots/runs", body).await;
        assert_eq!(started.status, StatusCode::CREATED);
        assert_eq!(started.json()["plan_rules"], 1);
    }

    /// The page of a version from before there were plans sends none.
    #[tokio::test]
    async fn a_start_without_a_word_about_a_plan_has_none() {
        let site = Site::new(won);
        let mut body = serde_json::to_value(settings(1)).unwrap();
        body.as_object_mut().unwrap().remove("plan").unwrap();
        let started = site
            .change(Method::POST, "/solo/bots/runs", body.to_string())
            .await;
        assert_eq!(started.status, StatusCode::CREATED);
        assert_eq!(started.json()["plan_rules"], 0);
    }

    /// Every website in the player's browser can send these.
    #[tokio::test]
    async fn a_change_is_only_taken_from_the_app() {
        let site = Site::new(|_| never_ends());
        let host = ("host", HERE);
        let origin = ("origin", "http://localhost:5180");
        let json = ("content-type", "application/json");
        let foreign: &[&[(&str, &str)]] = &[
            &[host, json],
            &[host, json, ("origin", "https://example.com")],
            &[host, json, ("origin", "null")],
            &[host, json, ("origin", "http://localhost:5181")],
            &[host, json, ("origin", "https://localhost:5180")],
            &[host, json, ("origin", "http://localhost:5180.example.com")],
            &[host, json, ("origin", "localhost:5180")],
            // A name of the website's own that leads to this computer.
            &[
                ("host", "example.com:5180"),
                json,
                ("origin", "http://example.com:5180"),
            ],
            &[("host", "example.com:5180"), json, origin],
            &[("host", "localhost"), json, origin],
            &[json, origin],
            // What a form can send without asking first.
            &[host, origin],
            &[host, origin, ("content-type", "text/plain")],
            &[
                host,
                origin,
                ("content-type", "text/plain;application/json"),
            ],
            &[host, origin, json, ("sec-fetch-site", "cross-site")],
        ];
        let body = serde_json::to_string(&settings(5)).unwrap();
        for headers in foreign {
            for body in [body.clone(), " ".repeat(2 << 20)] {
                for path in [
                    "/solo/bots/runs",
                    "/solo/bots/plan",
                    "/solo/bots/plan/choices",
                ] {
                    let start = request(Method::POST, path, headers, body.clone());
                    let answer = site.send(start).await;
                    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{path} {headers:?}");
                }
            }
        }
        assert_eq!(site.fake.loaded(), 0);
        assert!(!site.folder.path().join("runs").exists());

        let id = site.start_id(5).await;
        for headers in foreign {
            for (method, path) in [
                (Method::POST, format!("/solo/bots/runs/{id}/stop")),
                (Method::DELETE, format!("/solo/bots/runs/{id}")),
            ] {
                let answer = site.send(request(method, &path, headers, "")).await;
                assert_eq!(answer.status, StatusCode::FORBIDDEN, "{path} {headers:?}");
            }
        }
        let runs = site.get("/solo/bots/runs").await.json();
        assert_eq!(runs[0]["state"], "Running");

        // The other name of this computer is as good.
        let headers = [
            ("host", "127.0.0.1:5180"),
            ("origin", "http://127.0.0.1:5180"),
            ("content-type", "application/json; charset=utf-8"),
            ("sec-fetch-site", "same-origin"),
        ];
        let stop = format!("/solo/bots/runs/{id}/stop");
        let answer = site.send(request(Method::POST, &stop, &headers, "")).await;
        assert_eq!(answer.status, StatusCode::OK);
    }

    /// A browser leaves this port out of both headers.
    #[tokio::test]
    async fn the_port_that_browsers_do_not_name_works_too() {
        let site = Site::new(won);
        let json = ("content-type", "application/json");
        let app: &[&[(&str, &str)]] = &[
            &[("host", "localhost"), json, ("origin", "http://localhost")],
            &[("host", "127.0.0.1"), json, ("origin", "http://127.0.0.1")],
            &[
                ("host", "localhost:80"),
                json,
                ("origin", "http://localhost:80"),
            ],
        ];
        let foreign: &[&[(&str, &str)]] = &[
            &[
                ("host", "localhost:5180"),
                json,
                ("origin", "http://localhost"),
            ],
            &[
                ("host", "localhost"),
                json,
                ("origin", "http://localhost:5180"),
            ],
            &[("host", "localhost"), json, ("origin", "https://localhost")],
            &[
                ("host", "localhost.example.com"),
                json,
                ("origin", "http://localhost"),
            ],
        ];
        // Past the guard, there is no such run.
        for (requests, status) in [
            (app, StatusCode::NOT_FOUND),
            (foreign, StatusCode::FORBIDDEN),
        ] {
            for headers in requests {
                let stop = request(Method::POST, "/solo/bots/runs/1/stop", headers, "");
                let answer = site.send_on(80, stop).await;
                assert_eq!(answer.status, status, "{headers:?}");
            }
        }
    }

    /// In an invisible frame a click on it would stop or delete a run, and that
    /// request comes from the app itself.
    #[tokio::test]
    async fn another_website_can_not_show_the_app_in_a_frame() {
        let site = Site::new(won);
        for path in [
            "/",
            "/bots",
            "/index.html",
            "/solo/bots",
            "/solo/bots/nothing",
            "/missing.js",
        ] {
            let policy = site.get(path).await.headers;
            let policy = policy.get(header::CONTENT_SECURITY_POLICY);
            let policy = policy.map(|value| value.to_str().unwrap());
            assert_eq!(policy, Some("frame-ancestors 'self'"), "{path}");
        }
    }

    #[tokio::test]
    async fn a_run_that_can_not_be_read_says_so() {
        let site = Site::new(won);
        let run = site.folder.path().join("runs/20261225-213045-01");
        std::fs::create_dir_all(&run).unwrap();
        std::fs::write(run.join("run.json"), r#"{"format":2,"name":"Goblins"}"#).unwrap();
        assert_eq!(
            site.get("/solo/bots/runs").await.json(),
            json!([{
                "id": "20261225-213045-01",
                "started": "2026-12-25T21:30:45Z",
                "state": "Unreadable",
            }])
        );
        let path = "/solo/bots/runs/20261225-213045-01";
        let results = site.get(path).await;
        assert_eq!(results.status, StatusCode::CONFLICT);
        assert_eq!(results.json(), json!({ "type": "Unreadable" }));
        let deleted = site.change(Method::DELETE, path, "").await;
        assert_eq!(deleted.status, StatusCode::NO_CONTENT);
        assert!(!run.exists());
    }

    #[tokio::test]
    async fn another_website_can_not_read_the_runs() {
        let site = Site::new(won);
        let id = site.start_id(1).await;
        site.wait_until_done(&id).await;
        let foreign: &[&[(&str, &str)]] = &[
            &[],
            &[("host", "example.com:5180")],
            &[("host", "localhost:5180.example.com")],
            &[("host", HERE), ("origin", "https://example.com")],
            &[("host", HERE), ("sec-fetch-site", "cross-site")],
            &[("host", HERE), ("sec-fetch-site", "same-site")],
        ];
        for path in [
            "/solo/bots".to_owned(),
            "/solo/bots/runs".to_owned(),
            format!("/solo/bots/runs/{id}"),
            format!("/solo/bots/runs/{id}/games/1/replay"),
            format!("/solo/bots/compare?first={id}&second={id}"),
            "/solo/bots/nothing".to_owned(),
        ] {
            for headers in foreign {
                let answer = site.send(request(Method::GET, &path, headers, "")).await;
                assert_eq!(answer.status, StatusCode::FORBIDDEN, "{path} {headers:?}");
                assert!(!answer.text.contains(&id), "{path}: {}", answer.text);
            }
        }
        // The address typed by the player.
        let typed = [("host", HERE), ("sec-fetch-site", "none")];
        let answer = site
            .send(request(Method::GET, "/solo/bots/runs", &typed, ""))
            .await;
        assert_eq!(answer.status, StatusCode::OK);
    }

    #[tokio::test]
    async fn an_id_never_leads_out_of_the_folder_of_the_runs() {
        let site = Site::new(won);
        // Beside the folder of the runs there is one that could be read as a run.
        let run = site.start_id(1).await;
        site.wait_until_done(&run).await;
        let run = site.folder.path().join("runs").join(run);
        std::fs::rename(run, site.folder.path().join("secret")).unwrap();
        for id in [
            "..%2fsecret",
            "..%5csecret",
            "%2e%2e%2fsecret",
            "secret",
            "20261225-210000-01",
        ] {
            for path in [
                format!("/solo/bots/runs/{id}"),
                format!("/solo/bots/runs/{id}/games/1/replay"),
                format!("/solo/bots/compare?first={id}&second={id}"),
            ] {
                assert_eq!(
                    site.get(&path).await.status,
                    StatusCode::NOT_FOUND,
                    "{path}"
                );
            }
            for (method, path) in [
                (Method::DELETE, format!("/solo/bots/runs/{id}")),
                (Method::POST, format!("/solo/bots/runs/{id}/stop")),
            ] {
                let answer = site.change(method, &path, "").await;
                assert_eq!(answer.status, StatusCode::NOT_FOUND, "{path}");
            }
        }
        for path in [
            "/solo/bots/runs/../secret",
            "/solo/bots/../../secret/run.json",
        ] {
            let answer = site.get(path).await;
            assert_eq!(answer.status, StatusCode::NOT_FOUND, "{path}");
        }
        assert!(site.folder.path().join("secret/run.json").exists());
    }

    #[tokio::test]
    async fn the_app_is_served_as_before() {
        let site = Site::new(won);
        // As a second start asks it, without the port.
        let ask = [("host", "127.0.0.1")];
        let health = site
            .send(request(Method::GET, "/solo/health", &ask, ""))
            .await;
        assert_eq!(
            (health.status, health.text.as_str()),
            (StatusCode::OK, "solo-lab")
        );
        for path in ["/", "/bots", "/solo"] {
            let page = site.get(path).await;
            assert_eq!(page.text, "<title>phase</title>", "{path}");
            assert!(page.headers[header::CACHE_CONTROL]
                .to_str()
                .unwrap()
                .contains("must-revalidate"));
        }
        assert_eq!(site.get("/missing.js").await.status, StatusCode::NOT_FOUND);
        // Not the app page, which the app couldn't read.
        let nothing = site.get("/solo/bots/nothing").await;
        assert_eq!(nothing.status, StatusCode::NOT_FOUND);
        assert_eq!(nothing.json(), json!({ "type": "NotFound" }));
    }
}
