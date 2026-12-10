//! OTLP trace/log ingest on the non-Postgres backends (#155).
//!
//! The ingest helpers (org resolution, telemetry-token gate, head sampling)
//! used to need the Postgres pool, so `/otlp/v1/*` answered 501 on SQLite and
//! MySQL. They now go through the `Store` seam: posted spans and logs must be
//! readable back through the API, the key's `kind` scope and the global token
//! must be enforced, and sampling must drop records — on every backend.
#![cfg(any(feature = "sqlite", feature = "mysql"))]

mod common;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::Router;
use common::request;
use rampart_core::ids::OrgId;
use rampart_db::store::Store;
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;

fn now_ns() -> i128 {
    time::OffsetDateTime::now_utc().unix_timestamp_nanos()
}

fn otlp_trace(trace_id: &str) -> Value {
    let start = now_ns();
    json!({"resourceSpans": [{
        "resource": {"attributes": [{"key": "service.name", "value": {"stringValue": "checkout"}}]},
        "scopeSpans": [{"spans": [{
            "traceId": trace_id, "spanId": "00f067aa0ba902b7", "name": "POST /pay", "kind": 2,
            "startTimeUnixNano": start.to_string(),
            "endTimeUnixNano": (start + 5_000_000).to_string(),
            "status": {"code": 1}
        }]}]
    }]})
}

fn otlp_log(body: &str) -> Value {
    json!({"resourceLogs": [{
        "resource": {"attributes": [{"key": "service.name", "value": {"stringValue": "checkout"}}]},
        "scopeLogs": [{"logRecords": [{
            "timeUnixNano": now_ns().to_string(), "severityNumber": 9, "severityText": "INFO",
            "body": {"stringValue": body}
        }]}]
    }]})
}

async fn post(app: &Router, path: &str, body: &Value, token: Option<&str>) -> StatusCode {
    let mut b = Request::builder()
        .method(Method::POST)
        .uri(path)
        .header("content-type", "application/json");
    if let Some(t) = token {
        b = b.header("authorization", format!("Bearer {t}"));
    }
    app.clone()
        .oneshot(
            b.body(Body::from(serde_json::to_vec(body).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap()
        .status()
}

async fn get(app: &Router, path: &str, cookie: &str) -> Vec<Value> {
    let (status, _, bytes) = request(app, Method::GET, path, None, Some(cookie)).await;
    assert_eq!(status, StatusCode::OK, "{path}");
    serde_json::from_slice(&bytes).unwrap()
}

async fn trace_ids(app: &Router, cookie: &str) -> Vec<String> {
    get(app, "/v1/traces?service=checkout", cookie)
        .await
        .iter()
        .map(|t| t["trace_id"].as_str().unwrap().to_string())
        .collect()
}

async fn log_bodies(app: &Router, cookie: &str) -> Vec<String> {
    get(app, "/v1/logs?service=checkout", cookie)
        .await
        .iter()
        .map(|l| l["body"].as_str().unwrap().to_string())
        .collect()
}

async fn exercise(store: Arc<dyn Store>) {
    let scheduler = Arc::new(rampart_scheduler::Scheduler::with_notifier(
        store.clone(),
        None,
    ));
    let state = rampart_api::AppState::with_scheduler_store(
        store.clone(),
        Arc::new(tokio::sync::Notify::new()),
        scheduler,
    );
    let app = rampart_api::build_router(state);
    rampart_api::setup::arm(store.as_ref(), "t").await.unwrap();
    let (status, headers, _) = request(
        &app,
        Method::POST,
        "/v1/auth/register",
        Some(json!({
            "email": "admin@example.test",
            "password": "correct-horse-battery-9",
            "setup_token": "t",
        })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let cookie = common::session_cookie(&headers);

    // Open ingest (no token configured) → lands in the Default org.
    let t1 = "4bf92f3577b34da6a3ce929d0e0e4736";
    assert_eq!(
        post(&app, "/otlp/v1/traces", &otlp_trace(t1), None).await,
        StatusCode::OK
    );
    assert_eq!(
        post(&app, "/otlp/v1/logs", &otlp_log("paid"), None).await,
        StatusCode::OK
    );
    assert_eq!(trace_ids(&app, &cookie).await, vec![t1.to_string()]);
    assert_eq!(log_bodies(&app, &cookie).await, vec!["paid".to_string()]);

    // Ingest keys: an OTLP key writes; a RUM-scoped key is refused on OTLP.
    let default_org = OrgId::from_uuid(rampart_core::org::DEFAULT_ORG_ID);
    let (_, otlp_key) = store
        .create_ingest_key(default_org, "otlp", "otlp", &[])
        .await
        .unwrap();
    let (_, rum_key) = store
        .create_ingest_key(default_org, "rum", "rum", &[])
        .await
        .unwrap();
    assert_eq!(
        post(&app, "/otlp/v1/logs", &otlp_log("keyed"), Some(&otlp_key)).await,
        StatusCode::OK
    );
    assert_eq!(
        post(
            &app,
            "/otlp/v1/logs",
            &otlp_log("wrong surface"),
            Some(&rum_key)
        )
        .await,
        StatusCode::FORBIDDEN
    );

    // Global telemetry token: required once set.
    store
        .put_setting("telemetry_token", &json!("s3cret-token"))
        .await
        .unwrap();
    assert_eq!(
        post(&app, "/otlp/v1/logs", &otlp_log("no token"), None).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        post(
            &app,
            "/otlp/v1/logs",
            &otlp_log("tokened"),
            Some("s3cret-token")
        )
        .await,
        StatusCode::OK
    );

    // Head sampling at 0% accepts the batch but stores nothing.
    store
        .put_setting("ingest_sampling", &json!({"traces_pct": 0, "logs_pct": 0}))
        .await
        .unwrap();
    let t2 = "5bf92f3577b34da6a3ce929d0e0e4737";
    assert_eq!(
        post(
            &app,
            "/otlp/v1/traces",
            &otlp_trace(t2),
            Some("s3cret-token")
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(
        post(
            &app,
            "/otlp/v1/logs",
            &otlp_log("sampled out"),
            Some("s3cret-token")
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(trace_ids(&app, &cookie).await, vec![t1.to_string()]);
    let mut bodies = log_bodies(&app, &cookie).await;
    bodies.sort();
    assert_eq!(bodies, vec!["keyed", "paid", "tokened"]);
}

#[cfg(feature = "sqlite")]
#[tokio::test]
async fn otlp_ingest_round_trips_on_sqlite() {
    let db = std::env::temp_dir().join(format!("rampart-test-{}.db", uuid::Uuid::new_v4()));
    let store =
        rampart_db::sqlite::store::SqliteStore::connect(&format!("sqlite:{}", db.display()))
            .await
            .expect("sqlite connect + migrate");
    exercise(Arc::new(store)).await;
    let _ = std::fs::remove_file(db);
}

/// Needs a MySQL server: `DATABASE_URL=mysql://root:…@host/db` (as in CI). A
/// fresh database is created per run and dropped afterwards.
#[cfg(feature = "mysql")]
#[tokio::test]
async fn otlp_ingest_round_trips_on_mysql() {
    use sqlx::Connection;
    let base = std::env::var("DATABASE_URL").expect("DATABASE_URL (mysql://…)");
    let name = format!("rampart_otlp_{}", uuid::Uuid::new_v4().simple());
    let url = format!("{}/{name}", base.rsplit_once('/').unwrap().0);
    let mut admin = sqlx::MySqlConnection::connect(&base).await.unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
        .execute(&mut admin)
        .await
        .unwrap();
    let store = rampart_db::mysql::store::MysqlStore::connect(&url)
        .await
        .expect("mysql connect + migrate");
    exercise(Arc::new(store)).await;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DROP DATABASE {name}")))
        .execute(&mut admin)
        .await
        .unwrap();
}
