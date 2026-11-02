use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum_extra::extract::CookieJar;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use webauthn_rs::prelude::PublicKeyCredential;

use super::{AnySession, HostNs};
use crate::auth::{
    self, BACKEND_LOCAL, STATE_MFA_REQUIRED, STATE_MFA_SETUP_REQUIRED, oidc, password, session, totp, webauthn,
};
use crate::entity::{identity_provider, namespace, user};
use crate::error::{AppError, AppResult};
use crate::service::users;
use crate::state::AppState;

#[derive(Serialize)]
pub struct SessionDto {
    state: String,
    namespace: Value,
    user: Value,
    mfa_methods: Vec<&'static str>,
}

pub async fn session_dto(
    state: &AppState,
    st: &str,
    user: &user::Model,
    ns: &namespace::Model,
) -> AppResult<SessionDto> {
    let mfa_methods = if st == STATE_MFA_SETUP_REQUIRED {
        vec!["totp", "webauthn"]
    } else {
        auth::mfa_methods(&state.db, user.id).await?
    };
    Ok(SessionDto {
        state: st.to_string(),
        namespace: json!({ "slug": ns.slug, "name": ns.name }),
        user: json!({
            "id": user.id, "username": user.username, "display_name": user.display_name,
            "email": user.email, "role": user.role,
        }),
        mfa_methods,
    })
}

pub async fn config(State(state): State<AppState>, HostNs(ns): HostNs) -> AppResult<Json<Value>> {
    use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder};
    let idps: Vec<Value> = identity_provider::Entity::find()
        .filter(identity_provider::Column::NamespaceId.eq(ns.id))
        .filter(identity_provider::Column::Enabled.eq(true))
        .order_by_asc(identity_provider::Column::Name)
        .all(&state.db)
        .await?
        .into_iter()
        .map(|i| json!({ "slug": i.slug, "name": i.name }))
        .collect();
    Ok(Json(json!({
        "namespace": { "slug": ns.slug, "name": ns.name },
        "local_login": ns.local_login_enabled,
        "idps": idps,
    })))
}

#[derive(Deserialize)]
pub struct LoginInput {
    username: String,
    password: String,
}

pub async fn login(
    State(state): State<AppState>,
    HostNs(ns): HostNs,
    jar: CookieJar,
    Json(input): Json<LoginInput>,
) -> AppResult<(CookieJar, Json<SessionDto>)> {
    if !ns.local_login_enabled {
        return Err(AppError::Forbidden(
            "přihlášení heslem není v tomto namespace povoleno".into(),
        ));
    }
    let bad = || AppError::validation("neplatné přihlašovací údaje");
    let user = users::by_username(&state.db, ns.id, input.username.trim()).await?;
    let user = match user {
        Some(u)
            if u.active
                && u.password_hash
                    .as_deref()
                    .is_some_and(|h| password::verify(&input.password, h)) =>
        {
            u
        }
        Some(_) => return Err(bad()),
        None => {
            password::dummy_verify(&input.password);
            return Err(bad());
        }
    };
    let st = auth::state_after_primary(&state.db, &user, true, ns.local_require_mfa).await?;
    let token = session::create(&state.db, &user, st, BACKEND_LOCAL, state.config.session_hours).await?;
    let jar = jar.add(session::cookie(
        token,
        state.secure_cookies(&ns),
        state.config.session_hours,
    ));
    Ok((jar, Json(session_dto(&state, st, &user, &ns).await?)))
}

pub async fn me(State(state): State<AppState>, s: AnySession) -> AppResult<Json<SessionDto>> {
    let c = &s.cur;
    Ok(Json(
        session_dto(&state, &c.session.state, &c.user, &c.namespace).await?,
    ))
}

pub async fn logout(
    State(state): State<AppState>,
    HostNs(ns): HostNs,
    jar: CookieJar,
) -> AppResult<(CookieJar, StatusCode)> {
    if let Some(c) = jar.get(session::COOKIE) {
        session::revoke(&state.db, c.value()).await?;
    }
    Ok((
        jar.add(session::removal(state.secure_cookies(&ns))),
        StatusCode::NO_CONTENT,
    ))
}

fn pending(s: &AnySession) -> AppResult<()> {
    if s.cur.session.state == STATE_MFA_REQUIRED {
        Ok(())
    } else {
        Err(AppError::BadRequest("druhé ověření není vyžadováno".into()))
    }
}

#[derive(Deserialize)]
pub struct CodeInput {
    code: String,
}

pub async fn mfa_totp(
    State(state): State<AppState>,
    s: AnySession,
    Json(input): Json<CodeInput>,
) -> AppResult<Json<SessionDto>> {
    pending(&s)?;
    let c = &s.cur;
    if !totp::verify(&state.db, &c.namespace, &c.user, &input.code).await? {
        return Err(AppError::field("code", "neplatný kód"));
    }
    session::promote(&state.db, &c.session, state.config.session_hours).await?;
    Ok(Json(
        session_dto(&state, auth::STATE_AUTHENTICATED, &c.user, &c.namespace).await?,
    ))
}

pub async fn mfa_webauthn_start(State(state): State<AppState>, s: AnySession) -> AppResult<impl IntoResponse> {
    pending(&s)?;
    let c = &s.cur;
    let rcr = webauthn::auth_start(
        &state.db,
        &state.webauthn(&c.namespace)?,
        &c.session.token_hash,
        &c.user,
    )
    .await?;
    Ok(Json(rcr))
}

pub async fn mfa_webauthn_finish(
    State(state): State<AppState>,
    s: AnySession,
    Json(cred): Json<PublicKeyCredential>,
) -> AppResult<Json<SessionDto>> {
    pending(&s)?;
    let c = &s.cur;
    webauthn::auth_finish(
        &state.db,
        &state.webauthn(&c.namespace)?,
        &c.session.token_hash,
        &c.user,
        &cred,
    )
    .await?;
    session::promote(&state.db, &c.session, state.config.session_hours).await?;
    Ok(Json(
        session_dto(&state, auth::STATE_AUTHENTICATED, &c.user, &c.namespace).await?,
    ))
}

pub async fn oidc_start(State(state): State<AppState>, HostNs(ns): HostNs, Path(idp): Path<String>) -> Response {
    let result: AppResult<String> = async {
        use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
        let idp = identity_provider::Entity::find()
            .filter(identity_provider::Column::NamespaceId.eq(ns.id))
            .filter(identity_provider::Column::Slug.eq(&idp))
            .filter(identity_provider::Column::Enabled.eq(true))
            .one(&state.db)
            .await?
            .ok_or_else(|| AppError::not_found("poskytovatel identity"))?;
        oidc::start(&state, &ns, &idp).await
    }
    .await;
    match result {
        Ok(url) => Redirect::to(&url).into_response(),
        Err(e) => login_error(&e.to_string()),
    }
}

fn login_error(msg: &str) -> Response {
    let q: String = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("error", msg)
        .finish();
    Redirect::to(&format!("/login?{q}")).into_response()
}

#[derive(Deserialize)]
pub struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

pub async fn oidc_callback(
    State(state): State<AppState>,
    host: HostNs,
    jar: CookieJar,
    Query(q): Query<CallbackQuery>,
) -> Response {
    let fail = |msg: String| login_error(&msg);
    if let Some(err) = q.error {
        return fail(q.error_description.unwrap_or(err));
    }
    let (Some(code), Some(csrf)) = (q.code, q.state) else {
        return fail("chybí parametry odpovědi poskytovatele".into());
    };
    let result: AppResult<(String, &'static str, bool)> = async {
        let out = oidc::callback(&state, &code, &csrf).await?;
        let ns = namespace::Entity::find_by_id(out.idp.namespace_id)
            .one(&state.db)
            .await?
            .ok_or_else(|| AppError::not_found("namespace"))?;
        // the cookie is set for this host, so it has to be the namespace's one
        host.check(&ns)?;
        let st = auth::state_after_primary(&state.db, &out.user, false, out.idp.require_mfa).await?;
        let token = session::create(
            &state.db,
            &out.user,
            st,
            &format!("idp:{}", out.idp.slug),
            state.config.session_hours,
        )
        .await?;
        Ok((token, st, state.secure_cookies(&ns)))
    }
    .await;
    use sea_orm::EntityTrait;
    match result {
        Ok((token, st, secure)) => {
            let jar = jar.add(session::cookie(token, secure, state.config.session_hours));
            let target = if st == auth::STATE_AUTHENTICATED {
                "/"
            } else {
                "/login?step=mfa"
            };
            (jar, Redirect::to(target)).into_response()
        }
        Err(e) => fail(e.to_string()),
    }
}
