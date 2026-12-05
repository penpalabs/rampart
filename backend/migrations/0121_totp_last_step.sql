-- Last TOTP time step accepted for each user (RFC 6238 §5.2): a code is
-- accepted only if its step is newer than this one, so a code cannot be
-- used twice within its validity window. NULL = no code accepted yet (or
-- the secret was reset). Cleared whenever the secret changes or 2FA is
-- disabled.
ALTER TABLE users ADD COLUMN totp_last_step BIGINT;
