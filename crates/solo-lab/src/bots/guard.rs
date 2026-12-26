//! Lets only the app on this computer use the API. Every website that is open
//! in the player's browser can send requests to `localhost`, and can reach it
//! under a name of its own that leads to this computer.

use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

/// Refuses a request that isn't the app's before any of it is acted on. `port`
/// is the one the app was opened with.
pub async fn only_the_app(State(port): State<u16>, request: Request, next: Next) -> Response {
    if !is_from_the_app(port, request.method(), request.headers()) {
        let reason = format!("Only the app at http://localhost:{port} gets an answer here.");
        return (StatusCode::FORBIDDEN, reason).into_response();
    }
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn is_from_the_app(port: u16, method: &Method, headers: &HeaderMap) -> bool {
    // Browsers leave out the port of plain http.
    let is_own_port = |rest: &str| {
        rest.strip_prefix(':')
            .is_some_and(|its| its == port.to_string())
            || (port == 80 && rest.is_empty())
    };
    let is_own_host = |host: &str| {
        let names = ["localhost", "127.0.0.1"];
        let mut rests = names.iter().filter_map(|name| host.strip_prefix(name));
        rests.any(is_own_port)
    };
    // Text that can't be read is text that isn't ours.
    let value = |name: HeaderName| {
        headers
            .get(name)
            .map(|value| value.to_str().unwrap_or_default())
    };

    // The name in the browser's address bar, which a website can make lead here.
    if !value(header::HOST).is_some_and(is_own_host) {
        return false;
    }
    // Browsers name the website that asks when it changes something or reads
    // the answer with a script, and here also when it only shows or loads it.
    let origin = value(header::ORIGIN);
    if origin.is_some_and(|origin| !origin.strip_prefix("http://").is_some_and(is_own_host)) {
        return false;
    }
    let site = value(HeaderName::from_static("sec-fetch-site"));
    if site.is_some_and(|site| !matches!(site, "same-origin" | "none")) {
        return false;
    }
    if matches!(*method, Method::GET | Method::HEAD) {
        return true;
    }
    // Of a website's requests, a form's comes without a question first. It can't be JSON.
    let is_json = value(header::CONTENT_TYPE)
        .and_then(|kind| kind.split(';').next())
        .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("application/json"));
    origin.is_some() && is_json
}
