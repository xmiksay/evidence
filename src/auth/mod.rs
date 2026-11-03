//! Authentication: local password, OIDC identity providers (per namespace), and a second factor
//! (TOTP or WebAuthn passkey) enforceable per login backend.

pub mod flows;
pub mod oidc;
pub mod password;
pub mod pat;
pub mod session;
pub mod totp;
pub mod webauthn;

use sea_orm::ConnectionTrait;
use uuid::Uuid;

use crate::entity::user;
use crate::error::AppResult;
use crate::service::users;

pub const STATE_AUTHENTICATED: &str = "authenticated";
pub const STATE_MFA_REQUIRED: &str = "mfa_required";
pub const STATE_MFA_SETUP_REQUIRED: &str = "mfa_setup_required";

pub const BACKEND_LOCAL: &str = "local";

/// MFA methods the user has enrolled.
pub async fn mfa_methods<C: ConnectionTrait>(db: &C, user_id: Uuid) -> AppResult<Vec<&'static str>> {
    let mut m = Vec::new();
    if users::totp_enabled(db, user_id).await? {
        m.push("totp");
    }
    if users::passkey_count(db, user_id).await? > 0 {
        m.push("webauthn");
    }
    Ok(m)
}

/// Session state after the first factor.
///
/// Local login asks for the second factor whenever the user has one, and forces enrollment when
/// the namespace requires MFA for local login. An IdP login skips the second factor (the IdP is
/// trusted to handle it) unless that IdP is configured with `require_mfa`.
pub async fn state_after_primary<C: ConnectionTrait>(
    db: &C,
    user: &user::Model,
    local: bool,
    backend_requires_mfa: bool,
) -> AppResult<&'static str> {
    let has_mfa = !mfa_methods(db, user.id).await?.is_empty();
    Ok(match (has_mfa, local || backend_requires_mfa, backend_requires_mfa) {
        (true, true, _) => STATE_MFA_REQUIRED,
        (false, _, true) => STATE_MFA_SETUP_REQUIRED,
        _ => STATE_AUTHENTICATED,
    })
}
