use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, Set,
    TransactionTrait,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Ctx, audit, series, templates, trimmed};
use crate::entity::{device, device_type, device_type_parent, device_type_template};
use crate::error::{AppError, AppResult};
use crate::params::{self, ParamDef};

#[derive(Serialize)]
pub struct DeviceTypeDto {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub description: String,
    pub series_id: i64,
    /// Devices of this type need a customer (the series numbers by customer).
    pub requires_customer: bool,
    pub params: Vec<ParamDef>,
    pub allowed_parent_type_ids: Vec<i64>,
    pub template_ids: Vec<i64>,
    pub default_template_id: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Deserialize)]
pub struct DeviceTypeInput {
    pub code: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub series_id: i64,
    #[serde(default)]
    pub params: Value,
    #[serde(default)]
    pub allowed_parent_type_ids: Vec<i64>,
    #[serde(default)]
    pub template_ids: Vec<i64>,
    pub default_template_id: Option<i64>,
}

pub async fn find<C: ConnectionTrait>(db: &C, ctx: &Ctx, id: i64) -> AppResult<device_type::Model> {
    device_type::Entity::find_by_id(id)
        .filter(device_type::Column::NamespaceId.eq(ctx.ns_id()))
        .one(db)
        .await?
        .ok_or_else(|| AppError::not_found("typ zařízení"))
}

pub async fn allowed_parents<C: ConnectionTrait>(db: &C, type_id: i64) -> AppResult<Vec<i64>> {
    Ok(device_type_parent::Entity::find()
        .filter(device_type_parent::Column::DeviceTypeId.eq(type_id))
        .all(db)
        .await?
        .into_iter()
        .map(|p| p.parent_type_id)
        .collect())
}

pub async fn dto<C: ConnectionTrait>(db: &C, t: device_type::Model) -> AppResult<DeviceTypeDto> {
    let tpls = device_type_template::Entity::find()
        .filter(device_type_template::Column::DeviceTypeId.eq(t.id))
        .order_by_asc(device_type_template::Column::TemplateId)
        .all(db)
        .await?;
    let requires_customer = match crate::entity::number_series::Entity::find_by_id(t.series_id)
        .one(db)
        .await?
    {
        Some(s) => match crate::entity::counter::Entity::find_by_id(s.counter_id).one(db).await? {
            Some(c) => crate::numbering::requires_customer(&s.pattern, (&c).into()),
            None => false,
        },
        None => false,
    };
    Ok(DeviceTypeDto {
        requires_customer,
        allowed_parent_type_ids: allowed_parents(db, t.id).await?,
        template_ids: tpls.iter().map(|x| x.template_id).collect(),
        default_template_id: tpls.iter().find(|x| x.is_default).map(|x| x.template_id),
        params: params::parse_schema(&t.params)?,
        id: t.id,
        code: t.code,
        name: t.name,
        description: t.description,
        series_id: t.series_id,
        created_at: t.created_at.to_rfc3339(),
        updated_at: t.updated_at.to_rfc3339(),
    })
}

pub async fn list(ctx: &Ctx) -> AppResult<Vec<DeviceTypeDto>> {
    let rows = device_type::Entity::find()
        .filter(device_type::Column::NamespaceId.eq(ctx.ns_id()))
        .order_by_asc(device_type::Column::Code)
        .all(&ctx.db)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for t in rows {
        out.push(dto(&ctx.db, t).await?);
    }
    Ok(out)
}

pub async fn get(ctx: &Ctx, id: i64) -> AppResult<DeviceTypeDto> {
    dto(&ctx.db, find(&ctx.db, ctx, id).await?).await
}

/// Validated, normalized params schema as JSON.
fn schema(input: &Value) -> AppResult<Value> {
    let v = if input.is_null() {
        Value::Array(vec![])
    } else {
        input.clone()
    };
    let defs = params::parse_schema(&v)?;
    params::validate_schema(&defs)?;
    Ok(serde_json::to_value(defs).expect("serializable"))
}

async fn write_links<C: ConnectionTrait>(db: &C, ctx: &Ctx, type_id: i64, input: &DeviceTypeInput) -> AppResult<()> {
    device_type_parent::Entity::delete_many()
        .filter(device_type_parent::Column::DeviceTypeId.eq(type_id))
        .exec(db)
        .await?;
    let mut parents = input.allowed_parent_type_ids.clone();
    parents.sort_unstable();
    parents.dedup();
    for p in parents {
        // self-reference is fine (e.g. a rack inside a rack)
        if p != type_id {
            find(db, ctx, p)
                .await
                .map_err(|_| AppError::field("allowed_parent_type_ids", format!("typ {p} neexistuje")))?;
        }
        device_type_parent::ActiveModel {
            device_type_id: Set(type_id),
            parent_type_id: Set(p),
        }
        .insert(db)
        .await?;
    }

    device_type_template::Entity::delete_many()
        .filter(device_type_template::Column::DeviceTypeId.eq(type_id))
        .exec(db)
        .await?;
    let mut tpls = input.template_ids.clone();
    if let Some(d) = input.default_template_id
        && !tpls.contains(&d)
    {
        tpls.push(d);
    }
    tpls.sort_unstable();
    tpls.dedup();
    // without an explicit default the first template is the default
    let default = input.default_template_id.or(tpls.first().copied());
    for t in tpls {
        templates::find(db, ctx, t)
            .await
            .map_err(|_| AppError::field("template_ids", format!("šablona {t} neexistuje")))?;
        device_type_template::ActiveModel {
            device_type_id: Set(type_id),
            template_id: Set(t),
            is_default: Set(Some(t) == default),
        }
        .insert(db)
        .await?;
    }
    Ok(())
}

pub async fn create(ctx: &Ctx, input: DeviceTypeInput) -> AppResult<DeviceTypeDto> {
    let txn = ctx.db.begin().await?;
    series::find(&txn, ctx, input.series_id)
        .await
        .map_err(|_| AppError::field("series_id", "řada neexistuje"))?;
    let now = chrono::Utc::now();
    let m = device_type::ActiveModel {
        namespace_id: Set(ctx.ns_id()),
        code: Set(trimmed(&input.code, "code")?),
        name: Set(trimmed(&input.name, "name")?),
        description: Set(input.description.clone()),
        series_id: Set(input.series_id),
        params: Set(schema(&input.params)?),
        created_at: Set(now.into()),
        updated_at: Set(now.into()),
        ..Default::default()
    }
    .insert(&txn)
    .await?;
    write_links(&txn, ctx, m.id, &input).await?;
    let out = dto(&txn, m).await?;
    audit::record(&txn, ctx, "device_type", out.id, "create", None, audit::snapshot(&out)).await?;
    txn.commit().await?;
    Ok(out)
}

pub async fn update(ctx: &Ctx, id: i64, input: DeviceTypeInput) -> AppResult<DeviceTypeDto> {
    let txn = ctx.db.begin().await?;
    let current = find(&txn, ctx, id).await?;
    let before = dto(&txn, current.clone()).await?;
    series::find(&txn, ctx, input.series_id)
        .await
        .map_err(|_| AppError::field("series_id", "řada neexistuje"))?;
    let mut am: device_type::ActiveModel = current.into();
    am.code = Set(trimmed(&input.code, "code")?);
    am.name = Set(trimmed(&input.name, "name")?);
    am.description = Set(input.description.clone());
    am.series_id = Set(input.series_id);
    am.params = Set(schema(&input.params)?);
    am.updated_at = Set(chrono::Utc::now().into());
    let m = am.update(&txn).await?;
    write_links(&txn, ctx, id, &input).await?;
    let out = dto(&txn, m).await?;
    audit::record(
        &txn,
        ctx,
        "device_type",
        id,
        "update",
        audit::snapshot(&before),
        audit::snapshot(&out),
    )
    .await?;
    txn.commit().await?;
    Ok(out)
}

pub async fn delete(ctx: &Ctx, id: i64) -> AppResult<()> {
    let before = dto(&ctx.db, find(&ctx.db, ctx, id).await?).await?;
    let used = device::Entity::find()
        .filter(device::Column::DeviceTypeId.eq(id))
        .count(&ctx.db)
        .await?;
    if used > 0 {
        return Err(AppError::Conflict(format!("typ používá {used} zařízení")));
    }
    device_type::Entity::delete_by_id(id).exec(&ctx.db).await?;
    audit::record(
        &ctx.db,
        ctx,
        "device_type",
        id,
        "delete",
        audit::snapshot(&before),
        None,
    )
    .await?;
    Ok(())
}
