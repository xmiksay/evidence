use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, Set,
    TransactionTrait,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::counters::{self, CounterInput};
use super::{Ctx, audit, templates, trimmed};
use crate::entity::{counter, device, device_type, device_type_parent, device_type_template};
use crate::error::{AppError, AppResult};
use crate::numbering;
use crate::params::{self, ParamDef};

#[derive(Serialize)]
pub struct CounterRef {
    pub id: Uuid,
    pub name: String,
    pub reset_yearly: bool,
    pub reset_per_customer: bool,
}

#[derive(Serialize)]
pub struct DeviceTypeDto {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub description: String,
    /// Pattern of device numbers, e.g. `A{YYYY}{seq:03}`.
    pub number_pattern: String,
    pub counter_id: Uuid,
    pub counter: CounterRef,
    /// Devices of this type need a customer (numbered by customer).
    pub requires_customer: bool,
    pub params: Vec<ParamDef>,
    pub allowed_parent_type_ids: Vec<Uuid>,
    pub template_ids: Vec<Uuid>,
    pub default_template_id: Option<Uuid>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Deserialize)]
pub struct DeviceTypeInput {
    pub code: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub number_pattern: String,
    /// Counter the numbers come from; missing = a new counter named after the type.
    pub counter_id: Option<Uuid>,
    /// Resets of the new counter created when `counter_id` is missing.
    #[serde(default)]
    pub counter_reset_yearly: bool,
    #[serde(default)]
    pub counter_reset_per_customer: bool,
    #[serde(default)]
    pub params: Value,
    #[serde(default)]
    pub allowed_parent_type_ids: Vec<Uuid>,
    #[serde(default)]
    pub template_ids: Vec<Uuid>,
    pub default_template_id: Option<Uuid>,
}

pub async fn find<C: ConnectionTrait>(db: &C, ctx: &Ctx, id: Uuid) -> AppResult<device_type::Model> {
    device_type::Entity::find_by_id(id)
        .filter(device_type::Column::NamespaceId.eq(ctx.ns_id()))
        .one(db)
        .await?
        .ok_or_else(|| AppError::not_found("typ zařízení"))
}

pub async fn allowed_parents<C: ConnectionTrait>(db: &C, type_id: Uuid) -> AppResult<Vec<Uuid>> {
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
    let c = counter::Entity::find_by_id(t.counter_id)
        .one(db)
        .await?
        .ok_or_else(|| AppError::not_found("počítadlo"))?;
    Ok(DeviceTypeDto {
        requires_customer: numbering::requires_customer(&t.number_pattern, (&c).into()),
        counter: CounterRef {
            id: c.id,
            name: c.name,
            reset_yearly: c.reset_yearly,
            reset_per_customer: c.reset_per_customer,
        },
        allowed_parent_type_ids: allowed_parents(db, t.id).await?,
        template_ids: tpls.iter().map(|x| x.template_id).collect(),
        default_template_id: tpls.iter().find(|x| x.is_default).map(|x| x.template_id),
        params: params::parse_schema(&t.params)?,
        id: t.id,
        code: t.code,
        name: t.name,
        description: t.description,
        number_pattern: t.number_pattern,
        counter_id: t.counter_id,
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

pub async fn get(ctx: &Ctx, id: Uuid) -> AppResult<DeviceTypeDto> {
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

async fn write_links<C: ConnectionTrait>(db: &C, ctx: &Ctx, type_id: Uuid, input: &DeviceTypeInput) -> AppResult<()> {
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

/// The counter of the type (an existing one or a new one named after the type) with the
/// pattern validated against it.
async fn numbering_of<C: ConnectionTrait>(
    db: &C,
    ctx: &Ctx,
    type_id: Option<Uuid>,
    code: &str,
    input: &DeviceTypeInput,
) -> AppResult<(counter::Model, String)> {
    let pattern = trimmed(&input.number_pattern, "number_pattern")?;
    let counter = match input.counter_id {
        Some(id) => counters::find(db, ctx, id)
            .await
            .map_err(|_| AppError::field("counter_id", "počítadlo neexistuje"))?,
        None => {
            let new = CounterInput {
                name: free_counter_name(db, ctx, code).await?,
                reset_yearly: input.counter_reset_yearly,
                reset_per_customer: input.counter_reset_per_customer,
            };
            numbering::validate_pattern(&pattern, new.reset()).map_err(rename_pattern_field)?;
            counters::insert(db, ctx, new).await?
        }
    };
    numbering::validate_pattern(&pattern, (&counter).into()).map_err(rename_pattern_field)?;
    // two counters behind one pattern hand out the same numbers twice
    let mut clash = device_type::Entity::find()
        .filter(device_type::Column::NamespaceId.eq(ctx.ns_id()))
        .filter(device_type::Column::NumberPattern.eq(pattern.as_str()))
        .filter(device_type::Column::CounterId.ne(counter.id));
    if let Some(id) = type_id {
        clash = clash.filter(device_type::Column::Id.ne(id));
    }
    if let Some(o) = clash.one(db).await? {
        return Err(AppError::field(
            "number_pattern",
            format!(
                "typ {} má stejný vzor s jiným počítadlem, čísla by se opakovala – použijte jeho počítadlo nebo jiný vzor",
                o.code
            ),
        ));
    }
    Ok((counter, pattern))
}

fn rename_pattern_field(e: AppError) -> AppError {
    match e {
        AppError::Validation { fields, .. } => {
            AppError::field("number_pattern", fields.into_values().next().unwrap_or_default())
        }
        e => e,
    }
}

/// `code`, or `code-2`, `code-3`… when a counter of that name exists.
async fn free_counter_name<C: ConnectionTrait>(db: &C, ctx: &Ctx, code: &str) -> AppResult<String> {
    let taken: Vec<String> = counter::Entity::find()
        .filter(counter::Column::NamespaceId.eq(ctx.ns_id()))
        .all(db)
        .await?
        .into_iter()
        .map(|c| c.name)
        .collect();
    let mut name = code.to_string();
    let mut n = 1;
    while taken.contains(&name) {
        n += 1;
        name = format!("{code}-{n}");
    }
    Ok(name)
}

pub async fn create(ctx: &Ctx, input: DeviceTypeInput) -> AppResult<DeviceTypeDto> {
    let txn = ctx.db.begin().await?;
    let code = trimmed(&input.code, "code")?;
    let (counter, pattern) = numbering_of(&txn, ctx, None, &code, &input).await?;
    let now = chrono::Utc::now();
    let m = device_type::ActiveModel {
        namespace_id: Set(ctx.ns_id()),
        code: Set(code),
        name: Set(trimmed(&input.name, "name")?),
        description: Set(input.description.clone()),
        counter_id: Set(counter.id),
        number_pattern: Set(pattern),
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

pub async fn update(ctx: &Ctx, id: Uuid, input: DeviceTypeInput) -> AppResult<DeviceTypeDto> {
    let txn = ctx.db.begin().await?;
    let current = find(&txn, ctx, id).await?;
    let before = dto(&txn, current.clone()).await?;
    let code = trimmed(&input.code, "code")?;
    let (counter, pattern) = numbering_of(&txn, ctx, Some(id), &code, &input).await?;
    let mut am: device_type::ActiveModel = current.into();
    am.code = Set(code);
    am.name = Set(trimmed(&input.name, "name")?);
    am.description = Set(input.description.clone());
    am.counter_id = Set(counter.id);
    am.number_pattern = Set(pattern);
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

pub async fn delete(ctx: &Ctx, id: Uuid) -> AppResult<()> {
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

/// The number the next device of this type would get (does not consume it).
pub async fn next_number(ctx: &Ctx, id: Uuid, customer_id: Option<Uuid>) -> AppResult<String> {
    let t = find(&ctx.db, ctx, id).await?;
    counters::preview(ctx, t.counter_id, &t.number_pattern, customer_id).await
}
