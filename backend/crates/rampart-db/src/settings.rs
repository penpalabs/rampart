//! System-wide key/value settings.
//!
//! The schema is intentionally generic: a single `settings` table with
//! `key TEXT PRIMARY KEY` and `value JSONB`. Type-safe wrappers live in
//! the API tier (e.g. `settings::SmtpConfig` deserialised from the
//! `smtp` row).

use crate::{DbPool, DbResult};

/// Setting keys whose value carries credentials and is therefore encrypted at
/// rest (same AES-GCM envelope as notification channel configs — see
/// [`crate::secrets`]). Sealed transparently on `put`, opened on `get`, so
/// callers (the SMTP loader, the ingest-token check) are unaffected.
const SECRET_KEYS: &[&str] = &[
    "smtp",
    "telemetry_token",
    "siem_export",
    "audit_chain_watermark",
];

pub(crate) fn is_secret(key: &str) -> bool {
    SECRET_KEYS.contains(&key)
}

pub async fn get(pool: &DbPool, key: &str) -> DbResult<Option<serde_json::Value>> {
    let row = sqlx::query!(r#"SELECT value FROM settings WHERE key = $1"#, key,)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|r| {
        if is_secret(key) {
            crate::secrets::open(r.value)
        } else {
            r.value
        }
    }))
}

pub async fn put(pool: &DbPool, key: &str, value: &serde_json::Value) -> DbResult<()> {
    let sealed;
    let stored = if is_secret(key) {
        sealed = crate::secrets::seal(value);
        &sealed
    } else {
        value
    };
    sqlx::query!(
        r#"
        INSERT INTO settings (key, value)
        VALUES ($1, $2)
        ON CONFLICT (key) DO UPDATE
          SET value = EXCLUDED.value,
              updated_at = NOW()
        "#,
        key,
        stored,
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn delete(pool: &DbPool, key: &str) -> DbResult<()> {
    sqlx::query!("DELETE FROM settings WHERE key = $1", key)
        .execute(pool)
        .await?;
    Ok(())
}

/// Delete `key` only if its value equals `expected`, in one statement, so of
/// several concurrent callers at most one gets `true`. Not for secret keys:
/// their sealed values never compare equal.
pub async fn take(pool: &DbPool, key: &str, expected: &serde_json::Value) -> DbResult<bool> {
    debug_assert!(!is_secret(key));
    let res = sqlx::query!(
        "DELETE FROM settings WHERE key = $1 AND value = $2",
        key,
        expected,
    )
    .execute(pool)
    .await?;
    Ok(res.rows_affected() == 1)
}

#[cfg(test)]
mod tests {
    use super::is_secret;

    #[test]
    fn secret_keys_are_recognized() {
        assert!(is_secret("smtp"));
        assert!(is_secret("telemetry_token"));
        assert!(is_secret("siem_export"));
        assert!(!is_secret("retention_days"));
        assert!(!is_secret("anything_else"));
    }

    #[sqlx::test(migrations = "../../migrations")]
    async fn take_deletes_only_on_match(pool: crate::DbPool) {
        let v = serde_json::json!("v");
        super::put(&pool, "k", &v).await.unwrap();
        assert!(!super::take(&pool, "k", &serde_json::json!("x"))
            .await
            .unwrap());
        assert!(super::take(&pool, "k", &v).await.unwrap());
        assert!(!super::take(&pool, "k", &v).await.unwrap(), "single use");
        assert!(super::get(&pool, "k").await.unwrap().is_none());
    }
}
