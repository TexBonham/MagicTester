//! Serves a built copy of the web client from a folder, on this computer only.

use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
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
/// A server on this computer answers at once; anything slower is not ours.
const HEALTH_TIMEOUT: Duration = Duration::from_secs(2);

/// The outcome of asking for a server on a port.
#[derive(Debug)]
pub enum Started {
    /// This process owns the port and should serve on the listener.
    Serving(TcpListener),
    /// Another solo-lab already serves the port, so there is nothing to start.
    AlreadyRunning,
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
/// Everything else is checked again, so an updated folder takes effect.
async fn set_cache_policy(request: Request, next: Next) -> Response {
    let policy = if request.uri().path().starts_with("/assets/") {
        "public, max-age=31536000, immutable"
    } else {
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

/// Takes `port` on this computer only, or finds the solo-lab that has it.
pub async fn start(port: u16) -> io::Result<Started> {
    match TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port))).await {
        Ok(listener) => Ok(Started::Serving(listener)),
        Err(error) if error.kind() == io::ErrorKind::AddrInUse && is_solo_lab(port).await => {
            Ok(Started::AlreadyRunning)
        }
        Err(error) => Err(error),
    }
}

async fn is_solo_lab(port: u16) -> bool {
    let ask = async {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await?;
        let request =
            format!("GET {HEALTH_PATH} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).await?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await?;
        io::Result::Ok(answer)
    };
    let Ok(Ok(answer)) = timeout(HEALTH_TIMEOUT, ask).await else {
        return false;
    };
    answer
        .split_once("\r\n\r\n")
        .is_some_and(|(_, body)| body == HEALTH_BODY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{header, Request, Response, StatusCode};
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
            std::fs::write(app.join("engine_wasm_bg.wasm"), b"\0asm").unwrap();
            std::fs::write(app.join("assets/index-abc123.js"), "1").unwrap();
            std::fs::write(root.path().join("private.txt"), "secret").unwrap();
            Self { root }
        }

        async fn get(&self, path: &str) -> Response<Body> {
            app_router(self.root.path().join("app"))
                .oneshot(Request::get(path).body(Body::empty()).unwrap())
                .await
                .unwrap()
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
        let Started::Serving(listener) = start(0).await.unwrap() else {
            panic!("a free port must be served");
        };
        assert!(listener.local_addr().unwrap().ip().is_loopback());
    }

    #[tokio::test]
    async fn a_second_start_finds_the_first() {
        let site = Site::new();
        let Started::Serving(listener) = start(0).await.unwrap() else {
            panic!("a free port must be served");
        };
        let port = listener.local_addr().unwrap().port();
        let app = app_router(site.root.path().join("app"));
        tokio::spawn(async move { axum::serve(listener, app).await });
        assert!(matches!(
            start(port).await.unwrap(),
            Started::AlreadyRunning
        ));
    }

    #[tokio::test]
    async fn a_port_held_by_another_program_is_an_error() {
        let other = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = other.local_addr().unwrap().port();
        let app = Router::new().fallback(|| async { "something else" });
        tokio::spawn(async move { axum::serve(other, app).await });
        assert_eq!(
            start(port).await.unwrap_err().kind(),
            io::ErrorKind::AddrInUse
        );
    }
}
