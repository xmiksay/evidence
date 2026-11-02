use sea_orm::{ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, Set};
use serde::Serialize;
use webauthn_rs::prelude::*;

use super::flows;
use crate::entity::{user, webauthn_credential};
use crate::error::{AppError, AppResult};

pub fn build(public_url: &url::Url) -> anyhow::Result<Webauthn> {
    let rp_id = public_url
        .host_str()
        .ok_or_else(|| anyhow::anyhow!("public URL has no host"))?;
    Ok(WebauthnBuilder::new(rp_id, public_url)?.rp_name("Evidence").build()?)
}

#[derive(Serialize)]
pub struct PasskeyDto {
    pub id: i64,
    pub name: String,
    pub created_at: String,
    pub last_used_at: Option<String>,
}

impl From<webauthn_credential::Model> for PasskeyDto {
    fn from(m: webauthn_credential::Model) -> Self {
        Self {
            id: m.id,
            name: m.name,
            created_at: m.created_at.to_rfc3339(),
            last_used_at: m.last_used_at.map(|t| t.to_rfc3339()),
        }
    }
}

pub async fn list<C: ConnectionTrait>(db: &C, user_id: i64) -> AppResult<Vec<webauthn_credential::Model>> {
    Ok(webauthn_credential::Entity::find()
        .filter(webauthn_credential::Column::UserId.eq(user_id))
        .order_by_asc(webauthn_credential::Column::Id)
        .all(db)
        .await?)
}

fn passkey(m: &webauthn_credential::Model) -> AppResult<Passkey> {
    serde_json::from_value(m.passkey.clone()).map_err(|e| AppError::Internal(e.into()))
}

fn wa_err(e: WebauthnError) -> AppError {
    AppError::BadRequest(format!("WebAuthn: {e}"))
}

/// Stable WebAuthn user handle derived from namespace + user id.
fn user_handle(u: &user::Model) -> Uuid {
    Uuid::from_u64_pair(u.namespace_id as u64, u.id as u64)
}

#[derive(serde::Serialize, serde::Deserialize)]
struct RegState {
    name: String,
    state: PasskeyRegistration,
}

pub async fn register_start<C: ConnectionTrait>(
    db: &C,
    wa: &Webauthn,
    flow_key: &str,
    u: &user::Model,
    name: &str,
) -> AppResult<CreationChallengeResponse> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::field("name", "zadejte název klíče"));
    }
    let existing = list(db, u.id).await?;
    let exclude: Vec<CredentialID> = existing
        .iter()
        .filter_map(|m| passkey(m).ok())
        .map(|p| p.cred_id().clone())
        .collect();
    let display = if u.display_name.is_empty() {
        &u.username
    } else {
        &u.display_name
    };
    let (ccr, state) = wa
        .start_passkey_registration(user_handle(u), &u.username, display, Some(exclude))
        .map_err(wa_err)?;
    flows::put(
        db,
        &format!("wa-reg:{flow_key}"),
        "webauthn_reg",
        &RegState {
            name: name.into(),
            state,
        },
        10,
    )
    .await?;
    Ok(ccr)
}

pub async fn register_finish<C: ConnectionTrait>(
    db: &C,
    wa: &Webauthn,
    flow_key: &str,
    u: &user::Model,
    cred: &RegisterPublicKeyCredential,
) -> AppResult<webauthn_credential::Model> {
    let st: RegState = flows::take(db, &format!("wa-reg:{flow_key}"), "webauthn_reg").await?;
    let pk = wa.finish_passkey_registration(cred, &st.state).map_err(wa_err)?;
    Ok(webauthn_credential::ActiveModel {
        user_id: Set(u.id),
        name: Set(st.name),
        credential_id: Set(hex::encode(pk.cred_id().as_ref())),
        passkey: Set(serde_json::to_value(&pk).map_err(anyhow::Error::from)?),
        created_at: Set(chrono::Utc::now().into()),
        last_used_at: Set(None),
        ..Default::default()
    }
    .insert(db)
    .await?)
}

pub async fn auth_start<C: ConnectionTrait>(
    db: &C,
    wa: &Webauthn,
    flow_key: &str,
    u: &user::Model,
) -> AppResult<RequestChallengeResponse> {
    let keys: Vec<Passkey> = list(db, u.id).await?.iter().filter_map(|m| passkey(m).ok()).collect();
    if keys.is_empty() {
        return Err(AppError::BadRequest("uživatel nemá žádný bezpečnostní klíč".into()));
    }
    let (rcr, state) = wa.start_passkey_authentication(&keys).map_err(wa_err)?;
    flows::put(db, &format!("wa-auth:{flow_key}"), "webauthn_auth", &state, 5).await?;
    Ok(rcr)
}

pub async fn auth_finish<C: ConnectionTrait>(
    db: &C,
    wa: &Webauthn,
    flow_key: &str,
    u: &user::Model,
    cred: &PublicKeyCredential,
) -> AppResult<()> {
    let state: PasskeyAuthentication = flows::take(db, &format!("wa-auth:{flow_key}"), "webauthn_auth").await?;
    let result = wa.finish_passkey_authentication(cred, &state).map_err(wa_err)?;
    let cred_hex = hex::encode(result.cred_id().as_ref());
    let row = webauthn_credential::Entity::find()
        .filter(webauthn_credential::Column::UserId.eq(u.id))
        .filter(webauthn_credential::Column::CredentialId.eq(cred_hex))
        .one(db)
        .await?
        .ok_or_else(|| AppError::BadRequest("neznámý bezpečnostní klíč".into()))?;
    let mut pk = passkey(&row)?;
    pk.update_credential(&result);
    let mut am: webauthn_credential::ActiveModel = row.into();
    am.passkey = Set(serde_json::to_value(&pk).map_err(anyhow::Error::from)?);
    am.last_used_at = Set(Some(chrono::Utc::now().into()));
    am.update(db).await?;
    Ok(())
}

pub async fn remove<C: ConnectionTrait>(db: &C, user_id: i64, id: i64) -> AppResult<()> {
    let res = webauthn_credential::Entity::delete_many()
        .filter(webauthn_credential::Column::UserId.eq(user_id))
        .filter(webauthn_credential::Column::Id.eq(id))
        .exec(db)
        .await?;
    if res.rows_affected == 0 {
        return Err(AppError::not_found("bezpečnostní klíč"));
    }
    Ok(())
}
