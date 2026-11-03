use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;
use webauthn_rs::prelude::RegisterPublicKeyCredential;

use super::{AnySession, Authed};
use crate::auth::{STATE_AUTHENTICATED, STATE_MFA_SETUP_REQUIRED, password, pat, session, totp, webauthn};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/account", get(account))
        .route("/api/account/password", post(change_password))
        .route("/api/account/totp/setup", post(totp_setup))
        .route("/api/account/totp/confirm", post(totp_confirm))
        .route("/api/account/totp", delete(totp_remove))
        .route("/api/account/webauthn/register/start", post(webauthn_start))
        .route("/api/account/webauthn/register/finish", post(webauthn_finish))
        .route("/api/account/webauthn/{id}", delete(webauthn_remove))
        .route("/api/account/tokens", get(tokens_list).post(tokens_create))
        .route("/api/account/tokens/{id}", delete(tokens_revoke))
}

// Tokens are managed only with a full session, never with a token.

async fn tokens_list(State(state): State<AppState>, Authed(cur): Authed) -> AppResult<Json<Vec<pat::TokenDto>>> {
    Ok(Json(pat::list_for_user(&state.db, cur.user.id).await?))
}

async fn tokens_create(
    State(state): State<AppState>,
    Authed(cur): Authed,
    Json(input): Json<pat::CreateInput>,
) -> AppResult<Json<pat::Created>> {
    Ok(Json(pat::create(&state.db, &cur.user, input).await?))
}

async fn tokens_revoke(
    State(state): State<AppState>,
    Authed(cur): Authed,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    pat::revoke(&state.db, cur.namespace.id, Some(cur.user.id), id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// All tokens of the namespace (admin).
pub async fn tokens_all(State(state): State<AppState>, Authed(cur): Authed) -> AppResult<Json<Vec<pat::TokenDto>>> {
    if cur.user.role != "admin" {
        return Err(AppError::forbidden());
    }
    Ok(Json(pat::list_for_namespace(&state.db, cur.namespace.id).await?))
}

pub async fn tokens_revoke_any(
    State(state): State<AppState>,
    Authed(cur): Authed,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    if cur.user.role != "admin" {
        return Err(AppError::forbidden());
    }
    pat::revoke(&state.db, cur.namespace.id, None, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Enrollment is allowed both when logged in and when the login backend forces MFA setup.
fn enrolling(s: &AnySession) -> AppResult<()> {
    match s.cur.session.state.as_str() {
        STATE_AUTHENTICATED | STATE_MFA_SETUP_REQUIRED => Ok(()),
        _ => Err(AppError::MfaRequired),
    }
}

/// After a successful enrollment a forced-setup session becomes a full one.
async fn finish_setup(state: &AppState, s: &AnySession) -> AppResult<()> {
    if s.cur.session.state == STATE_MFA_SETUP_REQUIRED {
        session::promote(&state.db, &s.cur.session, state.config.session_hours).await?;
    }
    Ok(())
}

async fn account(State(state): State<AppState>, s: AnySession) -> AppResult<Json<Value>> {
    enrolling(&s)?;
    let u = &s.cur.user;
    let passkeys: Vec<webauthn::PasskeyDto> = webauthn::list(&state.db, u.id)
        .await?
        .into_iter()
        .map(Into::into)
        .collect();
    Ok(Json(json!({
        "user": { "id": u.id, "username": u.username, "display_name": u.display_name, "email": u.email, "role": u.role },
        "has_password": u.password_hash.is_some(),
        "totp_enabled": crate::service::users::totp_enabled(&state.db, u.id).await?,
        "passkeys": passkeys,
    })))
}

#[derive(Deserialize)]
struct PasswordInput {
    current: Option<String>,
    new: String,
}

async fn change_password(
    State(state): State<AppState>,
    Authed(cur): Authed,
    Json(input): Json<PasswordInput>,
) -> AppResult<StatusCode> {
    if let Some(h) = &cur.user.password_hash
        && !input.current.as_deref().is_some_and(|c| password::verify(c, h))
    {
        return Err(AppError::field("current", "nesprávné současné heslo"));
    }
    use sea_orm::{ActiveModelTrait, Set};
    let mut am: crate::entity::user::ActiveModel = cur.user.clone().into();
    am.password_hash = Set(Some(password::hash(&input.new).map_err(|_| {
        AppError::field("new", format!("heslo musí mít alespoň {} znaků", password::MIN_LEN))
    })?));
    am.update(&state.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn totp_setup(State(state): State<AppState>, s: AnySession) -> AppResult<Json<Value>> {
    enrolling(&s)?;
    let setup = totp::setup(&state.db, &s.cur.namespace, &s.cur.user).await?;
    let qr = crate::labels::qr_svg(&setup.otpauth_url, qrcode::EcLevel::M)
        .map_err(|e| AppError::Internal(anyhow::anyhow!("{e}")))?;
    Ok(Json(
        json!({ "secret": setup.secret, "otpauth_url": setup.otpauth_url, "qr_svg": qr }),
    ))
}

#[derive(Deserialize)]
struct CodeInput {
    code: String,
}

async fn totp_confirm(
    State(state): State<AppState>,
    s: AnySession,
    Json(input): Json<CodeInput>,
) -> AppResult<Json<Value>> {
    enrolling(&s)?;
    let codes = totp::confirm(&state.db, &s.cur.namespace, &s.cur.user, &input.code).await?;
    finish_setup(&state, &s).await?;
    Ok(Json(json!({ "recovery_codes": codes })))
}

async fn totp_remove(State(state): State<AppState>, Authed(cur): Authed) -> AppResult<StatusCode> {
    totp::remove(&state.db, cur.user.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct NameInput {
    name: String,
}

async fn webauthn_start(
    State(state): State<AppState>,
    s: AnySession,
    Json(input): Json<NameInput>,
) -> AppResult<Json<Value>> {
    enrolling(&s)?;
    let wa = state.webauthn(&s.cur.namespace)?;
    let ccr = webauthn::register_start(&state.db, &wa, &s.cur.session.token_hash, &s.cur.user, &input.name).await?;
    Ok(Json(serde_json::to_value(ccr).map_err(anyhow::Error::from)?))
}

async fn webauthn_finish(
    State(state): State<AppState>,
    s: AnySession,
    Json(cred): Json<RegisterPublicKeyCredential>,
) -> AppResult<Json<webauthn::PasskeyDto>> {
    enrolling(&s)?;
    let wa = state.webauthn(&s.cur.namespace)?;
    let m = webauthn::register_finish(&state.db, &wa, &s.cur.session.token_hash, &s.cur.user, &cred).await?;
    finish_setup(&state, &s).await?;
    Ok(Json(m.into()))
}

async fn webauthn_remove(
    State(state): State<AppState>,
    Authed(cur): Authed,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    webauthn::remove(&state.db, cur.user.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
