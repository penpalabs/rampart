-- Last TOTP time step accepted for each user (RFC 6238 §5.2). Mirrors PG 0121.
ALTER TABLE users ADD COLUMN totp_last_step BIGINT NULL;
