//! OIDC authorization code flow with PKCE (backend-for-frontend). Each namespace configures its
//! own identity providers; the redirect URI is shared and the flow is found by its `state`.

use std::time::{Duration, Instant};
use uuid::Uuid;

use openidconnect::core::{CoreAuthenticationFlow, CoreClient, CoreProviderMetadata};
use openidconnect::{
    AuthorizationCode, ClientId, ClientSecret, CsrfToken, IssuerUrl, Nonce, PkceCodeChallenge, PkceCodeVerifier,
    RedirectUrl, Scope,
};
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, Set};
use serde::{Deserialize, Serialize};

use super::flows;
use crate::entity::{identity_provider, user, user_identity};
use crate::error::{AppError, AppResult};
use crate::service::users;
use crate::state::AppState;

const META_TTL: Duration = Duration::from_secs(600);

#[derive(Serialize, Deserialize)]
struct Flow {
    idp_id: Uuid,
    pkce_verifier: String,
    nonce: String,
}

async fn metadata(state: &AppState, issuer: &str) -> AppResult<CoreProviderMetadata> {
    if let Some((at, meta)) = state.oidc_meta.lock().await.get(issuer)
        && at.elapsed() < META_TTL
    {
        return Ok(meta.clone());
    }
    let issuer_url = IssuerUrl::new(issuer.to_string()).map_err(|e| AppError::BadRequest(format!("issuer: {e}")))?;
    let meta = CoreProviderMetadata::discover_async(issuer_url, &state.http)
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("OIDC discovery {issuer}: {e}")))?;
    state
        .oidc_meta
        .lock()
        .await
        .insert(issuer.to_string(), (Instant::now(), meta.clone()));
    Ok(meta)
}

async fn client(
    state: &AppState,
    ns: &crate::entity::namespace::Model,
    idp: &identity_provider::Model,
) -> AppResult<
    CoreClient<
        openidconnect::EndpointSet,
        openidconnect::EndpointNotSet,
        openidconnect::EndpointNotSet,
        openidconnect::EndpointNotSet,
        openidconnect::EndpointMaybeSet,
        openidconnect::EndpointMaybeSet,
    >,
> {
    let meta = metadata(state, &idp.issuer_url).await?;
    let redirect = RedirectUrl::new(state.oidc_redirect_uri(ns)).map_err(anyhow::Error::from)?;
    Ok(CoreClient::from_provider_metadata(
        meta,
        ClientId::new(idp.client_id.clone()),
        idp.client_secret.clone().map(ClientSecret::new),
    )
    .set_redirect_uri(redirect))
}

/// Returns the URL to redirect the browser to.
pub async fn start(
    state: &AppState,
    ns: &crate::entity::namespace::Model,
    idp: &identity_provider::Model,
) -> AppResult<String> {
    let client = client(state, ns, idp).await?;
    let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
    let mut req = client.authorize_url(
        CoreAuthenticationFlow::AuthorizationCode,
        CsrfToken::new_random,
        Nonce::new_random,
    );
    for s in idp.scopes.split_whitespace().filter(|s| *s != "openid") {
        req = req.add_scope(Scope::new(s.to_string()));
    }
    let (url, csrf, nonce) = req.set_pkce_challenge(challenge).url();
    flows::put(
        &state.db,
        &format!("oidc:{}", csrf.secret()),
        "oidc",
        &Flow {
            idp_id: idp.id,
            pkce_verifier: verifier.secret().clone(),
            nonce: nonce.secret().clone(),
        },
        10,
    )
    .await?;
    Ok(url.to_string())
}

pub struct Outcome {
    pub idp: identity_provider::Model,
    pub user: user::Model,
}

/// Finishes the flow: exchanges the code, verifies the ID token and maps the subject to a user
/// of the IdP's namespace (auto-provisioning when enabled).
pub async fn callback(state: &AppState, code: &str, csrf_state: &str) -> AppResult<Outcome> {
    let flow: Flow = flows::take(&state.db, &format!("oidc:{csrf_state}"), "oidc").await?;
    let idp = identity_provider::Entity::find_by_id(flow.idp_id)
        .one(&state.db)
        .await?
        .filter(|i| i.enabled)
        .ok_or_else(|| AppError::BadRequest("poskytovatel identity není dostupný".into()))?;
    let ns = crate::entity::namespace::Entity::find_by_id(idp.namespace_id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::not_found("namespace"))?;
    let client = client(state, &ns, &idp).await?;
    let token = client
        .exchange_code(AuthorizationCode::new(code.to_string()))
        .map_err(|e| AppError::Internal(anyhow::anyhow!("OIDC: {e}")))?
        .set_pkce_verifier(PkceCodeVerifier::new(flow.pkce_verifier))
        .request_async(&state.http)
        .await
        .map_err(|e| AppError::BadRequest(format!("výměna kódu u poskytovatele selhala: {e}")))?;
    let id_token = openidconnect::TokenResponse::id_token(&token)
        .ok_or_else(|| AppError::BadRequest("poskytovatel nevrátil ID token".into()))?;
    let claims = id_token
        .claims(&client.id_token_verifier(), &Nonce::new(flow.nonce))
        .map_err(|e| AppError::BadRequest(format!("neplatný ID token: {e}")))?;
    let subject = claims.subject().as_str().to_string();
    let email = claims.email().map(|e| e.as_str().to_string());
    let name = claims.name().and_then(|n| n.get(None)).map(|n| n.as_str().to_string());
    let username = match idp.username_claim.as_str() {
        "email" => email.clone(),
        "sub" => Some(subject.clone()),
        "name" => name.clone(),
        _ => claims.preferred_username().map(|u| u.as_str().to_string()),
    }
    .or_else(|| email.clone())
    .unwrap_or_else(|| subject.clone());

    let linked = user_identity::Entity::find()
        .filter(user_identity::Column::IdpId.eq(idp.id))
        .filter(user_identity::Column::Subject.eq(&subject))
        .one(&state.db)
        .await?;
    let user = match linked {
        Some(l) => user::Entity::find_by_id(l.user_id)
            .one(&state.db)
            .await?
            .ok_or_else(|| AppError::Internal(anyhow::anyhow!("dangling identity")))?,
        None if idp.auto_provision => {
            if users::by_username(&state.db, idp.namespace_id, &username)
                .await?
                .is_some()
            {
                return Err(AppError::Conflict(format!(
                    "uživatel „{username}“ již existuje – požádejte administrátora o propojení účtu"
                )));
            }
            let u = user::ActiveModel {
                namespace_id: Set(idp.namespace_id),
                username: Set(username),
                email: Set(email),
                display_name: Set(name.unwrap_or_default()),
                password_hash: Set(None),
                role: Set(idp.default_role.clone()),
                active: Set(true),
                created_at: Set(chrono::Utc::now().into()),
                ..Default::default()
            }
            .insert(&state.db)
            .await?;
            user_identity::ActiveModel {
                user_id: Set(u.id),
                idp_id: Set(idp.id),
                subject: Set(subject),
                created_at: Set(chrono::Utc::now().into()),
                ..Default::default()
            }
            .insert(&state.db)
            .await?;
            u
        }
        None => {
            return Err(AppError::Forbidden(format!(
                "účet „{username}“ není v tomto namespace registrován"
            )));
        }
    };
    if !user.active {
        return Err(AppError::Forbidden("účet je zablokován".into()));
    }
    Ok(Outcome { idp, user })
}
