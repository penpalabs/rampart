//! TOTP helpers — generate secrets, build otpauth URIs for QR enrolment,
//! and verify 6-digit codes with a ±1 step (30s) tolerance.
//!
//! Default algorithm is SHA-1 / 6 digits / 30 s — what Google
//! Authenticator, 1Password, Authy, and Bitwarden all assume when an
//! otpauth URI doesn't specify otherwise.

use base32::Alphabet;
use totp_rs::{Algorithm, Builder, Totp};

const ISSUER: &str = "Rampart";

/// 160-bit random secret encoded as base32 (no padding) — the canonical
/// shape for otpauth URIs.
pub fn generate_secret() -> String {
    let bytes: [u8; 20] = rand::random();
    base32::encode(Alphabet::Rfc4648 { padding: false }, &bytes)
}

/// Build the otpauth URI the user pastes into / scans from their
/// authenticator app. Embedding the issuer means apps show "Rampart:
/// alice@example.com" instead of just the email.
pub fn provisioning_uri(secret_b32: &str, account: &str) -> Result<String, String> {
    build_totp(secret_b32, account)?
        .to_url()
        .map_err(|e| format!("otpauth url: {e}"))
}

/// Check a 6-digit code against the secret, accepting the current step or
/// either neighbour to absorb clock skew. Returns the matched time step.
/// The caller must also claim that step (`Store::claim_user_totp_step`) so
/// the code cannot be used twice (RFC 6238 §5.2).
pub fn matched_step(secret_b32: &str, code: &str) -> Option<u64> {
    build_totp(secret_b32, "_").ok()?.check_current(code.trim())
}

fn build_totp(secret_b32: &str, account: &str) -> Result<Totp, String> {
    let raw = base32::decode(Alphabet::Rfc4648 { padding: false }, secret_b32)
        .ok_or_else(|| "invalid base32 secret".to_string())?;
    Builder::new()
        .with_algorithm(Algorithm::SHA1)
        .with_digits(6)
        .with_skew(1) // window: 1 step either side of current
        .with_step_duration(30)
        .with_secret(raw)
        .with_issuer(Some(ISSUER))
        .with_account_name(account)
        .build()
        .map_err(|e| format!("totp construct: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_is_base32_decodable() {
        let s = generate_secret();
        // Base32 secret length for 20 bytes (no padding) is 32 chars.
        assert_eq!(s.len(), 32);
        assert!(base32::decode(Alphabet::Rfc4648 { padding: false }, &s).is_some());
    }

    #[test]
    fn provisioning_uri_includes_issuer_and_account() {
        let s = generate_secret();
        let u = provisioning_uri(&s, "alice@example.com").unwrap();
        assert!(u.starts_with("otpauth://totp/"), "uri = {u}");
        assert!(u.contains("Rampart"), "uri = {u}");
    }

    #[test]
    fn verify_rejects_garbage() {
        let s = generate_secret();
        assert!(matched_step(&s, "not-a-number").is_none());
        assert!(matched_step("not base32!", "123456").is_none());
    }

    /// RFC 6238 Appendix B, SHA-1 (secret = ASCII "12345678901234567890"),
    /// truncated to the 6 digits Rampart uses. Enrolled 2FA secrets are
    /// stored, so a totp-rs upgrade must keep producing these codes.
    #[test]
    fn rfc6238_sha1_vectors() {
        let secret = base32::encode(
            Alphabet::Rfc4648 { padding: false },
            b"12345678901234567890",
        );
        let totp = build_totp(&secret, "_").unwrap();
        for (t, code) in [
            (59, "287082"),
            (1_111_111_109, "081804"),
            (1_111_111_111, "050471"),
            (1_234_567_890, "005924"),
            (2_000_000_000, "279037"),
            (20_000_000_000, "353130"),
        ] {
            assert_eq!(totp.generate(t).to_string(), code, "t={t}");
        }
    }
}
