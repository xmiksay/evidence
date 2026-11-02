use sea_orm::{ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, Set};
use serde::{Deserialize, Serialize};

use super::{Ctx, audit, devices, trimmed};
use crate::entity::{device_type_template, label_template};
use crate::error::{AppError, AppResult};
use crate::labels::{self, LabelData, Rendered};

#[derive(Serialize)]
pub struct TemplateDto {
    pub id: i64,
    pub name: String,
    pub format: String,
    pub body: String,
    pub width_mm: Option<f64>,
    pub height_mm: Option<f64>,
    pub created_at: String,
    pub updated_at: String,
}

impl From<label_template::Model> for TemplateDto {
    fn from(m: label_template::Model) -> Self {
        Self {
            id: m.id,
            name: m.name,
            format: m.format,
            body: m.body,
            width_mm: m.width_mm,
            height_mm: m.height_mm,
            created_at: m.created_at.to_rfc3339(),
            updated_at: m.updated_at.to_rfc3339(),
        }
    }
}

#[derive(Deserialize)]
pub struct TemplateInput {
    pub name: String,
    pub format: String,
    pub body: String,
    pub width_mm: Option<f64>,
    pub height_mm: Option<f64>,
}

fn check(input: &TemplateInput) -> AppResult<()> {
    labels::check_format(&input.format)?;
    labels::compile_check(&input.body).map_err(|e| AppError::field("body", e))
}

pub async fn find<C: ConnectionTrait>(db: &C, ctx: &Ctx, id: i64) -> AppResult<label_template::Model> {
    label_template::Entity::find_by_id(id)
        .filter(label_template::Column::NamespaceId.eq(ctx.ns_id()))
        .one(db)
        .await?
        .ok_or_else(|| AppError::not_found("šablona"))
}

pub async fn list(ctx: &Ctx) -> AppResult<Vec<TemplateDto>> {
    Ok(label_template::Entity::find()
        .filter(label_template::Column::NamespaceId.eq(ctx.ns_id()))
        .order_by_asc(label_template::Column::Name)
        .all(&ctx.db)
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
}

pub async fn get(ctx: &Ctx, id: i64) -> AppResult<TemplateDto> {
    Ok(find(&ctx.db, ctx, id).await?.into())
}

pub async fn create(ctx: &Ctx, input: TemplateInput) -> AppResult<TemplateDto> {
    check(&input)?;
    let now = chrono::Utc::now();
    let m = label_template::ActiveModel {
        namespace_id: Set(ctx.ns_id()),
        name: Set(trimmed(&input.name, "name")?),
        format: Set(input.format),
        body: Set(input.body),
        width_mm: Set(input.width_mm),
        height_mm: Set(input.height_mm),
        created_at: Set(now.into()),
        updated_at: Set(now.into()),
        ..Default::default()
    }
    .insert(&ctx.db)
    .await?;
    audit::record(&ctx.db, ctx, "template", m.id, "create", None, audit::snapshot(&m)).await?;
    Ok(m.into())
}

pub async fn update(ctx: &Ctx, id: i64, input: TemplateInput) -> AppResult<TemplateDto> {
    check(&input)?;
    let before = find(&ctx.db, ctx, id).await?;
    let mut am: label_template::ActiveModel = before.clone().into();
    am.name = Set(trimmed(&input.name, "name")?);
    am.format = Set(input.format);
    am.body = Set(input.body);
    am.width_mm = Set(input.width_mm);
    am.height_mm = Set(input.height_mm);
    am.updated_at = Set(chrono::Utc::now().into());
    let m = am.update(&ctx.db).await?;
    audit::record(
        &ctx.db,
        ctx,
        "template",
        id,
        "update",
        audit::snapshot(&before),
        audit::snapshot(&m),
    )
    .await?;
    Ok(m.into())
}

pub async fn delete(ctx: &Ctx, id: i64) -> AppResult<()> {
    let m = find(&ctx.db, ctx, id).await?;
    label_template::Entity::delete_by_id(id).exec(&ctx.db).await?;
    audit::record(&ctx.db, ctx, "template", id, "delete", audit::snapshot(&m), None).await?;
    Ok(())
}

/// Picks the requested template or the default one of the device type.
pub async fn for_device(ctx: &Ctx, device_type_id: i64, template_id: Option<i64>) -> AppResult<label_template::Model> {
    if let Some(id) = template_id {
        return find(&ctx.db, ctx, id).await;
    }
    let links = device_type_template::Entity::find()
        .filter(device_type_template::Column::DeviceTypeId.eq(device_type_id))
        .order_by_desc(device_type_template::Column::IsDefault)
        .order_by_asc(device_type_template::Column::TemplateId)
        .all(&ctx.db)
        .await?;
    let link = links
        .first()
        .ok_or_else(|| AppError::NotFound("typ zařízení nemá přiřazenou šablonu štítku".into()))?;
    find(&ctx.db, ctx, link.template_id).await
}

pub async fn render_device(ctx: &Ctx, device_id: i64, template_id: Option<i64>) -> AppResult<Rendered> {
    let device = devices::get(ctx, device_id).await?;
    let tpl = for_device(ctx, device.device_type.id, template_id).await?;
    let graph = devices::graph_mermaid(ctx, device_id, devices::GraphScope::Subtree).await?;
    let customer = customer_of(ctx, &device).await?;
    let data = LabelData {
        ns: &ctx.ns,
        device: &device,
        customer: customer.as_ref(),
        graph: &graph,
    };
    labels::render(&tpl.format, &tpl.body, &data, tpl.width_mm, tpl.height_mm)
}

/// Renders an unsaved template with a device, or with sample data when no device is given (an
/// empty registry still gets a preview).
pub async fn preview(
    ctx: &Ctx,
    format: &str,
    body: &str,
    device_id: Option<i64>,
    width_mm: Option<f64>,
    height_mm: Option<f64>,
) -> AppResult<Rendered> {
    labels::check_format(format)?;
    let (device, graph) = match device_id {
        Some(id) => (
            devices::get(ctx, id).await?,
            devices::graph_mermaid(ctx, id, devices::GraphScope::Subtree).await?,
        ),
        None => sample_device(),
    };
    let customer = customer_of(ctx, &device).await?;
    let data = LabelData {
        ns: &ctx.ns,
        device: &device,
        customer: customer.as_ref(),
        graph: &graph,
    };
    labels::render(format, body, &data, width_mm, height_mm)
}

fn sample_device() -> (devices::DeviceDto, String) {
    let now = chrono::Utc::now().to_rfc3339();
    let number = format!("A{}-0001", chrono::Local::now().format("%Y"));
    let graph = format!("flowchart TD\n  d1[\"{number}<br/>TYP\"]");
    let device = devices::DeviceDto {
        id: 0,
        number,
        device_type: devices::TypeRef {
            id: 0,
            code: "TYP".into(),
            name: "Ukázkový typ".into(),
        },
        parent: None,
        description: "Ukázkové zařízení".into(),
        params: serde_json::json!({}),
        customer: None,
        tags: vec![],
        ancestors: Some(vec![]),
        children: Some(vec![]),
        created_at: now.clone(),
        updated_at: now,
        created_by: "ukázka".into(),
        updated_by: "ukázka".into(),
    };
    (device, graph)
}

async fn customer_of(ctx: &Ctx, device: &devices::DeviceDto) -> AppResult<Option<super::customers::CustomerDto>> {
    match &device.customer {
        Some(c) => Ok(Some(super::customers::get_model(ctx, c.id).await?)),
        None => Ok(None),
    }
}

/// Print sheet with labels of several devices (each with its type's default template unless
/// `template_id` is given).
pub async fn sheet(ctx: &Ctx, device_ids: &[i64], template_id: Option<i64>) -> AppResult<String> {
    let mut items = Vec::with_capacity(device_ids.len());
    for &id in device_ids {
        let r = render_device(ctx, id, template_id).await?;
        items.push(r);
    }
    Ok(labels::sheet(&items))
}
