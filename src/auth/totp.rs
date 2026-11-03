use rand::RngCore;
use sea_orm::{ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, Set};
use sha2::{Digest, Sha256};
use totp_rs::{Algorithm, Secret, TOTP};
use uuid::Uuid;

use crate::entity::{namespace, recovery_code, user, user_totp};
use crate::error::{AppError, AppResult};

const ISSUER: &str = "Evidence";
const STEP: u64 = 30;
const RECOVERY_CODES: usize = 10;

fn build(secret_b32: &str, ns: &namespace::Model, user: &user::Model) -> AppResult<TOTP> {
    let bytes = Secret::Encoded(secret_b32.to_string())
        .to_bytes()
        .map_err(|e| AppError::Internal(anyhow::anyhow!("totp secret: {e:?}")))?;
    TOTP::new(
        Algorithm::SHA1,
        6,
        1,
        STEP,
        bytes,
        Some(format!("{ISSUER} ({})", ns.slug)),
        user.username.clone(),
    )
    .map_err(|e| AppError::Internal(anyhow::anyhow!("totp: {e}")))
}

pub struct Setup {
    pub secret: String,
    pub otpauth_url: String,
}

/// Starts (or restarts) enrollment with a new unconfirmed secret.
pub async fn setup<C: ConnectionTrait>(db: &C, ns: &namespace::Model, user: &user::Model) -> AppResult<Setup> {
    if let Some(t) = user_totp::Entity::find_by_id(user.id).one(db).await?
        && t.confirmed
    {
        return Err(AppError::Conflict("TOTP je již nastaveno, nejprve ho odeberte".into()));
    }
    let secret = Secret::generate_secret().to_encoded().to_string();
    let totp = build(&secret, ns, user)?;
    user_totp::Entity::delete_by_id(user.id).exec(db).await?;
    user_totp::ActiveModel {
        user_id: Set(user.id),
        secret: Set(secret.clone()),
        confirmed: Set(false),
        last_step: Set(None),
        created_at: Set(chrono::Utc::now().into()),
    }
    .insert(db)
    .await?;
    Ok(Setup {
        secret,
        otpauth_url: totp.get_url(),
    })
}

/// Checks a code (±1 step) and rejects replays of an already used step.
async fn check_code<C: ConnectionTrait>(
    db: &C,
    ns: &namespace::Model,
    user: &user::Model,
    t: user_totp::Model,
    code: &str,
) -> AppResult<bool> {
    let totp = build(&t.secret, ns, user)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(anyhow::Error::from)?
        .as_secs();
    let code = code.trim().replace(' ', "");
    for time in [now.saturating_sub(STEP), now, now + STEP] {
        let step = (time / STEP) as i64;
        if totp.generate(time) == code && t.last_step.is_none_or(|last| step > last) {
            let mut am: user_totp::ActiveModel = t.into();
            am.last_step = Set(Some(step));
            am.update(db).await?;
            return Ok(true);
        }
    }
    Ok(false)
}

/// Confirms enrollment; returns fresh recovery codes.
pub async fn confirm<C: ConnectionTrait>(
    db: &C,
    ns: &namespace::Model,
    user: &user::Model,
    code: &str,
) -> AppResult<Vec<String>> {
    let t = user_totp::Entity::find_by_id(user.id)
        .one(db)
        .await?
        .ok_or_else(|| AppError::BadRequest("nejprve spusťte nastavení TOTP".into()))?;
    if t.confirmed {
        return Err(AppError::Conflict("TOTP je již potvrzeno".into()));
    }
    if !check_code(db, ns, user, t.clone(), code).await? {
        return Err(AppError::field("code", "neplatný kód"));
    }
    let mut am: user_totp::ActiveModel = user_totp::Entity::find_by_id(user.id)
        .one(db)
        .await?
        .expect("exists")
        .into();
    am.confirmed = Set(true);
    am.update(db).await?;
    regenerate_recovery(db, user.id).await
}

pub async fn regenerate_recovery<C: ConnectionTrait>(db: &C, user_id: Uuid) -> AppResult<Vec<String>> {
    recovery_code::Entity::delete_many()
        .filter(recovery_code::Column::UserId.eq(user_id))
        .exec(db)
        .await?;
    let mut codes = Vec::with_capacity(RECOVERY_CODES);
    for _ in 0..RECOVERY_CODES {
        let mut b = [0u8; 5];
        rand::thread_rng().fill_bytes(&mut b);
        let h = hex::encode(b);
        let code = format!("{}-{}", &h[..5], &h[5..]);
        recovery_code::ActiveModel {
            user_id: Set(user_id),
            code_hash: Set(hash_recovery(&code)),
            used_at: Set(None),
            ..Default::default()
        }
        .insert(db)
        .await?;
        codes.push(code);
    }
    Ok(codes)
}

fn hash_recovery(code: &str) -> String {
    hex::encode(Sha256::digest(
        code.trim().to_ascii_lowercase().replace(' ', "").as_bytes(),
    ))
}

/// Verifies a TOTP code or an unused recovery code.
pub async fn verify<C: ConnectionTrait>(
    db: &C,
    ns: &namespace::Model,
    user: &user::Model,
    code: &str,
) -> AppResult<bool> {
    if let Some(t) = user_totp::Entity::find_by_id(user.id)
        .one(db)
        .await?
        .filter(|t| t.confirmed)
        && check_code(db, ns, user, t, code).await?
    {
        return Ok(true);
    }
    if code.contains('-')
        && let Some(rc) = recovery_code::Entity::find()
            .filter(recovery_code::Column::UserId.eq(user.id))
            .filter(recovery_code::Column::CodeHash.eq(hash_recovery(code)))
            .filter(recovery_code::Column::UsedAt.is_null())
            .one(db)
            .await?
    {
        let mut am: recovery_code::ActiveModel = rc.into();
        am.used_at = Set(Some(chrono::Utc::now().into()));
        am.update(db).await?;
        return Ok(true);
    }
    Ok(false)
}

pub async fn remove<C: ConnectionTrait>(db: &C, user_id: Uuid) -> AppResult<()> {
    user_totp::Entity::delete_by_id(user_id).exec(db).await?;
    recovery_code::Entity::delete_many()
        .filter(recovery_code::Column::UserId.eq(user_id))
        .exec(db)
        .await?;
    Ok(())
}
