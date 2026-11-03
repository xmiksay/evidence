//! REST API under `/api`. The namespace is the one owning the request's domain; data
//! endpoints accept a session cookie or a personal access token (`Authorization: Bearer`).

mod account;
mod auth;
mod data;

use axum::extract::{FromRequestParts, Request, State};
use axum::http::header;
use axum::http::request::Parts;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use axum_extra::extract::CookieJar;
use serde_json::{Value, json};

use crate::auth::{STATE_AUTHENTICATED, STATE_MFA_REQUIRED, pat, session};
use crate::entity::namespace;
use crate::error::{AppError, AppResult};
use crate::service::{Ctx, namespaces, users::role_level};
use crate::state::AppState;

pub fn router(state: AppState) -> Router<AppState> {
    Router::new()
        .route("/api/host", get(host))
        .route("/api/auth/config", get(auth::config))
        .route("/api/auth/login", post(auth::login))
        .route("/api/auth/oidc/{idp}/start", get(auth::oidc_start))
        .route("/api/auth/oidc/callback", get(auth::oidc_callback))
        .route("/api/auth/me", get(auth::me))
        .route("/api/auth/logout", post(auth::logout))
        .route("/api/auth/mfa/totp", post(auth::mfa_totp))
        .route("/api/auth/mfa/webauthn/start", post(auth::mfa_webauthn_start))
        .route("/api/auth/mfa/webauthn/finish", post(auth::mfa_webauthn_finish))
        .route("/api/tokens", get(account::tokens_all))
        .route("/api/tokens/{id}", delete(account::tokens_revoke_any))
        .merge(account::router())
        .nest("/api", data::router(&state))
        .route(
            "/mcp",
            post(crate::mcp::handle)
                .get(crate::mcp::not_allowed)
                .delete(crate::mcp::not_allowed),
        )
        .layer(middleware::from_fn_with_state(state, resolve_host))
}

/// Namespace owning the request's domain, if any (put into request extensions).
#[derive(Clone)]
struct HostNsOpt(Option<namespace::Model>);

async fn resolve_host(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    let headers = req.headers();
    let forwarded = state
        .config
        .trust_forwarded_host
        .then(|| headers.get("x-forwarded-host"))
        .flatten();
    let host = forwarded
        .or_else(|| headers.get(header::HOST))
        .and_then(|h| h.to_str().ok())
        .map(|h| h.split(',').next().unwrap_or(h).trim().to_string())
        .or_else(|| req.uri().authority().map(|a| a.to_string()));
    let ns = match host {
        Some(h) => match namespaces::by_host(&state.db, &h).await {
            Ok(ns) => ns,
            Err(e) => return e.into_response(),
        },
        None => None,
    };
    req.extensions_mut().insert(HostNsOpt(ns));
    next.run(req).await
}

/// The namespace of the request's domain; unknown domains get `404`.
#[derive(Clone)]
pub struct HostNs(pub namespace::Model);

impl HostNs {
    fn from_parts(parts: &Parts) -> AppResult<Self> {
        parts
            .extensions
            .get::<HostNsOpt>()
            .and_then(|h| h.0.clone())
            .map(HostNs)
            .ok_or_else(|| AppError::NotFound("pro tuto doménu není nakonfigurován žádný namespace".into()))
    }

    /// Credentials (session or token) must belong to the domain's namespace.
    pub fn check(&self, ns: &namespace::Model) -> AppResult<()> {
        if self.0.id == ns.id {
            Ok(())
        } else {
            Err(AppError::Forbidden("přihlášení patří jiné doméně".into()))
        }
    }
}

impl FromRequestParts<AppState> for HostNs {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, _: &AppState) -> AppResult<Self> {
        Self::from_parts(parts)
    }
}

/// Which namespace this domain belongs to (`null` for an unknown domain).
async fn host(parts: axum::http::request::Parts) -> Json<Value> {
    let ns = HostNs::from_parts(&parts).ok();
    Json(json!({ "namespace": ns.map(|n| json!({ "slug": n.0.slug, "name": n.0.name })) }))
}

/// Any valid session, whatever its state.
pub struct AnySession {
    pub cur: session::Current,
}

impl FromRequestParts<AppState> for AnySession {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> AppResult<Self> {
        let host = HostNs::from_parts(parts)?;
        let jar = CookieJar::from_headers(&parts.headers);
        let token = jar
            .get(session::COOKIE)
            .map(|c| c.value().to_string())
            .ok_or(AppError::Unauthorized)?;
        let cur = session::lookup(&state.db, &token)
            .await?
            .ok_or(AppError::Unauthorized)?;
        host.check(&cur.namespace)?;
        Ok(Self { cur })
    }
}

/// A fully authenticated session (second factor passed when required).
pub struct Authed(pub session::Current);

impl FromRequestParts<AppState> for Authed {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> AppResult<Self> {
        let s = AnySession::from_request_parts(parts, state).await?;
        match s.cur.session.state.as_str() {
            STATE_AUTHENTICATED => Ok(Self(s.cur)),
            STATE_MFA_REQUIRED => Err(AppError::MfaRequired),
            _ => Err(AppError::Forbidden("nejprve si nastavte dvoufázové ověření".into())),
        }
    }
}

/// Authenticated request of the domain's namespace (session or personal access token).
pub struct Ns {
    pub ctx: Ctx,
    pub role: String,
    /// `false` for read-only tokens.
    pub can_write: bool,
    /// Authenticated by a personal access token (not a browser session).
    pub via_token: bool,
}

impl Ns {
    pub fn editor(&self) -> AppResult<()> {
        self.at_least("editor")
    }

    pub fn admin(&self) -> AppResult<()> {
        self.at_least("admin")
    }

    /// Admin signed in through the browser; personal access tokens are refused (backup, restore).
    pub fn session_admin(&self) -> AppResult<()> {
        if self.via_token {
            return Err(AppError::Forbidden(
                "jen po přihlášení v prohlížeči, ne přístupovým tokenem".into(),
            ));
        }
        self.admin()
    }

    /// Any user of the namespace, but not a read-only token (comments, attachments).
    pub fn writer(&self) -> AppResult<()> {
        self.at_least("viewer")
    }

    fn at_least(&self, role: &str) -> AppResult<()> {
        if !self.can_write {
            return Err(AppError::Forbidden("token má jen oprávnění ke čtení".into()));
        }
        if role_level(&self.role) >= role_level(role) {
            Ok(())
        } else {
            Err(AppError::forbidden())
        }
    }

    /// Bearer token authentication, `None` when the request carries no Bearer token.
    pub async fn from_bearer(parts: &Parts, state: &AppState) -> AppResult<Option<Self>> {
        let Some(auth) = parts.headers.get(header::AUTHORIZATION).and_then(|h| h.to_str().ok()) else {
            return Ok(None);
        };
        let Some(secret) = auth.strip_prefix("Bearer ").or_else(|| auth.strip_prefix("bearer ")) else {
            return Ok(None);
        };
        let host = HostNs::from_parts(parts)?;
        let t = pat::verify(&state.db, secret.trim())
            .await?
            .ok_or(AppError::Unauthorized)?;
        host.check(&t.namespace)?;
        Ok(Some(Self {
            role: t.user.role.clone(),
            can_write: t.token.scope == pat::SCOPE_WRITE,
            via_token: true,
            ctx: Ctx {
                db: state.db.clone(),
                ns: t.namespace,
                actor: format!("{} (token {})", t.user.username, t.token.name),
                user_id: Some(t.user.id),
                storage: state.storage.clone(),
            },
        }))
    }
}

impl FromRequestParts<AppState> for Ns {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> AppResult<Self> {
        if let Some(ns) = Self::from_bearer(parts, state).await? {
            return Ok(ns);
        }
        let Authed(cur) = Authed::from_request_parts(parts, state).await?;
        Ok(Self {
            role: cur.user.role.clone(),
            can_write: true,
            via_token: false,
            ctx: Ctx {
                db: state.db.clone(),
                ns: cur.namespace,
                user_id: Some(cur.user.id),
                actor: cur.user.username,
                storage: state.storage.clone(),
            },
        })
    }
}

/// Raw document response with a content type.
pub fn document(content_type: &'static str, body: String) -> Response {
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}
