//! Backend enforcement of the `require_2fa` policy (audit re-rank #12).
//!
//! The gate must (a) block state-changing requests by a user who must enroll but
//! hasn't, yet (b) NEVER lock them out — reads and the `/auth/2fa` enrollment
//! endpoints stay reachable so they can complete enrollment.

mod common;

use axum::http::{Method, StatusCode};
use common::{register_admin, request};
use serde_json::json;
use sqlx::PgPool;

#[sqlx::test(migrations = "../../migrations")]
async fn require_2fa_gate_blocks_mutations_but_allows_enrollment(pool: PgPool) {
    let router = common::router(pool.clone()).await;
    // First user = global admin, NOT 2FA-enrolled.
    let admin = register_admin(&router).await;

    // Policy off (default): a mutation works.
    let (s, _, _) = request(
        &router,
        Method::POST,
        "/v1/tags",
        Some(json!({ "name": "t1", "color": "#ffffff" })),
        Some(&admin),
    )
    .await;
    assert!(
        s.is_success(),
        "mutation allowed while require_2fa is off: {s}"
    );

    // Turn enforcement on for everyone.
    rampart_db::settings::put(&pool, "require_2fa", &json!("all"))
        .await
        .unwrap();

    // The unenrolled admin can no longer mutate.
    let (s, _, _) = request(
        &router,
        Method::POST,
        "/v1/tags",
        Some(json!({ "name": "t2", "color": "#ffffff" })),
        Some(&admin),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::FORBIDDEN,
        "unenrolled mutation must be blocked"
    );

    // …but reads still work (the SPA renders the enroll prompt) …
    let (s, _, _) = request(&router, Method::GET, "/v1/tags", None, Some(&admin)).await;
    assert!(s.is_success(), "reads stay allowed: {s}");

    // …and the 2FA enrollment endpoint stays reachable (no lockout).
    let (s, _, _) = request(
        &router,
        Method::POST,
        "/v1/auth/2fa/setup",
        None,
        Some(&admin),
    )
    .await;
    assert_ne!(
        s,
        StatusCode::FORBIDDEN,
        "the user must always be able to enroll"
    );
}

/// Code for `secret_b32` at unix time `t`, built the same way an
/// authenticator app would (SHA-1, 6 digits, 30 s).
fn code_at(secret_b32: &str, t: u64) -> String {
    let raw = base32::decode(base32::Alphabet::Rfc4648 { padding: false }, secret_b32).unwrap();
    totp_rs::Builder::new()
        .with_secret(raw)
        .build()
        .unwrap()
        .generate(t)
        .to_string()
}

/// Log in with the admin password; 2FA is on, so this returns a challenge.
async fn challenge(router: &axum::Router) -> String {
    let (s, _, body) = request(
        router,
        Method::POST,
        "/v1/auth/login",
        Some(json!({
            "email": "admin@example.com",
            "password": "correct-horse-battery-staple",
        })),
        None,
    )
    .await;
    assert_eq!(
        s,
        StatusCode::ACCEPTED,
        "login must ask for the second factor"
    );
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    v["challenge_token"].as_str().unwrap().to_owned()
}

async fn verify(router: &axum::Router, code: &str) -> StatusCode {
    let token = challenge(router).await;
    request(
        router,
        Method::POST,
        "/v1/auth/2fa/verify",
        Some(json!({ "challenge_token": token, "code": code })),
        None,
    )
    .await
    .0
}

/// RFC 6238 §5.2: a TOTP code is accepted at most once, so a code seen by
/// someone else (shoulder-surfed, phished, logged) cannot open a second
/// session inside its validity window.
#[sqlx::test(migrations = "../../migrations")]
async fn totp_code_is_single_use(pool: PgPool) {
    let router = common::router(pool).await;
    let admin = register_admin(&router).await;

    let setup: serde_json::Value = common::json(
        &router,
        Method::POST,
        "/v1/auth/2fa/setup",
        None,
        Some(&admin),
    )
    .await;
    let secret = setup["secret"].as_str().unwrap().to_owned();

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let current = code_at(&secret, now);
    // One step ahead: inside the ±1 skew window even if the clock ticks over
    // during the test.
    let next = code_at(&secret, now + 30);

    let (s, _, _) = request(
        &router,
        Method::POST,
        "/v1/auth/2fa/enable",
        Some(json!({ "code": current })),
        Some(&admin),
    )
    .await;
    assert!(s.is_success(), "enable with a fresh code: {s}");

    // The code that enabled 2FA cannot also log in.
    assert_eq!(verify(&router, &current).await, StatusCode::UNAUTHORIZED);
    // A later code works once …
    assert!(verify(&router, &next).await.is_success());
    // … and never again.
    assert_eq!(verify(&router, &next).await, StatusCode::UNAUTHORIZED);
    // An older step is no longer accepted either.
    assert_eq!(verify(&router, &current).await, StatusCode::UNAUTHORIZED);
}
