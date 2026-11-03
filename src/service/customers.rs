use std::collections::HashMap;
use uuid::Uuid;

use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder,
    Set,
};
use serde::{Deserialize, Serialize};

use super::{Ctx, audit, trimmed};
use crate::entity::{customer, device};
use crate::error::{AppError, AppResult};

#[derive(Clone, Serialize)]
pub struct CustomerRef {
    pub id: Uuid,
    pub code: String,
    pub name: String,
}

impl From<&customer::Model> for CustomerRef {
    fn from(c: &customer::Model) -> Self {
        Self {
            id: c.id,
            code: c.code.clone(),
            name: c.name.clone(),
        }
    }
}

#[derive(Serialize)]
pub struct CustomerDto {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub ico: Option<String>,
    pub dic: Option<String>,
    pub address: String,
    pub contact_person: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub note: String,
    pub active: bool,
    pub device_count: u64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Deserialize)]
pub struct CustomerInput {
    pub code: String,
    pub name: String,
    pub ico: Option<String>,
    pub dic: Option<String>,
    #[serde(default)]
    pub address: String,
    pub contact_person: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    #[serde(default)]
    pub note: String,
    #[serde(default = "yes")]
    pub active: bool,
}

fn yes() -> bool {
    true
}

#[derive(Default, Deserialize)]
pub struct ListQuery {
    pub q: Option<String>,
    pub active: Option<bool>,
}

fn opt(s: Option<String>) -> Option<String> {
    s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn check_code(code: &str) -> AppResult<String> {
    let code = trimmed(code, "code")?;
    if code.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        Ok(code)
    } else {
        Err(AppError::field("code", "kód smí obsahovat jen A-Z, a-z, 0-9, _ a -"))
    }
}

pub async fn find<C: ConnectionTrait>(db: &C, ctx: &Ctx, id: Uuid) -> AppResult<customer::Model> {
    customer::Entity::find_by_id(id)
        .filter(customer::Column::NamespaceId.eq(ctx.ns_id()))
        .one(db)
        .await?
        .ok_or_else(|| AppError::not_found("zákazník"))
}

pub async fn find_by_code(ctx: &Ctx, code: &str) -> AppResult<customer::Model> {
    customer::Entity::find()
        .filter(customer::Column::NamespaceId.eq(ctx.ns_id()))
        .filter(customer::Column::Code.eq(code))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("zákazník {code} nenalezen")))
}

/// References of the given customers by id.
pub async fn refs<C: ConnectionTrait>(
    db: &C,
    ids: impl IntoIterator<Item = Uuid>,
) -> AppResult<HashMap<Uuid, CustomerRef>> {
    let ids: Vec<Uuid> = ids.into_iter().collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    Ok(customer::Entity::find()
        .filter(customer::Column::Id.is_in(ids))
        .all(db)
        .await?
        .iter()
        .map(|c| (c.id, c.into()))
        .collect())
}

async fn dto<C: ConnectionTrait>(db: &C, c: customer::Model) -> AppResult<CustomerDto> {
    let device_count = device::Entity::find()
        .filter(device::Column::CustomerId.eq(c.id))
        .count(db)
        .await?;
    Ok(CustomerDto {
        id: c.id,
        code: c.code,
        name: c.name,
        ico: c.ico,
        dic: c.dic,
        address: c.address,
        contact_person: c.contact_person,
        email: c.email,
        phone: c.phone,
        note: c.note,
        active: c.active,
        device_count,
        created_at: c.created_at.to_rfc3339(),
        updated_at: c.updated_at.to_rfc3339(),
    })
}

/// Full customer as seen by label templates.
pub async fn get_model(ctx: &Ctx, id: Uuid) -> AppResult<CustomerDto> {
    dto(&ctx.db, find(&ctx.db, ctx, id).await?).await
}

pub async fn list(ctx: &Ctx, q: ListQuery) -> AppResult<Vec<CustomerDto>> {
    use sea_orm::sea_query::extension::postgres::PgExpr;
    let mut query = customer::Entity::find().filter(customer::Column::NamespaceId.eq(ctx.ns_id()));
    if let Some(text) = q.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let pat = format!(
            "%{}%",
            text.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
        );
        query = query.filter(
            Condition::any()
                .add(Expr::col(customer::Column::Code).ilike(pat.clone()))
                .add(Expr::col(customer::Column::Name).ilike(pat.clone()))
                .add(Expr::col(customer::Column::Ico).ilike(pat)),
        );
    }
    if let Some(a) = q.active {
        query = query.filter(customer::Column::Active.eq(a));
    }
    let rows = query.order_by_asc(customer::Column::Code).all(&ctx.db).await?;
    let mut out = Vec::with_capacity(rows.len());
    for c in rows {
        out.push(dto(&ctx.db, c).await?);
    }
    Ok(out)
}

pub async fn get(ctx: &Ctx, id: Uuid) -> AppResult<CustomerDto> {
    get_model(ctx, id).await
}

fn apply(am: &mut customer::ActiveModel, input: CustomerInput) -> AppResult<()> {
    am.code = Set(check_code(&input.code)?);
    am.name = Set(trimmed(&input.name, "name")?);
    am.ico = Set(opt(input.ico));
    am.dic = Set(opt(input.dic));
    am.address = Set(input.address.trim().to_string());
    am.contact_person = Set(opt(input.contact_person));
    am.email = Set(opt(input.email));
    am.phone = Set(opt(input.phone));
    am.note = Set(input.note);
    am.active = Set(input.active);
    am.updated_at = Set(chrono::Utc::now().into());
    Ok(())
}

pub async fn create(ctx: &Ctx, input: CustomerInput) -> AppResult<CustomerDto> {
    let mut am = customer::ActiveModel {
        namespace_id: Set(ctx.ns_id()),
        created_at: Set(chrono::Utc::now().into()),
        ..Default::default()
    };
    apply(&mut am, input)?;
    let m = am.insert(&ctx.db).await?;
    audit::record(&ctx.db, ctx, "customer", m.id, "create", None, audit::snapshot(&m)).await?;
    dto(&ctx.db, m).await
}

pub async fn update(ctx: &Ctx, id: Uuid, input: CustomerInput) -> AppResult<CustomerDto> {
    let before = find(&ctx.db, ctx, id).await?;
    let mut am: customer::ActiveModel = before.clone().into();
    apply(&mut am, input)?;
    let m = am.update(&ctx.db).await?;
    audit::record(
        &ctx.db,
        ctx,
        "customer",
        id,
        "update",
        audit::snapshot(&before),
        audit::snapshot(&m),
    )
    .await?;
    dto(&ctx.db, m).await
}

pub async fn delete(ctx: &Ctx, id: Uuid) -> AppResult<()> {
    let m = find(&ctx.db, ctx, id).await?;
    let used = device::Entity::find()
        .filter(device::Column::CustomerId.eq(id))
        .count(&ctx.db)
        .await?;
    if used > 0 {
        return Err(AppError::Conflict(format!("zákazníka používá {used} zařízení")));
    }
    // counter values kept per customer are only meaningful while the customer exists
    crate::entity::counter_value::Entity::delete_many()
        .filter(crate::entity::counter_value::Column::CustomerId.eq(id))
        .exec(&ctx.db)
        .await?;
    customer::Entity::delete_by_id(id).exec(&ctx.db).await?;
    audit::record(&ctx.db, ctx, "customer", id, "delete", audit::snapshot(&m), None).await?;
    Ok(())
}
