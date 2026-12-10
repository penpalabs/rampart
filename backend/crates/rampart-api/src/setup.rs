//! First-run setup token.
//!
//! While no user exists, `POST /v1/auth/register` creates the first admin. So
//! that whoever reaches a fresh instance first cannot claim it, registration
//! needs a one-time token only the operator can see: `RAMPART_SETUP_TOKEN` if
//! set, otherwise a random token printed to the server log at startup.
//!
//! Only the token's SHA-256 is stored (settings row [`KEY`]). [`claim`] deletes
//! that row in a single statement, so of any number of concurrent
//! registrations exactly one can win.

use rampart_db::store::Store;
use rampart_db::DbResult;
use sha2::{Digest, Sha256};

/// Settings row holding the hex SHA-256 of the pending setup token.
pub const KEY: &str = "setup_token_sha256";

fn digest(token: &str) -> serde_json::Value {
    hex::encode(Sha256::digest(token.trim().as_bytes())).into()
}

/// Make `token` the pending setup token, replacing any earlier one.
pub async fn arm(store: &dyn Store, token: &str) -> DbResult<()> {
    store.put_setting(KEY, &digest(token)).await
}

/// Consume the pending setup token. `true` only for the one caller whose token
/// matched; the token is gone afterwards.
pub async fn claim(store: &dyn Store, token: &str) -> DbResult<bool> {
    if token.trim().is_empty() {
        return Ok(false);
    }
    store.take_setting(KEY, &digest(token)).await
}

/// Startup: when no user exists, arm `env_token` (or a fresh random token) and
/// return it so the caller can tell the operator. Once users exist, drop any
/// leftover token and return `None`.
pub async fn prepare(store: &dyn Store, env_token: Option<String>) -> DbResult<Option<String>> {
    if store.count_users().await? > 0 {
        store.delete_setting(KEY).await?;
        return Ok(None);
    }
    let token = env_token
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| {
            use rand::RngExt;
            hex::encode(rand::rng().random::<[u8; 16]>())
        });
    arm(store, &token).await?;
    Ok(Some(token))
}
