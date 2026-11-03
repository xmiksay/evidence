use std::collections::HashMap;
use uuid::Uuid;

use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder, QuerySelect, Set, Statement, TransactionTrait,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::customers::{self, CustomerRef};
use super::tags::{self, TagRef};
use super::{Ctx, attachments, audit, device_types};
use crate::entity::{counter, device, device_type};
use crate::error::{AppError, AppResult};
use crate::{numbering, params};

/// Upper bound for tree walks and graphs, keeps a broken or huge tree from exploding.
const MAX_TREE: usize = 2000;

#[derive(Clone, Serialize)]
pub struct TypeRef {
    pub id: Uuid,
    pub code: String,
    pub name: String,
}

#[derive(Clone, Serialize)]
pub struct DeviceRef {
    pub id: Uuid,
    pub number: String,
    pub description: String,
    pub device_type: TypeRef,
}

#[derive(Clone, Serialize)]
pub struct DeviceDto {
    pub id: Uuid,
    pub number: String,
    pub device_type: TypeRef,
    pub parent: Option<DeviceRef>,
    pub description: String,
    pub params: Value,
    pub customer: Option<CustomerRef>,
    pub tags: Vec<TagRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ancestors: Option<Vec<DeviceRef>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<DeviceRef>>,
    pub created_at: String,
    pub updated_at: String,
    pub created_by: String,
    pub updated_by: String,
}

#[derive(Deserialize)]
pub struct CreateInput {
    pub device_type_id: Uuid,
    pub parent_id: Option<Uuid>,
    /// Missing = the parent's customer, `null` = no customer.
    #[serde(default, deserialize_with = "present")]
    pub customer_id: Option<Option<Uuid>>,
    #[serde(default)]
    pub tag_ids: Vec<Uuid>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub params: Value,
}

/// Distinguishes a missing field (`None`) from an explicit `null` (`Some(None)`).
fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Deserialize)]
pub struct UpdateInput {
    /// Missing = keep the current number; otherwise overrides it (must stay unique).
    #[serde(default)]
    pub number: Option<String>,
    pub parent_id: Option<Uuid>,
    pub customer_id: Option<Uuid>,
    /// Missing = keep the current tags.
    pub tag_ids: Option<Vec<Uuid>>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Default, Deserialize)]
pub struct ListQuery {
    pub q: Option<String>,
    pub type_id: Option<Uuid>,
    pub parent_id: Option<Uuid>,
    pub customer_id: Option<Uuid>,
    pub tag_id: Option<Uuid>,
    pub root: Option<bool>,
    pub page: Option<u64>,
    pub per_page: Option<u64>,
}

#[derive(Serialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: u64,
}

/// Caches type lookups while building DTOs.
struct Types(HashMap<Uuid, TypeRef>);

impl Types {
    async fn load<C: ConnectionTrait>(db: &C, ctx: &Ctx) -> AppResult<Self> {
        let rows = device_type::Entity::find()
            .filter(device_type::Column::NamespaceId.eq(ctx.ns_id()))
            .all(db)
            .await?;
        Ok(Self(
            rows.into_iter()
                .map(|t| {
                    (
                        t.id,
                        TypeRef {
                            id: t.id,
                            code: t.code,
                            name: t.name,
                        },
                    )
                })
                .collect(),
        ))
    }

    fn get(&self, id: Uuid) -> TypeRef {
        self.0.get(&id).cloned().unwrap_or(TypeRef {
            id,
            code: "?".into(),
            name: "?".into(),
        })
    }

    fn reference(&self, d: &device::Model) -> DeviceRef {
        DeviceRef {
            id: d.id,
            number: d.number.clone(),
            description: d.description.clone(),
            device_type: self.get(d.device_type_id),
        }
    }
}

/// Case-insensitive substring match on number or description.
fn text_search(text: &str) -> Condition {
    use sea_orm::sea_query::extension::postgres::PgExpr;
    let pat = format!(
        "%{}%",
        text.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
    );
    Condition::any()
        .add(Expr::col(device::Column::Number).ilike(pat.clone()))
        .add(Expr::col(device::Column::Description).ilike(pat))
}

pub async fn find<C: ConnectionTrait>(db: &C, ctx: &Ctx, id: Uuid) -> AppResult<device::Model> {
    device::Entity::find_by_id(id)
        .filter(device::Column::NamespaceId.eq(ctx.ns_id()))
        .one(db)
        .await?
        .ok_or_else(|| AppError::not_found("zařízení"))
}

/// Customers and tags of a batch of devices.
struct Extras {
    customers: HashMap<Uuid, CustomerRef>,
    tags: HashMap<Uuid, Vec<TagRef>>,
}

impl Extras {
    async fn load<C: ConnectionTrait>(db: &C, devices: &[device::Model]) -> AppResult<Self> {
        let ids: Vec<Uuid> = devices.iter().map(|d| d.id).collect();
        Ok(Self {
            customers: customers::refs(db, devices.iter().filter_map(|d| d.customer_id)).await?,
            tags: tags::of_devices(db, &ids).await?,
        })
    }
}

async fn dto<C: ConnectionTrait>(
    db: &C,
    ctx: &Ctx,
    types: &Types,
    extras: &Extras,
    d: device::Model,
    detail: bool,
) -> AppResult<DeviceDto> {
    let parent = match d.parent_id {
        Some(p) => Some(types.reference(&find(db, ctx, p).await?)),
        None => None,
    };
    let (ancestors, children) = if detail {
        let anc = ancestors(db, ctx, d.id)
            .await?
            .iter()
            .map(|a| types.reference(a))
            .collect();
        let ch = device::Entity::find()
            .filter(device::Column::ParentId.eq(d.id))
            .order_by_asc(device::Column::Number)
            .all(db)
            .await?
            .iter()
            .map(|c| types.reference(c))
            .collect();
        (Some(anc), Some(ch))
    } else {
        (None, None)
    };
    Ok(DeviceDto {
        id: d.id,
        number: d.number,
        device_type: types.get(d.device_type_id),
        parent,
        description: d.description,
        params: d.params,
        customer: d.customer_id.and_then(|c| extras.customers.get(&c).cloned()),
        tags: extras.tags.get(&d.id).cloned().unwrap_or_default(),
        ancestors,
        children,
        created_at: d.created_at.to_rfc3339(),
        updated_at: d.updated_at.to_rfc3339(),
        created_by: d.created_by,
        updated_by: d.updated_by,
    })
}

/// Ancestors of a device, root first.
pub async fn ancestors<C: ConnectionTrait>(db: &C, ctx: &Ctx, id: Uuid) -> AppResult<Vec<device::Model>> {
    let ids = query_ids(
        db,
        "WITH RECURSIVE up(id, parent_id, depth) AS (
             SELECT id, parent_id, 0 FROM devices WHERE id = $1 AND namespace_id = $2
             UNION ALL
             SELECT d.id, d.parent_id, up.depth + 1 FROM devices d JOIN up ON d.id = up.parent_id
             WHERE up.depth < $3
         ) SELECT id FROM up WHERE id <> $1 ORDER BY depth DESC",
        id,
        ctx.ns_id(),
    )
    .await?;
    load_ordered(db, &ids).await
}

/// All descendants (not including the device itself).
pub async fn descendant_ids<C: ConnectionTrait>(db: &C, ctx: &Ctx, id: Uuid) -> AppResult<Vec<Uuid>> {
    query_ids(
        db,
        "WITH RECURSIVE down(id, depth) AS (
             SELECT id, 0 FROM devices WHERE id = $1 AND namespace_id = $2
             UNION ALL
             SELECT d.id, down.depth + 1 FROM devices d JOIN down ON d.parent_id = down.id
             WHERE down.depth < $3
         ) SELECT id FROM down WHERE id <> $1",
        id,
        ctx.ns_id(),
    )
    .await
}

async fn query_ids<C: ConnectionTrait>(db: &C, sql: &str, id: Uuid, ns: Uuid) -> AppResult<Vec<Uuid>> {
    let rows = db
        .query_all_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            sql,
            [id.into(), ns.into(), (MAX_TREE as i64).into()],
        ))
        .await?;
    rows.iter()
        .map(|r| r.try_get::<Uuid>("", "id").map_err(Into::into))
        .collect()
}

async fn load_ordered<C: ConnectionTrait>(db: &C, ids: &[Uuid]) -> AppResult<Vec<device::Model>> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let mut by_id: HashMap<Uuid, device::Model> = device::Entity::find()
        .filter(device::Column::Id.is_in(ids.iter().copied()))
        .all(db)
        .await?
        .into_iter()
        .map(|d| (d.id, d))
        .collect();
    Ok(ids.iter().filter_map(|id| by_id.remove(id)).collect())
}

/// Devices of the namespace matching the list filters (pagination fields are ignored).
fn filtered(ctx: &Ctx, q: &ListQuery) -> sea_orm::Select<device::Entity> {
    let mut query = device::Entity::find().filter(device::Column::NamespaceId.eq(ctx.ns_id()));
    if let Some(text) = q.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        query = query.filter(text_search(text));
    }
    if let Some(t) = q.type_id {
        query = query.filter(device::Column::DeviceTypeId.eq(t));
    }
    if let Some(p) = q.parent_id {
        query = query.filter(device::Column::ParentId.eq(p));
    }
    if let Some(c) = q.customer_id {
        query = query.filter(device::Column::CustomerId.eq(c));
    }
    if let Some(t) = q.tag_id {
        query = query.filter(
            device::Column::Id.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(crate::entity::device_tag::Column::DeviceId)
                    .from(crate::entity::device_tag::Entity)
                    .and_where(crate::entity::device_tag::Column::TagId.eq(t))
                    .to_owned(),
            ),
        );
    }
    if q.root == Some(true) {
        query = query.filter(device::Column::ParentId.is_null());
    }
    query
}

pub async fn list(ctx: &Ctx, q: ListQuery) -> AppResult<Page<DeviceDto>> {
    let query = filtered(ctx, &q);
    let per_page = q.per_page.unwrap_or(50).clamp(1, 500);
    let page = q.page.unwrap_or(1).max(1);
    let paginator = query.order_by_asc(device::Column::Number).paginate(&ctx.db, per_page);
    let total = paginator.num_items().await?;
    let rows = paginator.fetch_page(page - 1).await?;
    let types = Types::load(&ctx.db, ctx).await?;
    let extras = Extras::load(&ctx.db, &rows).await?;
    let mut items = Vec::with_capacity(rows.len());
    for d in rows {
        items.push(dto(&ctx.db, ctx, &types, &extras, d, false).await?);
    }
    Ok(Page { items, total })
}

/// All devices matching the list filters (for exports), at most `limit`.
pub async fn list_all(ctx: &Ctx, q: &ListQuery, limit: u64) -> AppResult<Vec<DeviceDto>> {
    let rows = filtered(ctx, q)
        .order_by_asc(device::Column::Number)
        .limit(limit)
        .all(&ctx.db)
        .await?;
    let types = Types::load(&ctx.db, ctx).await?;
    let extras = Extras::load(&ctx.db, &rows).await?;
    let mut items = Vec::with_capacity(rows.len());
    for d in rows {
        items.push(dto(&ctx.db, ctx, &types, &extras, d, false).await?);
    }
    Ok(items)
}

pub async fn get(ctx: &Ctx, id: Uuid) -> AppResult<DeviceDto> {
    let d = find(&ctx.db, ctx, id).await?;
    let types = Types::load(&ctx.db, ctx).await?;
    let extras = Extras::load(&ctx.db, std::slice::from_ref(&d)).await?;
    dto(&ctx.db, ctx, &types, &extras, d, true).await
}

/// Checks that `parent_id` may be the parent of a device of `type_id` (and of `device_id`
/// when it already exists – no cycles).
async fn check_parent<C: ConnectionTrait>(
    db: &C,
    ctx: &Ctx,
    type_id: Uuid,
    device_id: Option<Uuid>,
    parent_id: Uuid,
) -> AppResult<()> {
    let parent = find(db, ctx, parent_id)
        .await
        .map_err(|_| AppError::field("parent_id", "nadřazené zařízení neexistuje"))?;
    let allowed = device_types::allowed_parents(db, type_id).await?;
    if !allowed.contains(&parent.device_type_id) {
        return Err(AppError::field(
            "parent_id",
            "typ nadřazeného zařízení není pro tento typ povolen",
        ));
    }
    if let Some(id) = device_id
        && (id == parent_id || descendant_ids(db, ctx, id).await?.contains(&parent_id))
    {
        return Err(AppError::field(
            "parent_id",
            "zařízení nemůže být podřízené samo sobě (cyklus)",
        ));
    }
    Ok(())
}

pub async fn create(ctx: &Ctx, input: CreateInput) -> AppResult<DeviceDto> {
    let txn = ctx.db.begin().await?;
    let dtype = device_types::find(&txn, ctx, input.device_type_id)
        .await
        .map_err(|_| AppError::field("device_type_id", "typ zařízení neexistuje"))?;
    let values = params::validate_values(&params::parse_schema(&dtype.params)?, &input.params)?;
    let parent = match input.parent_id {
        Some(p) => {
            check_parent(&txn, ctx, dtype.id, None, p).await?;
            Some(find(&txn, ctx, p).await?)
        }
        None => None,
    };
    let customer_id = match input.customer_id {
        Some(c) => c,
        None => parent.as_ref().and_then(|p| p.customer_id),
    };
    let customer = match customer_id {
        Some(c) => Some(
            customers::find(&txn, ctx, c)
                .await
                .map_err(|_| AppError::field("customer_id", "zákazník neexistuje"))?,
        ),
        None => None,
    };
    let counter = counter::Entity::find_by_id(dtype.counter_id)
        .one(&txn)
        .await?
        .ok_or_else(|| AppError::not_found("počítadlo"))?;
    let number = numbering::allocate(&txn, &counter, &dtype.number_pattern, customer.as_ref()).await?;
    let now = chrono::Utc::now();
    let m = device::ActiveModel {
        namespace_id: Set(ctx.ns_id()),
        number: Set(number.clone()),
        device_type_id: Set(dtype.id),
        parent_id: Set(input.parent_id),
        customer_id: Set(customer_id),
        description: Set(input.description.trim().to_string()),
        params: Set(values),
        created_at: Set(now.into()),
        updated_at: Set(now.into()),
        created_by: Set(ctx.actor.clone()),
        updated_by: Set(ctx.actor.clone()),
        ..Default::default()
    }
    .insert(&txn)
    .await
    .map_err(|e| match e.sql_err() {
        Some(sea_orm::SqlErr::UniqueConstraintViolation(_)) => AppError::Conflict(format!(
            "číslo {number} již existuje – zkontrolujte vzor a počítadlo typu"
        )),
        _ => e.into(),
    })?;
    tags::set_for_device(&txn, ctx, m.id, &input.tag_ids).await?;
    audit::record(&txn, ctx, "device", m.id, "create", None, snapshot(&txn, &m).await?).await?;
    txn.commit().await?;
    get(ctx, m.id).await
}

pub async fn update(ctx: &Ctx, id: Uuid, input: UpdateInput) -> AppResult<DeviceDto> {
    let txn = ctx.db.begin().await?;
    let before = find(&txn, ctx, id).await?;
    let dtype = device_types::find(&txn, ctx, before.device_type_id).await?;
    let values = params::validate_values(&params::parse_schema(&dtype.params)?, &input.params)?;
    // keep an existing parent even if the type rules changed meanwhile; validate only changes
    if let Some(p) = input.parent_id
        && Some(p) != before.parent_id
    {
        check_parent(&txn, ctx, dtype.id, Some(id), p).await?;
    }
    if input.customer_id != before.customer_id {
        if let Some(c) = input.customer_id {
            customers::find(&txn, ctx, c)
                .await
                .map_err(|_| AppError::field("customer_id", "zákazník neexistuje"))?;
        }
        if numbered_by_customer(&txn, &dtype).await? {
            return Err(AppError::field(
                "customer_id",
                "zákazník je součástí čísla zařízení (typ čísluje podle zákazníka), nelze ho změnit",
            ));
        }
    }
    let number = match input.number.as_deref().map(str::trim) {
        None => before.number.clone(),
        Some("") => return Err(AppError::field("number", "číslo nesmí být prázdné")),
        Some(n) if n == before.number => before.number.clone(),
        Some(n) => {
            let taken = device::Entity::find()
                .filter(device::Column::NamespaceId.eq(ctx.ns_id()))
                .filter(device::Column::Number.eq(n))
                .count(&txn)
                .await?;
            if taken > 0 {
                return Err(AppError::field("number", format!("číslo {n} již má jiné zařízení")));
            }
            n.to_string()
        }
    };
    let before_snap = snapshot(&txn, &before).await?;
    let mut am: device::ActiveModel = before.clone().into();
    am.number = Set(number.clone());
    am.parent_id = Set(input.parent_id);
    am.customer_id = Set(input.customer_id);
    am.description = Set(input.description.trim().to_string());
    am.params = Set(values);
    am.updated_at = Set(chrono::Utc::now().into());
    am.updated_by = Set(ctx.actor.clone());
    let m = am.update(&txn).await.map_err(|e| match e.sql_err() {
        Some(sea_orm::SqlErr::UniqueConstraintViolation(_)) => {
            AppError::field("number", format!("číslo {number} již má jiné zařízení"))
        }
        _ => e.into(),
    })?;
    if let Some(t) = &input.tag_ids {
        tags::set_for_device(&txn, ctx, id, t).await?;
    }
    audit::record(
        &txn,
        ctx,
        "device",
        id,
        "update",
        before_snap,
        snapshot(&txn, &m).await?,
    )
    .await?;
    txn.commit().await?;
    get(ctx, id).await
}

pub async fn delete(ctx: &Ctx, id: Uuid) -> AppResult<()> {
    let txn = ctx.db.begin().await?;
    let m = find(&txn, ctx, id).await?;
    let children = device::Entity::find()
        .filter(device::Column::ParentId.eq(id))
        .count(&txn)
        .await?;
    if children > 0 {
        return Err(AppError::Conflict(format!(
            "zařízení má {children} podřízených zařízení"
        )));
    }
    let snap = snapshot(&txn, &m).await?;
    let files = attachments::delete_rows(&txn, ctx, attachments::Scope::Device(id)).await?;
    // comments go with the device (ON DELETE CASCADE)
    device::Entity::delete_by_id(id).exec(&txn).await?;
    audit::record(&txn, ctx, "device", id, "delete", snap, None).await?;
    txn.commit().await?;
    attachments::purge(ctx, &files).await;
    Ok(())
}

/// Audit snapshot: the row plus its tag ids.
async fn snapshot<C: ConnectionTrait>(db: &C, d: &device::Model) -> AppResult<Option<Value>> {
    let mut v = audit::snapshot(d);
    let mut tag_ids: Vec<Uuid> = tags::of_devices(db, &[d.id])
        .await?
        .remove(&d.id)
        .unwrap_or_default()
        .iter()
        .map(|t| t.id)
        .collect();
    tag_ids.sort_unstable();
    if let Some(Value::Object(o)) = v.as_mut() {
        o.insert("tag_ids".into(), serde_json::json!(tag_ids));
    }
    Ok(v)
}

/// Whether the customer is part of numbers of the type.
async fn numbered_by_customer<C: ConnectionTrait>(db: &C, t: &device_type::Model) -> AppResult<bool> {
    let Some(c) = counter::Entity::find_by_id(t.counter_id).one(db).await? else {
        return Ok(false);
    };
    Ok(numbering::requires_customer(&t.number_pattern, (&c).into()))
}

/// Devices that may become the parent of a device of `type_id` (optionally an existing device,
/// whose subtree is excluded).
pub async fn parent_candidates(
    ctx: &Ctx,
    type_id: Uuid,
    device_id: Option<Uuid>,
    q: Option<&str>,
) -> AppResult<Vec<DeviceRef>> {
    device_types::find(&ctx.db, ctx, type_id).await?;
    let allowed = device_types::allowed_parents(&ctx.db, type_id).await?;
    if allowed.is_empty() {
        return Ok(vec![]);
    }
    let mut query = device::Entity::find()
        .filter(device::Column::NamespaceId.eq(ctx.ns_id()))
        .filter(device::Column::DeviceTypeId.is_in(allowed));
    if let Some(id) = device_id {
        let mut excluded = descendant_ids(&ctx.db, ctx, id).await?;
        excluded.push(id);
        query = query.filter(device::Column::Id.is_not_in(excluded));
    }
    if let Some(text) = q.map(str::trim).filter(|s| !s.is_empty()) {
        query = query.filter(text_search(text));
    }
    let rows = query
        .order_by_asc(device::Column::Number)
        .limit(100)
        .all(&ctx.db)
        .await?;
    let types = Types::load(&ctx.db, ctx).await?;
    Ok(rows.iter().map(|d| types.reference(d)).collect())
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GraphScope {
    /// Ancestors of the device + its whole subtree.
    #[default]
    Subtree,
    /// The whole tree from the root of the device.
    Tree,
}

/// Mermaid flowchart source of the device's tree, the device itself highlighted.
pub async fn graph_mermaid(ctx: &Ctx, id: Uuid, scope: GraphScope) -> AppResult<String> {
    let db = &ctx.db;
    let anc = ancestors(db, ctx, id).await?;
    let me = find(db, ctx, id).await?;
    let top = match scope {
        GraphScope::Subtree => me.id,
        GraphScope::Tree => anc.first().map_or(me.id, |r| r.id),
    };
    let mut nodes = if scope == GraphScope::Tree { vec![] } else { anc };
    nodes.push(find(db, ctx, top).await?);
    nodes.extend(load_ordered(db, &descendant_ids(db, ctx, top).await?).await?);
    nodes.sort_by_key(|n| n.id);
    nodes.dedup_by_key(|n| n.id);
    let types = Types::load(db, ctx).await?;
    Ok(mermaid_tree(&nodes, &types, me.id))
}

fn mermaid_label(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '"' => "#quot;".to_string(),
            '\n' | '\r' => " ".to_string(),
            c => c.to_string(),
        })
        .collect()
}

fn mermaid_tree(nodes: &[device::Model], types: &Types, current: Uuid) -> String {
    let ids: std::collections::HashSet<Uuid> = nodes.iter().map(|n| n.id).collect();
    let mut out = String::from("flowchart TD\n");
    for n in nodes {
        let t = types.get(n.device_type_id);
        let mut label = format!("{}<br/>{}", mermaid_label(&n.number), mermaid_label(&t.code));
        if !n.description.is_empty() {
            let short: String = n.description.chars().take(40).collect();
            label.push_str(&format!("<br/>{}", mermaid_label(&short)));
        }
        out.push_str(&format!("    d{}[\"{}\"]\n", n.id.simple(), label));
    }
    for n in nodes {
        if let Some(p) = n.parent_id.filter(|p| ids.contains(p)) {
            out.push_str(&format!("    d{} --> d{}\n", p.simple(), n.id.simple()));
        }
    }
    out.push_str("    classDef current fill:#ffe08a,stroke:#b8860b,stroke-width:2px\n");
    out.push_str(&format!("    class d{} current\n", current.simple()));
    out
}

pub async fn find_by_number(ctx: &Ctx, number: &str) -> AppResult<device::Model> {
    device::Entity::find()
        .filter(device::Column::NamespaceId.eq(ctx.ns_id()))
        .filter(device::Column::Number.eq(number))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("zařízení {number} nenalezeno")))
}
