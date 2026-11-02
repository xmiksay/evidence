use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, Set,
    TransactionTrait,
};
use serde::{Deserialize, Serialize};

use super::counters::{self, CounterDto, CounterInput};
use super::{Ctx, audit, trimmed};
use crate::entity::{device_type, number_series};
use crate::error::{AppError, AppResult};
use crate::numbering;

#[derive(Serialize)]
pub struct SeriesDto {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub pattern: String,
    pub counter_id: i64,
    pub counter: CounterDto,
    /// The counter is used by more than this series (one global sequence).
    pub shared_counter: bool,
    /// Devices numbered from this series must have a customer.
    pub requires_customer: bool,
    pub created_at: String,
}

#[derive(Deserialize)]
pub struct SeriesInput {
    pub code: String,
    pub name: String,
    pub pattern: String,
    pub counter_id: Option<i64>,
    /// Resets of the private counter created when `counter_id` is missing.
    #[serde(default)]
    pub counter_reset_yearly: bool,
    #[serde(default)]
    pub counter_reset_per_customer: bool,
}

async fn dto<C: ConnectionTrait>(db: &C, ctx: &Ctx, s: number_series::Model) -> AppResult<SeriesDto> {
    let counter = counters::find(db, ctx, s.counter_id).await?;
    let users = number_series::Entity::find()
        .filter(number_series::Column::CounterId.eq(s.counter_id))
        .count(db)
        .await?;
    Ok(SeriesDto {
        requires_customer: numbering::requires_customer(&s.pattern, (&counter).into()),
        id: s.id,
        code: s.code,
        name: s.name,
        pattern: s.pattern,
        counter_id: s.counter_id,
        counter: counters::dto(db, counter).await?,
        shared_counter: users > 1,
        created_at: s.created_at.to_rfc3339(),
    })
}

pub async fn find<C: ConnectionTrait>(db: &C, ctx: &Ctx, id: i64) -> AppResult<number_series::Model> {
    number_series::Entity::find_by_id(id)
        .filter(number_series::Column::NamespaceId.eq(ctx.ns_id()))
        .one(db)
        .await?
        .ok_or_else(|| AppError::not_found("číselná řada"))
}

pub async fn list(ctx: &Ctx) -> AppResult<Vec<SeriesDto>> {
    let rows = number_series::Entity::find()
        .filter(number_series::Column::NamespaceId.eq(ctx.ns_id()))
        .order_by_asc(number_series::Column::Code)
        .all(&ctx.db)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for s in rows {
        out.push(dto(&ctx.db, ctx, s).await?);
    }
    Ok(out)
}

pub async fn get(ctx: &Ctx, id: i64) -> AppResult<SeriesDto> {
    dto(&ctx.db, ctx, find(&ctx.db, ctx, id).await?).await
}

pub async fn create(ctx: &Ctx, input: SeriesInput) -> AppResult<SeriesDto> {
    let code = trimmed(&input.code, "code")?;
    let input_pattern = input.pattern.clone();
    let txn = ctx.db.begin().await?;
    let counter = match input.counter_id {
        Some(id) => counters::find(&txn, ctx, id).await?,
        None => {
            let input = CounterInput {
                name: format!("řada {code}"),
                reset_yearly: input.counter_reset_yearly,
                reset_per_customer: input.counter_reset_per_customer,
            };
            numbering::validate_pattern(
                &input_pattern,
                numbering::Reset {
                    yearly: input.reset_yearly,
                    per_customer: input.reset_per_customer,
                },
            )?;
            counters::insert(&txn, ctx, input).await?
        }
    };
    numbering::validate_pattern(&input.pattern, (&counter).into())?;
    let m = number_series::ActiveModel {
        namespace_id: Set(ctx.ns_id()),
        code: Set(code),
        name: Set(trimmed(&input.name, "name")?),
        pattern: Set(input.pattern),
        counter_id: Set(counter.id),
        created_at: Set(chrono::Utc::now().into()),
        ..Default::default()
    }
    .insert(&txn)
    .await?;
    audit::record(&txn, ctx, "series", m.id, "create", None, audit::snapshot(&m)).await?;
    let out = dto(&txn, ctx, m).await?;
    txn.commit().await?;
    Ok(out)
}

pub async fn update(ctx: &Ctx, id: i64, input: SeriesInput) -> AppResult<SeriesDto> {
    let before = find(&ctx.db, ctx, id).await?;
    let counter_id = input.counter_id.unwrap_or(before.counter_id);
    let counter = counters::find(&ctx.db, ctx, counter_id).await?;
    numbering::validate_pattern(&input.pattern, (&counter).into())?;
    let mut am: number_series::ActiveModel = before.clone().into();
    am.code = Set(trimmed(&input.code, "code")?);
    am.name = Set(trimmed(&input.name, "name")?);
    am.pattern = Set(input.pattern);
    am.counter_id = Set(counter_id);
    let m = am.update(&ctx.db).await?;
    audit::record(
        &ctx.db,
        ctx,
        "series",
        id,
        "update",
        audit::snapshot(&before),
        audit::snapshot(&m),
    )
    .await?;
    dto(&ctx.db, ctx, m).await
}

pub async fn delete(ctx: &Ctx, id: i64) -> AppResult<()> {
    let m = find(&ctx.db, ctx, id).await?;
    let used = device_type::Entity::find()
        .filter(device_type::Column::SeriesId.eq(id))
        .count(&ctx.db)
        .await?;
    if used > 0 {
        return Err(AppError::Conflict("řadu používá typ zařízení".into()));
    }
    let used = crate::entity::device::Entity::find()
        .filter(crate::entity::device::Column::SeriesId.eq(id))
        .count(&ctx.db)
        .await?;
    if used > 0 {
        return Err(AppError::Conflict("z řady již byla přidělena čísla zařízením".into()));
    }
    number_series::Entity::delete_by_id(id).exec(&ctx.db).await?;
    audit::record(&ctx.db, ctx, "series", id, "delete", audit::snapshot(&m), None).await?;
    Ok(())
}

pub async fn preview(ctx: &Ctx, id: i64, customer_id: Option<i64>) -> AppResult<String> {
    let s = find(&ctx.db, ctx, id).await?;
    let customer = match customer_id {
        Some(c) => Some(super::customers::find(&ctx.db, ctx, c).await?),
        None => None,
    };
    numbering::preview(&ctx.db, &s, customer.as_ref()).await
}
