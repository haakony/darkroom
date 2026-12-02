use crate::AppState;
use axum::{
    extract::{Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Redirect, Response},
};
use rand::RngExt;
use std::sync::Arc;

pub fn random_token() -> String {
    let bytes: [u8; 16] = rand::rng().random();
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Rejects requests without the launch token (cookie or header) and requests whose
/// Host is not our loopback address, which blocks DNS-rebinding pages.
pub async fn guard(State(st): State<Arc<AppState>>, req: Request, next: Next) -> Response {
    if !host_ok(req.headers(), st.port) {
        return (StatusCode::FORBIDDEN, "bad host").into_response();
    }
    if req.uri().path() == "/auth" || has_token(req.headers(), &st.token) {
        return next.run(req).await;
    }
    (StatusCode::UNAUTHORIZED, "missing token").into_response()
}

fn host_ok(h: &HeaderMap, port: u16) -> bool {
    let Some(host) = h.get(header::HOST).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    host == format!("127.0.0.1:{port}") || host == format!("localhost:{port}")
}

fn has_token(h: &HeaderMap, token: &str) -> bool {
    if h.get("x-nr-token").and_then(|v| v.to_str().ok()) == Some(token) {
        return true;
    }
    h.get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .any(|c| c.trim().strip_prefix("nr_token=") == Some(token))
}

#[derive(serde::Deserialize)]
pub struct AuthQuery {
    t: String,
}

/// `/auth?t=<token>` trades the launch token for a cookie, so `<img>` requests carry it.
pub async fn login(State(st): State<Arc<AppState>>, Query(q): Query<AuthQuery>) -> Response {
    if q.t != st.token {
        return (StatusCode::UNAUTHORIZED, "bad token").into_response();
    }
    let cookie = format!("nr_token={}; HttpOnly; SameSite=Strict; Path=/", st.token);
    ([(header::SET_COOKIE, cookie)], Redirect::to("/")).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.append(*k, HeaderValue::from_static(v));
        }
        h
    }

    #[test]
    fn host_must_be_our_loopback_port() {
        assert!(host_ok(&headers(&[("host", "127.0.0.1:4000")]), 4000));
        assert!(host_ok(&headers(&[("host", "localhost:4000")]), 4000));
        assert!(!host_ok(&headers(&[("host", "127.0.0.1:4001")]), 4000));
        assert!(!host_ok(&headers(&[("host", "evil.example:4000")]), 4000));
        assert!(!host_ok(&headers(&[]), 4000));
    }

    #[test]
    fn token_from_header_or_cookie() {
        assert!(has_token(&headers(&[("x-nr-token", "abc")]), "abc"));
        assert!(has_token(
            &headers(&[("cookie", "a=1; nr_token=abc")]),
            "abc"
        ));
        assert!(!has_token(&headers(&[("cookie", "nr_token=abcd")]), "abc"));
        assert!(!has_token(&headers(&[("x-nr-token", "nope")]), "abc"));
        assert_eq!(random_token().len(), 32);
    }
}
