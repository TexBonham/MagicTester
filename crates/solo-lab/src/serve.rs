//! Serves a built copy of the web client from a folder, on this computer only.

use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::extract::Request;
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use tower_http::services::ServeDir;

/// Where a running solo-lab says what it is, so that a second one can find it.
const HEALTH_PATH: &str = "/solo/health";
const HEALTH_BODY: &str = "solo-lab";
/// The app's build names itself in this file (`buildManifest` in `client/vite.config.ts`).
pub const BUILD_FILE: &str = "build.json";
/// A server on this computer answers at once; anything slower is not ours.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(2);

/// The outcome of asking for a server on a port.
#[derive(Debug)]
pub enum Started {
    /// This process owns the port and should serve on the listener.
    Serving(TcpListener),
    /// Another solo-lab already serves this build on the port, so there is nothing to start.
    AlreadyRunning,
    /// Another solo-lab serves the port, with a different build of the app or one it cannot name.
    OtherBuildRunning,
}

/// Serves `dir` with the caching of the project's own web image
/// (`client/deploy/phase-web/nginx.conf`). Routing differs in one way: a
/// missing file is a 404 here, where that image answers with the app page.
pub fn app_router(dir: PathBuf) -> Router {
    let index = dir.join("index.html");
    let page = move |request: Request| app_page(index.clone(), request);
    Router::new()
        .route(HEALTH_PATH, get(|| async { HEALTH_BODY }))
        .fallback_service(ServeDir::new(dir).fallback(get(page)))
        .layer(middleware::from_fn(set_cache_policy))
}

/// The app does its own routing, so a path that is not a file gets the app
/// page. A path that names a file gets a 404: a page sent in place of a script
/// would fail later and hide the cause.
async fn app_page(index: PathBuf, request: Request) -> Response {
    let names_a_file = request
        .uri()
        .path()
        .rsplit('/')
        .next()
        .is_some_and(|name| name.contains('.'));
    if names_a_file {
        return StatusCode::NOT_FOUND.into_response();
    }
    match tokio::fs::read(&index).await {
        Ok(page) => ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], page).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Files under `/assets/` carry a fingerprint in their name and never change.
/// Everything else is checked again, so an updated folder takes effect. It is
/// sent again too: the date in `If-Modified-Since` only says that the browser's
/// copy is newer, which it also is after going back to an earlier download.
async fn set_cache_policy(mut request: Request, next: Next) -> Response {
    let policy = if request.uri().path().starts_with("/assets/") {
        "public, max-age=31536000, immutable"
    } else {
        request.headers_mut().remove(header::IF_MODIFIED_SINCE);
        "public, max-age=0, must-revalidate"
    };
    let mut response = next.run(request).await;
    if response.status().is_success() {
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static(policy));
    }
    response
}

/// Takes `port` on this computer only, to serve the app in `dir`, or finds the solo-lab that has it.
pub async fn start(port: u16, dir: &Path) -> io::Result<Started> {
    match TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port))).await {
        Ok(listener) => Ok(Started::Serving(listener)),
        Err(error) if error.kind() == io::ErrorKind::AddrInUse && is_solo_lab(port).await => {
            let running = ask(port, &format!("/{BUILD_FILE}")).await;
            let own = tokio::fs::read_to_string(dir.join(BUILD_FILE)).await.ok();
            Ok(if running.is_some() && running == own {
                Started::AlreadyRunning
            } else {
                Started::OtherBuildRunning
            })
        }
        Err(error) => Err(error),
    }
}

async fn is_solo_lab(port: u16) -> bool {
    ask(port, HEALTH_PATH).await.as_deref() == Some(HEALTH_BODY)
}

/// What the server on `port` of this computer has at `path`, if it has it.
async fn ask(port: u16, path: &str) -> Option<String> {
    let exchange = async {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await?;
        let request =
            format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).await?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await?;
        io::Result::Ok(answer)
    };
    let answer = timeout(ANSWER_TIMEOUT, exchange).await.ok()?.ok()?;
    let (head, body) = answer.split_once("\r\n\r\n")?;
    head.starts_with("HTTP/1.1 200 ").then(|| body.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{header, request, Request, Response, StatusCode};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    struct Site {
        root: tempfile::TempDir,
    }

    impl Site {
        /// An app folder with a private file sitting right beside it.
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let app = root.path().join("app");
            std::fs::create_dir_all(app.join("assets")).unwrap();
            std::fs::write(app.join("index.html"), "<title>phase</title>").unwrap();
            std::fs::write(app.join("sw.js"), "// one").unwrap();
            std::fs::write(app.join("engine_wasm_bg.wasm"), b"\0asm").unwrap();
            std::fs::write(app.join("assets/index-abc123.js"), "1").unwrap();
            std::fs::write(root.path().join("private.txt"), "secret").unwrap();
            Self { root }
        }

        /// An app folder as the app's build leaves it, with the build's name in it.
        fn of_build(build: &str) -> Self {
            let site = Self::new();
            let manifest = format!(r#"{{"build":"{build}"}}"#);
            std::fs::write(site.app().join("build.json"), manifest).unwrap();
            site
        }

        fn app(&self) -> PathBuf {
            self.root.path().join("app")
        }

        async fn get(&self, path: &str) -> Response<Body> {
            self.answer(Request::get(path)).await
        }

        async fn answer(&self, request: request::Builder) -> Response<Body> {
            app_router(self.app())
                .oneshot(request.body(Body::empty()).unwrap())
                .await
                .unwrap()
        }

        /// Serves this folder on a free port, as a window left open does.
        async fn leave_running(&self) -> u16 {
            let Started::Serving(listener) = start(0, &self.app()).await.unwrap() else {
                panic!("a free port must be served");
            };
            let port = listener.local_addr().unwrap().port();
            let app = app_router(self.app());
            tokio::spawn(async move { axum::serve(listener, app).await });
            port
        }
    }

    async fn text(response: Response<Body>) -> String {
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    fn header_of(response: &Response<Body>, name: header::HeaderName) -> &str {
        response.headers()[name].to_str().unwrap()
    }

    #[tokio::test]
    async fn app_routes_return_the_app_page() {
        let site = Site::new();
        for path in ["/", "/setup", "/game/0b1c?mode=ai&difficulty=Passive"] {
            let response = site.get(path).await;
            assert_eq!(response.status(), StatusCode::OK, "{path}");
            assert_eq!(text(response).await, "<title>phase</title>", "{path}");
        }
    }

    #[tokio::test]
    async fn a_missing_file_is_not_answered_with_the_app_page() {
        let site = Site::new();
        for path in ["/missing.js", "/assets/gone.css"] {
            assert_eq!(
                site.get(path).await.status(),
                StatusCode::NOT_FOUND,
                "{path}"
            );
        }
    }

    #[tokio::test]
    async fn the_engine_is_served_as_wasm() {
        let response = Site::new().get("/engine_wasm_bg.wasm").await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_of(&response, header::CONTENT_TYPE),
            "application/wasm"
        );
    }

    #[tokio::test]
    async fn only_fingerprinted_assets_are_kept_by_the_browser() {
        let site = Site::new();
        let asset = site.get("/assets/index-abc123.js").await;
        assert!(header_of(&asset, header::CACHE_CONTROL).contains("immutable"));
        for path in ["/", "/engine_wasm_bg.wasm"] {
            let response = site.get(path).await;
            assert!(
                header_of(&response, header::CACHE_CONTROL).contains("must-revalidate"),
                "{path}"
            );
        }
    }

    /// Going back to an earlier download puts older files behind the same address.
    #[tokio::test]
    async fn a_file_older_than_the_browsers_copy_is_still_sent() {
        let site = Site::new();
        let ask = |path| {
            site.answer(
                Request::get(path)
                    .header(header::IF_MODIFIED_SINCE, "Fri, 01 Jan 2100 00:00:00 GMT"),
            )
        };
        for path in ["/", "/index.html", "/sw.js"] {
            assert_eq!(ask(path).await.status(), StatusCode::OK, "{path}");
        }
        assert_eq!(text(ask("/sw.js").await).await, "// one");
        // A fingerprinted name is one content for good, whatever its date.
        assert_eq!(
            ask("/assets/index-abc123.js").await.status(),
            StatusCode::NOT_MODIFIED
        );
    }

    #[tokio::test]
    async fn nothing_outside_the_folder_is_served() {
        let site = Site::new();
        for path in [
            "/../private.txt",
            "/%2e%2e/private.txt",
            "/..%2fprivate.txt",
        ] {
            let response = site.get(path).await;
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        }
    }

    #[tokio::test]
    async fn the_server_only_listens_on_this_computer() {
        let Started::Serving(listener) = start(0, &Site::new().app()).await.unwrap() else {
            panic!("a free port must be served");
        };
        assert!(listener.local_addr().unwrap().ip().is_loopback());
    }

    #[tokio::test]
    async fn a_second_start_of_the_same_build_finds_the_first() {
        let first = Site::of_build("aaa");
        let port = first.leave_running().await;
        // Another copy of the same download counts as the same.
        let second = start(port, &Site::of_build("aaa").app()).await.unwrap();
        assert!(matches!(second, Started::AlreadyRunning), "{second:?}");
    }

    #[tokio::test]
    async fn a_new_download_finds_the_window_of_another_build() {
        let older = Site::of_build("aaa");
        let port = older.leave_running().await;
        let newer = start(port, &Site::of_build("bbb").app()).await.unwrap();
        assert!(matches!(newer, Started::OtherBuildRunning), "{newer:?}");
    }

    #[tokio::test]
    async fn a_running_copy_that_does_not_name_its_build_is_another_one() {
        let unnamed = Site::new();
        let port = unnamed.leave_running().await;
        for site in [Site::of_build("aaa"), Site::new()] {
            let started = start(port, &site.app()).await.unwrap();
            assert!(matches!(started, Started::OtherBuildRunning), "{started:?}");
        }
    }

    #[tokio::test]
    async fn a_port_held_by_another_program_is_an_error() {
        let other = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = other.local_addr().unwrap().port();
        let app = Router::new().fallback(|| async { "something else" });
        tokio::spawn(async move { axum::serve(other, app).await });
        assert_eq!(
            start(port, &Site::new().app()).await.unwrap_err().kind(),
            io::ErrorKind::AddrInUse
        );
    }
}
