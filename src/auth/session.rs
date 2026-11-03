use axum_extra::extract::cookie::{Cookie, SameSite};
use rand::RngCore;
use sea_orm::{ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, Set};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::entity::{namespace, session, user};
use crate::error::AppResult;

pub const COOKIE: &str = "evidence_session";

pub fn random_token() -> String {
    let mut b = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut b);
    hex::encode(b)
}

pub fn hash_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// Creates a session and returns the raw cookie token.
pub async fn create<C: ConnectionTrait>(
    db: &C,
    user: &user::Model,
    state: &str,
    backend: &str,
    hours: i64,
) -> AppResult<String> {
    let token = random_token();
    let now = chrono::Utc::now();
    // a session waiting for the second factor is short-lived
    let ttl = if state == super::STATE_AUTHENTICATED {
        chrono::Duration::hours(hours)
    } else {
        chrono::Duration::minutes(15)
    };
    session::ActiveModel {
        token_hash: Set(hash_token(&token)),
        user_id: Set(user.id),
        namespace_id: Set(user.namespace_id),
        state: Set(state.into()),
        backend: Set(backend.into()),
        created_at: Set(now.into()),
        expires_at: Set((now + ttl).into()),
        ..Default::default()
    }
    .insert(db)
    .await?;
    Ok(token)
}

pub struct Current {
    pub session: session::Model,
    pub user: user::Model,
    pub namespace: namespace::Model,
}

pub async fn lookup<C: ConnectionTrait>(db: &C, token: &str) -> AppResult<Option<Current>> {
    let Some(s) = session::Entity::find()
        .filter(session::Column::TokenHash.eq(hash_token(token)))
        .filter(session::Column::ExpiresAt.gt(chrono::Utc::now()))
        .one(db)
        .await?
    else {
        return Ok(None);
    };
    let Some(u) = user::Entity::find_by_id(s.user_id).one(db).await?.filter(|u| u.active) else {
        return Ok(None);
    };
    let Some(n) = namespace::Entity::find_by_id(s.namespace_id).one(db).await? else {
        return Ok(None);
    };
    Ok(Some(Current {
        session: s,
        user: u,
        namespace: n,
    }))
}

/// Moves a session to `authenticated` (after a passed or enrolled second factor).
pub async fn promote<C: ConnectionTrait>(db: &C, s: &session::Model, hours: i64) -> AppResult<()> {
    let mut am: session::ActiveModel = s.clone().into();
    am.state = Set(super::STATE_AUTHENTICATED.into());
    am.expires_at = Set((chrono::Utc::now() + chrono::Duration::hours(hours)).into());
    am.update(db).await?;
    Ok(())
}

pub async fn revoke<C: ConnectionTrait>(db: &C, token: &str) -> AppResult<()> {
    session::Entity::delete_many()
        .filter(session::Column::TokenHash.eq(hash_token(token)))
        .exec(db)
        .await?;
    Ok(())
}

pub async fn revoke_user<C: ConnectionTrait>(db: &C, user_id: Uuid) -> AppResult<()> {
    session::Entity::delete_many()
        .filter(session::Column::UserId.eq(user_id))
        .exec(db)
        .await?;
    Ok(())
}

pub async fn purge_expired<C: ConnectionTrait>(db: &C) -> AppResult<()> {
    session::Entity::delete_many()
        .filter(session::Column::ExpiresAt.lt(chrono::Utc::now()))
        .exec(db)
        .await?;
    Ok(())
}

pub fn cookie(token: String, secure: bool, hours: i64) -> Cookie<'static> {
    Cookie::build((COOKIE, token))
        .path("/")
        .http_only(true)
        .secure(secure)
        .same_site(SameSite::Lax)
        .max_age(time_duration(hours))
        .build()
}

pub fn removal(secure: bool) -> Cookie<'static> {
    Cookie::build((COOKIE, ""))
        .path("/")
        .http_only(true)
        .secure(secure)
        .same_site(SameSite::Lax)
        .max_age(time_duration(0))
        .build()
}

fn time_duration(hours: i64) -> time::Duration {
    time::Duration::hours(hours)
}
