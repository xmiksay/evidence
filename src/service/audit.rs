use sea_orm::{ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect, Set};
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use super::Ctx;
use crate::entity::audit_log;
use crate::error::AppResult;

pub async fn record<C: ConnectionTrait>(
    db: &C,
    ctx: &Ctx,
    entity: &str,
    entity_id: Uuid,
    action: &str,
    before: Option<Value>,
    after: Option<Value>,
) -> AppResult<()> {
    audit_log::ActiveModel {
        namespace_id: Set(ctx.ns_id()),
        entity: Set(entity.into()),
        entity_id: Set(entity_id),
        action: Set(action.into()),
        actor: Set(ctx.actor.clone()),
        before: Set(before),
        after: Set(after),
        at: Set(chrono::Utc::now().into()),
        ..Default::default()
    }
    .insert(db)
    .await?;
    Ok(())
}

pub fn snapshot<T: Serialize>(v: &T) -> Option<Value> {
    serde_json::to_value(v).ok()
}

#[derive(Serialize)]
pub struct AuditEntry {
    pub id: Uuid,
    pub entity: String,
    pub entity_id: Uuid,
    pub action: String,
    pub actor: String,
    pub before: Option<Value>,
    pub after: Option<Value>,
    pub at: String,
}

impl From<audit_log::Model> for AuditEntry {
    fn from(m: audit_log::Model) -> Self {
        Self {
            id: m.id,
            entity: m.entity,
            entity_id: m.entity_id,
            action: m.action,
            actor: m.actor,
            before: m.before,
            after: m.after,
            at: m.at.to_rfc3339(),
        }
    }
}

pub async fn list(ctx: &Ctx, entity: Option<&str>, entity_id: Option<Uuid>, limit: u64) -> AppResult<Vec<AuditEntry>> {
    let mut q = audit_log::Entity::find().filter(audit_log::Column::NamespaceId.eq(ctx.ns_id()));
    if let Some(e) = entity {
        q = q.filter(audit_log::Column::Entity.eq(e));
    }
    if let Some(id) = entity_id {
        q = q.filter(audit_log::Column::EntityId.eq(id));
    }
    let rows = q
        .order_by_desc(audit_log::Column::Id)
        .limit(limit.min(1000))
        .all(&ctx.db)
        .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}
