use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, Set,
    TransactionTrait,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::customers::{self, CustomerRef};
use super::devices::TypeRef;
use super::{Ctx, audit, trimmed};
use crate::entity::{counter, counter_value, device_type};
use crate::error::{AppError, AppResult};
use crate::numbering::{self, Reset};

#[derive(Serialize)]
pub struct CounterValue {
    pub year: i32,
    pub customer: Option<CustomerRef>,
    pub value: i64,
}

#[derive(Serialize)]
pub struct CounterDto {
    pub id: Uuid,
    pub name: String,
    pub reset_yearly: bool,
    pub reset_per_customer: bool,
    pub values: Vec<CounterValue>,
    /// Device types numbered from this counter.
    pub device_types: Vec<TypeRef>,
    pub created_at: String,
}

#[derive(Deserialize)]
pub struct CounterInput {
    pub name: String,
    #[serde(default)]
    pub reset_yearly: bool,
    #[serde(default)]
    pub reset_per_customer: bool,
}

/// Sets one value of a counter (the last issued number of a period); `value` 0 restarts the
/// period from 1.
#[derive(Deserialize)]
pub struct CounterValueInput {
    /// Ignored (0) when the counter does not reset yearly.
    #[serde(default)]
    pub year: i32,
    /// Ignored when the counter does not reset per customer.
    pub customer_id: Option<Uuid>,
    pub value: i64,
}

impl CounterInput {
    pub fn reset(&self) -> Reset {
        Reset {
            yearly: self.reset_yearly,
            per_customer: self.reset_per_customer,
        }
    }
}

pub async fn dto<C: ConnectionTrait>(db: &C, c: counter::Model) -> AppResult<CounterDto> {
    let rows = counter_value::Entity::find()
        .filter(counter_value::Column::CounterId.eq(c.id))
        .order_by_desc(counter_value::Column::Year)
        .order_by_asc(counter_value::Column::CustomerId)
        .all(db)
        .await?;
    let refs = customers::refs(db, rows.iter().map(|v| v.customer_id).filter(|id| !id.is_nil())).await?;
    let values = rows
        .into_iter()
        .map(|v| CounterValue {
            year: v.year,
            customer: refs.get(&v.customer_id).cloned(),
            value: v.value,
        })
        .collect();
    let device_types = users(db, c.id)
        .await?
        .into_iter()
        .map(|t| TypeRef {
            id: t.id,
            code: t.code,
            name: t.name,
        })
        .collect();
    Ok(CounterDto {
        device_types,
        id: c.id,
        name: c.name,
        reset_yearly: c.reset_yearly,
        reset_per_customer: c.reset_per_customer,
        values,
        created_at: c.created_at.to_rfc3339(),
    })
}

/// Device types numbered from the counter.
async fn users<C: ConnectionTrait>(db: &C, counter_id: Uuid) -> AppResult<Vec<device_type::Model>> {
    Ok(device_type::Entity::find()
        .filter(device_type::Column::CounterId.eq(counter_id))
        .order_by_asc(device_type::Column::Code)
        .all(db)
        .await?)
}

pub async fn find<C: ConnectionTrait>(db: &C, ctx: &Ctx, id: Uuid) -> AppResult<counter::Model> {
    counter::Entity::find_by_id(id)
        .filter(counter::Column::NamespaceId.eq(ctx.ns_id()))
        .one(db)
        .await?
        .ok_or_else(|| AppError::not_found("počítadlo"))
}

pub async fn list(ctx: &Ctx) -> AppResult<Vec<CounterDto>> {
    let rows = counter::Entity::find()
        .filter(counter::Column::NamespaceId.eq(ctx.ns_id()))
        .order_by_asc(counter::Column::Name)
        .all(&ctx.db)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for c in rows {
        out.push(dto(&ctx.db, c).await?);
    }
    Ok(out)
}

pub async fn get(ctx: &Ctx, id: Uuid) -> AppResult<CounterDto> {
    dto(&ctx.db, find(&ctx.db, ctx, id).await?).await
}

pub async fn insert<C: ConnectionTrait>(db: &C, ctx: &Ctx, input: CounterInput) -> AppResult<counter::Model> {
    let m = counter::ActiveModel {
        namespace_id: Set(ctx.ns_id()),
        name: Set(trimmed(&input.name, "name")?),
        reset_yearly: Set(input.reset_yearly),
        reset_per_customer: Set(input.reset_per_customer),
        created_at: Set(chrono::Utc::now().into()),
        ..Default::default()
    }
    .insert(db)
    .await?;
    audit::record(db, ctx, "counter", m.id, "create", None, audit::snapshot(&m)).await?;
    Ok(m)
}

pub async fn create(ctx: &Ctx, input: CounterInput) -> AppResult<CounterDto> {
    let m = insert(&ctx.db, ctx, input).await?;
    dto(&ctx.db, m).await
}

pub async fn update(ctx: &Ctx, id: Uuid, input: CounterInput) -> AppResult<CounterDto> {
    let before = find(&ctx.db, ctx, id).await?;
    // every type on this counter must carry the year / customer the counter resets by
    for t in users(&ctx.db, id).await? {
        numbering::validate_pattern(&t.number_pattern, input.reset()).map_err(|e| match e {
            AppError::Validation { fields, .. } => AppError::field(
                "reset_yearly",
                format!("typ {}: {}", t.code, fields.into_values().next().unwrap_or_default()),
            ),
            e => e,
        })?;
    }
    let mut am: counter::ActiveModel = before.clone().into();
    am.name = Set(trimmed(&input.name, "name")?);
    am.reset_yearly = Set(input.reset_yearly);
    am.reset_per_customer = Set(input.reset_per_customer);
    let m = am.update(&ctx.db).await?;
    audit::record(
        &ctx.db,
        ctx,
        "counter",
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
    let used = device_type::Entity::find()
        .filter(device_type::Column::CounterId.eq(id))
        .count(&ctx.db)
        .await?;
    if used > 0 {
        return Err(AppError::Conflict(format!("počítadlo používá {used} typ(ů) zařízení")));
    }
    counter::Entity::delete_by_id(id).exec(&ctx.db).await?;
    audit::record(&ctx.db, ctx, "counter", id, "delete", audit::snapshot(&m), None).await?;
    Ok(())
}

/// Overrides (or with 0 resets) the last issued number of one period of the counter.
pub async fn set_value(ctx: &Ctx, id: Uuid, input: CounterValueInput) -> AppResult<CounterDto> {
    let txn = ctx.db.begin().await?;
    let c = find(&txn, ctx, id).await?;
    if input.value < 0 {
        return Err(AppError::field("value", "hodnota nesmí být záporná"));
    }
    let year = if c.reset_yearly {
        if !(1..=9999).contains(&input.year) {
            return Err(AppError::field("year", "zadejte rok"));
        }
        input.year
    } else {
        0
    };
    let customer_id = if c.reset_per_customer {
        let cid = input
            .customer_id
            .ok_or_else(|| AppError::field("customer_id", "počítadlo čísluje podle zákazníka, vyberte zákazníka"))?;
        customers::find(&txn, ctx, cid)
            .await
            .map_err(|_| AppError::field("customer_id", "zákazník neexistuje"))?;
        cid
    } else {
        Uuid::nil()
    };
    let key = (c.id, year, customer_id);
    let before = counter_value::Entity::find_by_id(key).one(&txn).await?;
    if before.as_ref().map_or(0, |v| v.value) != input.value {
        counter_value::Entity::delete_by_id(key).exec(&txn).await?;
        // 0 = nothing issued yet, same as a missing row
        if input.value > 0 {
            counter_value::ActiveModel {
                counter_id: Set(c.id),
                year: Set(year),
                customer_id: Set(customer_id),
                value: Set(input.value),
            }
            .insert(&txn)
            .await?;
        }
        let snap = |value: i64| {
            Some(serde_json::json!({
                "year": year,
                "customer_id": (!customer_id.is_nil()).then_some(customer_id),
                "value": value,
            }))
        };
        audit::record(
            &txn,
            ctx,
            "counter",
            c.id,
            "update",
            snap(before.map_or(0, |v| v.value)),
            snap(input.value),
        )
        .await?;
    }
    txn.commit().await?;
    dto(&ctx.db, c).await
}

/// The next number of `pattern` on this counter (does not consume it); `{CUST}` stays as is
/// without a customer.
pub async fn preview(ctx: &Ctx, id: Uuid, pattern: &str, customer_id: Option<Uuid>) -> AppResult<String> {
    let c = find(&ctx.db, ctx, id).await?;
    numbering::validate_pattern(pattern, (&c).into())?;
    let customer = match customer_id {
        Some(cid) => Some(customers::find(&ctx.db, ctx, cid).await?),
        None => None,
    };
    numbering::preview(&ctx.db, &c, pattern, customer.as_ref()).await
}
