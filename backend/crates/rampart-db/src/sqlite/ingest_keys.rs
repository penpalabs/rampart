//! SQLite `ingest_keys` domain — per-org ingest credentials (multi-tenancy
//! Phase 5). Mirrors the Postgres `crate::ingest_keys` free-fn surface:
//! create / find_by_token / touch_last_used / list_for_org / delete.
//!
//! Dialect: uuid→TEXT, TEXT[] allowed_origins→TEXT (JSON array, NULL =
//! unrestricted), timestamps→INTEGER unix-seconds. Only the token's SHA-256 is
//! stored (see `migrations-sqlite/0021_ingest_keys.sql`); the plaintext is
//! returned once, from `create`.

use super::{raw_uuid, ts};
use crate::ingest_keys::IngestKey;
use crate::DbResult;
use rampart_core::ids::OrgId;
use sqlx::{Row, SqlitePool};
use uuid::Uuid;

fn origins_of(s: Option<String>) -> Vec<String> {
    s.and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn key_from(r: &sqlx::sqlite::SqliteRow) -> IngestKey {
    IngestKey {
        id: raw_uuid(&r.get::<String, _>("id")),
        org_id: super::oid(&r.get::<String, _>("org_id")),
        label: r.get("label"),
        kind: r.get("kind"),
        allowed_origins: origins_of(r.get::<Option<String>, _>("allowed_origins")),
        created_at: ts(r.get::<i64, _>("created_at")),
        last_used_at: r.get::<Option<i64>, _>("last_used_at").map(ts),
    }
}

pub async fn create(
    pool: &SqlitePool,
    org_id: OrgId,
    label: &str,
    kind: &str,
    allowed_origins: &[String],
) -> DbResult<(IngestKey, String)> {
    let token = crate::ingest_keys::generate_token();
    let origins = (!allowed_origins.is_empty())
        .then(|| serde_json::to_string(allowed_origins).unwrap_or_else(|_| "[]".into()));
    let row = sqlx::query(
        "INSERT INTO ingest_keys (id, org_id, token_hash, label, kind, allowed_origins)
         VALUES (?, ?, ?, ?, ?, ?)
         RETURNING id, org_id, label, kind, allowed_origins, created_at, last_used_at",
    )
    .bind(Uuid::now_v7().to_string())
    .bind(org_id.0.to_string())
    .bind(crate::api_keys::sha256_hex(&token))
    .bind(label)
    .bind(kind)
    .bind(origins)
    .fetch_one(pool)
    .await?;
    Ok((key_from(&row), token))
}

/// Resolve a presented token to `(key id, org, kind, allowed_origins)`.
pub async fn find_by_token(
    pool: &SqlitePool,
    token: &str,
) -> DbResult<Option<(Uuid, OrgId, String, Vec<String>)>> {
    let row = sqlx::query(
        "SELECT id, org_id, kind, allowed_origins FROM ingest_keys WHERE token_hash = ?",
    )
    .bind(crate::api_keys::sha256_hex(token))
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| {
        (
            raw_uuid(&r.get::<String, _>("id")),
            super::oid(&r.get::<String, _>("org_id")),
            r.get::<String, _>("kind"),
            origins_of(r.get::<Option<String>, _>("allowed_origins")),
        )
    }))
}

pub async fn touch_last_used(pool: &SqlitePool, id: Uuid) -> DbResult<()> {
    sqlx::query("UPDATE ingest_keys SET last_used_at = unixepoch() WHERE id = ?")
        .bind(id.to_string())
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn list_for_org(pool: &SqlitePool, org_id: OrgId) -> DbResult<Vec<IngestKey>> {
    let rows = sqlx::query(
        "SELECT id, org_id, label, kind, allowed_origins, created_at, last_used_at
         FROM ingest_keys WHERE org_id = ? ORDER BY created_at, id",
    )
    .bind(org_id.0.to_string())
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(key_from).collect())
}

pub async fn delete(pool: &SqlitePool, id: Uuid, org_id: OrgId) -> DbResult<bool> {
    let r = sqlx::query("DELETE FROM ingest_keys WHERE id = ? AND org_id = ?")
        .bind(id.to_string())
        .bind(org_id.0.to_string())
        .execute(pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEF: &str = "00000000-0000-0000-0000-000000000001";

    #[sqlx::test(migrations = "../../migrations-sqlite")]
    async fn create_find_touch_list_delete(pool: SqlitePool) {
        let org = super::super::oid(DEF);
        let origins = vec!["https://app.example.com".to_string()];
        let (key, token) = create(&pool, org, "rum", "rum", &origins).await.unwrap();
        assert!(token.starts_with("ingk_"));
        assert_eq!(key.kind, "rum");

        // Only the hash is stored, never the token itself.
        let stored: String = sqlx::query_scalar("SELECT token_hash FROM ingest_keys WHERE id = ?")
            .bind(key.id.to_string())
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(stored, crate::api_keys::sha256_hex(&token));

        let (id, found_org, kind, got) = find_by_token(&pool, &token).await.unwrap().unwrap();
        assert_eq!(id, key.id);
        assert_eq!(found_org, org);
        assert_eq!(kind, "rum");
        assert_eq!(got, origins);
        assert!(find_by_token(&pool, "ingk_nope").await.unwrap().is_none());

        // No origins → stored as NULL → unrestricted (empty list).
        let (open, open_tok) = create(&pool, org, "otlp", "all", &[]).await.unwrap();
        assert!(open.allowed_origins.is_empty());
        let (_, _, _, none) = find_by_token(&pool, &open_tok).await.unwrap().unwrap();
        assert!(none.is_empty());

        touch_last_used(&pool, key.id).await.unwrap();
        let listed = list_for_org(&pool, org).await.unwrap();
        assert_eq!(listed.len(), 2);
        let rum = listed.iter().find(|k| k.id == key.id).unwrap();
        assert!(rum.last_used_at.is_some());
        assert_eq!(rum.allowed_origins, origins);

        // Delete is org-scoped.
        let other = OrgId::from_uuid(Uuid::now_v7());
        assert!(!delete(&pool, key.id, other).await.unwrap());
        assert!(delete(&pool, key.id, org).await.unwrap());
        assert!(!delete(&pool, key.id, org).await.unwrap());
        assert!(find_by_token(&pool, &token).await.unwrap().is_none());
    }
}
