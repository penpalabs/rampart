//! End-to-end-ish tests for `/v1/auth/*` via the in-process axum router.

mod common;

use axum::http::{Method, StatusCode};
use common::{register_admin, request, session_cookie, user_with_role};
use rampart_core::Role;
use serde_json::json;
use sqlx::PgPool;

#[sqlx::test(migrations = "../../migrations")]
async fn me_reports_needs_setup_on_fresh_db(pool: PgPool) {
    let r = common::router(pool).await;
    let (status, _, bytes) = request(&r, Method::GET, "/v1/auth/me", None, None).await;
    assert_eq!(status, StatusCode::OK);
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["needs_setup"], json!(true));
}

#[sqlx::test(migrations = "../../migrations")]
async fn protected_route_unauthorized_without_cookie(pool: PgPool) {
    let r = common::router(pool).await;
    let (status, _, _) = request(&r, Method::GET, "/v1/monitors", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
async fn register_then_protected_route_with_cookie(pool: PgPool) {
    let r = common::router(pool).await;
    let cookie = register_admin(&r).await;
    let (status, _, _) = request(&r, Method::GET, "/v1/monitors", None, Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK);
}

#[sqlx::test(migrations = "../../migrations")]
async fn second_register_returns_conflict(pool: PgPool) {
    let r = common::router(pool).await;
    register_admin(&r).await;
    let (status, _, _) = request(
        &r,
        Method::POST,
        "/v1/auth/register",
        Some(json!({ "email": "second@x.com", "password": "ten-character-pw" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[sqlx::test(migrations = "../../migrations")]
async fn register_rejects_short_password(pool: PgPool) {
    let r = common::router(pool).await;
    let (status, _, _) = request(
        &r,
        Method::POST,
        "/v1/auth/register",
        Some(json!({ "email": "x@x.com", "password": "short" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "../../migrations")]
async fn register_rejects_invalid_email(pool: PgPool) {
    let r = common::router(pool).await;
    let (status, _, _) = request(
        &r,
        Method::POST,
        "/v1/auth/register",
        Some(json!({ "email": "no-at-sign", "password": "ten-character-pw" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "../../migrations")]
async fn login_wrong_password_returns_unauthorized(pool: PgPool) {
    let r = common::router(pool).await;
    register_admin(&r).await;
    let (status, _, _) = request(
        &r,
        Method::POST,
        "/v1/auth/login",
        Some(json!({ "email": "admin@example.com", "password": "totally-wrong-password" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
async fn login_right_password_sets_cookie(pool: PgPool) {
    let r = common::router(pool).await;
    register_admin(&r).await;
    let (status, headers, _) = request(
        &r,
        Method::POST,
        "/v1/auth/login",
        Some(json!({ "email": "admin@example.com", "password": "correct-horse-battery-staple" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let cookie = session_cookie(&headers);
    assert!(cookie.starts_with("rampart_session="), "got: {cookie:?}");
}

#[sqlx::test(migrations = "../../migrations")]
async fn logout_clears_cookie_and_subsequent_request_401s(pool: PgPool) {
    let r = common::router(pool).await;
    let cookie = register_admin(&r).await;

    // Confirm session works pre-logout.
    let (s1, _, _) = request(&r, Method::GET, "/v1/monitors", None, Some(&cookie)).await;
    assert_eq!(s1, StatusCode::OK);

    // Logout. The server returns a Set-Cookie clearing the session, and
    // also deletes the session row in the DB.
    let (s2, _, _) = request(&r, Method::POST, "/v1/auth/logout", None, Some(&cookie)).await;
    assert_eq!(s2, StatusCode::NO_CONTENT);

    // Re-using the old cookie should now 401 because the session row is gone.
    let (s3, _, _) = request(&r, Method::GET, "/v1/monitors", None, Some(&cookie)).await;
    assert_eq!(s3, StatusCode::UNAUTHORIZED);
}

/// me().user.role must reflect the caller's role IN THE ACTIVE ORG (Phase 4e
/// enforcement), not their global users.role. A globally-Readonly user who is
/// Admin of an org they create should see `role: "admin"` from me() once that
/// org is their active one.
#[sqlx::test(migrations = "../../migrations")]
async fn me_reports_active_org_role_not_global_role(pool: PgPool) {
    let r = common::router(pool.clone()).await;
    // Bootstrap the install so registration is locked and a Default org exists.
    register_admin(&r).await;

    // A globally-Readonly user.
    let cookie = user_with_role(&pool, "reader@example.com", Role::Readonly).await;

    // Baseline: active org is the Default org → me() shows the global role.
    let (status, _, bytes) = request(&r, Method::GET, "/v1/auth/me", None, Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK);
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["user"]["role"], json!("readonly"), "default-org role");

    // Create an org — the creator becomes its Admin.
    let (status, _, bytes) = request(
        &r,
        Method::POST,
        "/v1/orgs",
        Some(json!({ "slug": "acme", "name": "Acme Inc" })),
        Some(&cookie),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "create org");
    let org: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let org_id = org["id"].as_str().unwrap();

    // Switch the active org to the new one.
    let (status, _, _) = request(
        &r,
        Method::POST,
        &format!("/v1/orgs/{org_id}/switch"),
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "switch org");

    // me() must now report the per-org role (Admin), not the global Readonly.
    let (status, _, bytes) = request(&r, Method::GET, "/v1/auth/me", None, Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK);
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["user"]["role"], json!("admin"), "active-org role wins");
    assert_eq!(body["active_org_id"], json!(org_id), "active org surfaced");
}

#[sqlx::test(migrations = "../../migrations")]
async fn health_endpoints_are_public(pool: PgPool) {
    let r = common::router(pool).await;
    for path in ["/healthz", "/health", "/readyz"] {
        let (status, _, _) = request(&r, Method::GET, path, None, None).await;
        assert_eq!(status, StatusCode::OK, "{path} should be public");
    }
}

// ─── First-run setup token ───────────────────────────────────────────────

fn signup(email: &str, token: Option<&str>) -> serde_json::Value {
    let mut body = json!({ "email": email, "password": "correct-horse-battery-staple" });
    if let Some(t) = token {
        body["setup_token"] = json!(t);
    }
    body
}

#[sqlx::test(migrations = "../../migrations")]
async fn register_requires_setup_token(pool: PgPool) {
    let r = common::router(pool).await;
    for token in [None, Some(""), Some("wrong-token")] {
        let (status, _, _) = request(
            &r,
            Method::POST,
            "/v1/auth/register",
            Some(signup("attacker@x.com", token)),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "token {token:?}");
    }
    // The rejected attempts did not burn the real token.
    register_admin(&r).await;
}

#[sqlx::test(migrations = "../../migrations")]
async fn concurrent_first_run_signups_create_one_admin(pool: PgPool) {
    let r = common::router(pool.clone()).await;
    let attempts = (0..8).map(|i| {
        let r = r.clone();
        async move {
            let body = signup(&format!("racer{i}@x.com"), Some(common::SETUP_TOKEN));
            request(&r, Method::POST, "/v1/auth/register", Some(body), None)
                .await
                .0
        }
    });
    let statuses = futures::future::join_all(attempts).await;
    let created = statuses
        .iter()
        .filter(|s| **s == StatusCode::CREATED)
        .count();
    assert_eq!(created, 1, "statuses: {statuses:?}");
    assert_eq!(rampart_db::users::count(&pool).await.unwrap(), 1);
}

#[sqlx::test(migrations = "../../migrations")]
async fn setup_prepare_arms_only_while_no_users(pool: PgPool) {
    let store = rampart_db::store::PgStore::new(pool.clone());
    let key = rampart_api::setup::KEY;

    let generated = rampart_api::setup::prepare(&store, None).await.unwrap();
    assert_eq!(
        generated.as_deref().map(str::len),
        Some(32),
        "random hex token"
    );
    let from_env = rampart_api::setup::prepare(&store, Some("operator-token".into()))
        .await
        .unwrap();
    assert_eq!(from_env.as_deref(), Some("operator-token"));
    assert!(
        !rampart_api::setup::claim(&store, generated.as_deref().unwrap())
            .await
            .unwrap(),
        "re-arming replaces the earlier token"
    );

    user_with_role(&pool, "admin@x.com", Role::Admin).await;
    assert!(
        rampart_api::setup::prepare(&store, Some("operator-token".into()))
            .await
            .unwrap()
            .is_none()
    );
    assert!(rampart_db::settings::get(&pool, key)
        .await
        .unwrap()
        .is_none());
}
