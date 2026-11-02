use axum::extract::{Path, Query};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Ns, document};
use crate::error::AppResult;
use crate::labels;
use crate::service::{
    audit, counters, customers, device_types, devices, idps, namespaces, series, tags, templates, users,
};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/counters", get(counters_list).post(counters_create))
        .route(
            "/counters/{id}",
            get(counters_get).put(counters_update).delete(counters_delete),
        )
        .route("/customers", get(customers_list).post(customers_create))
        .route(
            "/customers/{id}",
            get(customers_get).put(customers_update).delete(customers_delete),
        )
        .route("/tags", get(tags_list).post(tags_create))
        .route("/tags/{id}", get(tags_get).put(tags_update).delete(tags_delete))
        .route("/series", get(series_list).post(series_create))
        .route("/series/{id}", get(series_get).put(series_update).delete(series_delete))
        .route("/series/{id}/preview", get(series_preview))
        .route("/templates", get(templates_list).post(templates_create))
        .route("/templates/preview", post(templates_preview))
        .route(
            "/templates/{id}",
            get(templates_get).put(templates_update).delete(templates_delete),
        )
        .route("/device-types", get(types_list).post(types_create))
        .route(
            "/device-types/{id}",
            get(types_get).put(types_update).delete(types_delete),
        )
        .route("/devices", get(devices_list).post(devices_create))
        .route("/devices/parent-candidates", get(devices_parent_candidates))
        .route(
            "/devices/{id}",
            get(devices_get).put(devices_update).delete(devices_delete),
        )
        .route("/devices/{id}/label", get(devices_label))
        .route("/devices/{id}/graph.svg", get(devices_graph_svg))
        .route("/devices/{id}/graph.mmd", get(devices_graph_mmd))
        .route("/devices/{id}/audit", get(devices_audit))
        .route("/labels", post(labels_sheet))
        .route("/audit", get(audit_list))
        .route("/settings", get(settings_get).put(settings_update))
        .route("/users", get(users_list).post(users_create))
        .route("/users/{id}", get(users_get).put(users_update).delete(users_delete))
        .route("/users/{id}/reset-mfa", post(users_reset_mfa))
        .route("/idps", get(idps_list).post(idps_create))
        .route("/idps/{id}", get(idps_get).put(idps_update).delete(idps_delete))
}

/// Path of an item: `/api/<collection>/{id}`.
#[derive(Deserialize)]
struct Item {
    id: i64,
}

// --- counters ---------------------------------------------------------------

async fn counters_list(ns: Ns) -> AppResult<Json<Vec<counters::CounterDto>>> {
    Ok(Json(counters::list(&ns.ctx).await?))
}
async fn counters_get(ns: Ns, Path(p): Path<Item>) -> AppResult<Json<counters::CounterDto>> {
    Ok(Json(counters::get(&ns.ctx, p.id).await?))
}
async fn counters_create(ns: Ns, Json(i): Json<counters::CounterInput>) -> AppResult<Json<counters::CounterDto>> {
    ns.admin()?;
    Ok(Json(counters::create(&ns.ctx, i).await?))
}
async fn counters_update(
    ns: Ns,
    Path(p): Path<Item>,
    Json(i): Json<counters::CounterInput>,
) -> AppResult<Json<counters::CounterDto>> {
    ns.admin()?;
    Ok(Json(counters::update(&ns.ctx, p.id, i).await?))
}
async fn counters_delete(ns: Ns, Path(p): Path<Item>) -> AppResult<StatusCode> {
    ns.admin()?;
    counters::delete(&ns.ctx, p.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// --- series -----------------------------------------------------------------

async fn series_list(ns: Ns) -> AppResult<Json<Vec<series::SeriesDto>>> {
    Ok(Json(series::list(&ns.ctx).await?))
}
async fn series_get(ns: Ns, Path(p): Path<Item>) -> AppResult<Json<series::SeriesDto>> {
    Ok(Json(series::get(&ns.ctx, p.id).await?))
}
async fn series_create(ns: Ns, Json(i): Json<series::SeriesInput>) -> AppResult<Json<series::SeriesDto>> {
    ns.admin()?;
    Ok(Json(series::create(&ns.ctx, i).await?))
}
async fn series_update(
    ns: Ns,
    Path(p): Path<Item>,
    Json(i): Json<series::SeriesInput>,
) -> AppResult<Json<series::SeriesDto>> {
    ns.admin()?;
    Ok(Json(series::update(&ns.ctx, p.id, i).await?))
}
async fn series_delete(ns: Ns, Path(p): Path<Item>) -> AppResult<StatusCode> {
    ns.admin()?;
    series::delete(&ns.ctx, p.id).await?;
    Ok(StatusCode::NO_CONTENT)
}
#[derive(Deserialize)]
struct PreviewQuery {
    customer_id: Option<i64>,
}

async fn series_preview(ns: Ns, Path(p): Path<Item>, Query(q): Query<PreviewQuery>) -> AppResult<Json<Value>> {
    Ok(Json(
        json!({ "next": series::preview(&ns.ctx, p.id, q.customer_id).await? }),
    ))
}

// --- customers & tags -------------------------------------------------------

async fn customers_list(ns: Ns, Query(q): Query<customers::ListQuery>) -> AppResult<Json<Vec<customers::CustomerDto>>> {
    Ok(Json(customers::list(&ns.ctx, q).await?))
}
async fn customers_get(ns: Ns, Path(p): Path<Item>) -> AppResult<Json<customers::CustomerDto>> {
    Ok(Json(customers::get(&ns.ctx, p.id).await?))
}
async fn customers_create(ns: Ns, Json(i): Json<customers::CustomerInput>) -> AppResult<Json<customers::CustomerDto>> {
    ns.editor()?;
    Ok(Json(customers::create(&ns.ctx, i).await?))
}
async fn customers_update(
    ns: Ns,
    Path(p): Path<Item>,
    Json(i): Json<customers::CustomerInput>,
) -> AppResult<Json<customers::CustomerDto>> {
    ns.editor()?;
    Ok(Json(customers::update(&ns.ctx, p.id, i).await?))
}
async fn customers_delete(ns: Ns, Path(p): Path<Item>) -> AppResult<StatusCode> {
    ns.editor()?;
    customers::delete(&ns.ctx, p.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn tags_list(ns: Ns) -> AppResult<Json<Vec<tags::TagDto>>> {
    Ok(Json(tags::list(&ns.ctx).await?))
}
async fn tags_get(ns: Ns, Path(p): Path<Item>) -> AppResult<Json<tags::TagDto>> {
    Ok(Json(tags::get(&ns.ctx, p.id).await?))
}
async fn tags_create(ns: Ns, Json(i): Json<tags::TagInput>) -> AppResult<Json<tags::TagDto>> {
    ns.editor()?;
    Ok(Json(tags::create(&ns.ctx, i).await?))
}
async fn tags_update(ns: Ns, Path(p): Path<Item>, Json(i): Json<tags::TagInput>) -> AppResult<Json<tags::TagDto>> {
    ns.editor()?;
    Ok(Json(tags::update(&ns.ctx, p.id, i).await?))
}
async fn tags_delete(ns: Ns, Path(p): Path<Item>) -> AppResult<StatusCode> {
    ns.editor()?;
    tags::delete(&ns.ctx, p.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// --- templates --------------------------------------------------------------

async fn templates_list(ns: Ns) -> AppResult<Json<Vec<templates::TemplateDto>>> {
    Ok(Json(templates::list(&ns.ctx).await?))
}
async fn templates_get(ns: Ns, Path(p): Path<Item>) -> AppResult<Json<templates::TemplateDto>> {
    Ok(Json(templates::get(&ns.ctx, p.id).await?))
}
async fn templates_create(ns: Ns, Json(i): Json<templates::TemplateInput>) -> AppResult<Json<templates::TemplateDto>> {
    ns.admin()?;
    Ok(Json(templates::create(&ns.ctx, i).await?))
}
async fn templates_update(
    ns: Ns,
    Path(p): Path<Item>,
    Json(i): Json<templates::TemplateInput>,
) -> AppResult<Json<templates::TemplateDto>> {
    ns.admin()?;
    Ok(Json(templates::update(&ns.ctx, p.id, i).await?))
}
async fn templates_delete(ns: Ns, Path(p): Path<Item>) -> AppResult<StatusCode> {
    ns.admin()?;
    templates::delete(&ns.ctx, p.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct PreviewInput {
    format: String,
    body: String,
    device_id: i64,
}

async fn templates_preview(ns: Ns, Json(i): Json<PreviewInput>) -> AppResult<Response> {
    let r = templates::preview(&ns.ctx, &i.format, &i.body, i.device_id).await?;
    Ok(document(r.content_type(), r.document()))
}

// --- device types -----------------------------------------------------------

async fn types_list(ns: Ns) -> AppResult<Json<Vec<device_types::DeviceTypeDto>>> {
    Ok(Json(device_types::list(&ns.ctx).await?))
}
async fn types_get(ns: Ns, Path(p): Path<Item>) -> AppResult<Json<device_types::DeviceTypeDto>> {
    Ok(Json(device_types::get(&ns.ctx, p.id).await?))
}
async fn types_create(
    ns: Ns,
    Json(i): Json<device_types::DeviceTypeInput>,
) -> AppResult<Json<device_types::DeviceTypeDto>> {
    ns.admin()?;
    Ok(Json(device_types::create(&ns.ctx, i).await?))
}
async fn types_update(
    ns: Ns,
    Path(p): Path<Item>,
    Json(i): Json<device_types::DeviceTypeInput>,
) -> AppResult<Json<device_types::DeviceTypeDto>> {
    ns.admin()?;
    Ok(Json(device_types::update(&ns.ctx, p.id, i).await?))
}
async fn types_delete(ns: Ns, Path(p): Path<Item>) -> AppResult<StatusCode> {
    ns.admin()?;
    device_types::delete(&ns.ctx, p.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// --- devices ----------------------------------------------------------------

async fn devices_list(
    ns: Ns,
    Query(q): Query<devices::ListQuery>,
) -> AppResult<Json<devices::Page<devices::DeviceDto>>> {
    Ok(Json(devices::list(&ns.ctx, q).await?))
}
async fn devices_get(ns: Ns, Path(p): Path<Item>) -> AppResult<Json<devices::DeviceDto>> {
    Ok(Json(devices::get(&ns.ctx, p.id).await?))
}
async fn devices_create(ns: Ns, Json(i): Json<devices::CreateInput>) -> AppResult<Json<devices::DeviceDto>> {
    ns.editor()?;
    Ok(Json(devices::create(&ns.ctx, i).await?))
}
async fn devices_update(
    ns: Ns,
    Path(p): Path<Item>,
    Json(i): Json<devices::UpdateInput>,
) -> AppResult<Json<devices::DeviceDto>> {
    ns.editor()?;
    Ok(Json(devices::update(&ns.ctx, p.id, i).await?))
}
async fn devices_delete(ns: Ns, Path(p): Path<Item>) -> AppResult<StatusCode> {
    ns.editor()?;
    devices::delete(&ns.ctx, p.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct CandidatesQuery {
    type_id: i64,
    device_id: Option<i64>,
    q: Option<String>,
}

async fn devices_parent_candidates(
    ns: Ns,
    Query(q): Query<CandidatesQuery>,
) -> AppResult<Json<Vec<devices::DeviceRef>>> {
    Ok(Json(
        devices::parent_candidates(&ns.ctx, q.type_id, q.device_id, q.q.as_deref()).await?,
    ))
}

#[derive(Deserialize)]
struct LabelQuery {
    template_id: Option<i64>,
}

async fn devices_label(ns: Ns, Path(p): Path<Item>, Query(q): Query<LabelQuery>) -> AppResult<Response> {
    let r = templates::render_device(&ns.ctx, p.id, q.template_id).await?;
    Ok(document(r.content_type(), r.document()))
}

#[derive(Deserialize)]
struct GraphQuery {
    #[serde(default)]
    scope: devices::GraphScope,
}

async fn devices_graph_svg(ns: Ns, Path(p): Path<Item>, Query(q): Query<GraphQuery>) -> AppResult<Response> {
    let src = devices::graph_mermaid(&ns.ctx, p.id, q.scope).await?;
    Ok(document("image/svg+xml", labels::mermaid_to_svg(&src)?))
}

async fn devices_graph_mmd(ns: Ns, Path(p): Path<Item>, Query(q): Query<GraphQuery>) -> AppResult<Response> {
    let src = devices::graph_mermaid(&ns.ctx, p.id, q.scope).await?;
    Ok(document("text/plain; charset=utf-8", src))
}

async fn devices_audit(ns: Ns, Path(p): Path<Item>) -> AppResult<Json<Vec<audit::AuditEntry>>> {
    devices::find(&ns.ctx.db, &ns.ctx, p.id).await?;
    Ok(Json(audit::list(&ns.ctx, Some("device"), Some(p.id), 200).await?))
}

#[derive(Deserialize)]
struct SheetInput {
    device_ids: Vec<i64>,
    template_id: Option<i64>,
}

async fn labels_sheet(ns: Ns, Json(i): Json<SheetInput>) -> AppResult<Response> {
    let html = templates::sheet(&ns.ctx, &i.device_ids, i.template_id).await?;
    Ok(document("text/html; charset=utf-8", html))
}

// --- audit & administration -------------------------------------------------

#[derive(Deserialize)]
struct AuditQuery {
    entity: Option<String>,
    entity_id: Option<i64>,
    limit: Option<u64>,
}

async fn audit_list(ns: Ns, Query(q): Query<AuditQuery>) -> AppResult<Json<Vec<audit::AuditEntry>>> {
    ns.admin()?;
    Ok(Json(
        audit::list(&ns.ctx, q.entity.as_deref(), q.entity_id, q.limit.unwrap_or(100)).await?,
    ))
}

async fn settings_get(ns: Ns) -> AppResult<Json<namespaces::Settings>> {
    ns.admin()?;
    Ok(Json((&ns.ctx.ns).into()))
}
async fn settings_update(ns: Ns, Json(i): Json<namespaces::Settings>) -> AppResult<Json<namespaces::Settings>> {
    ns.admin()?;
    Ok(Json(namespaces::update_settings(&ns.ctx, i).await?))
}

async fn users_list(ns: Ns) -> AppResult<Json<Vec<users::UserDto>>> {
    ns.admin()?;
    Ok(Json(users::list(&ns.ctx).await?))
}
async fn users_get(ns: Ns, Path(p): Path<Item>) -> AppResult<Json<users::UserDto>> {
    ns.admin()?;
    Ok(Json(users::get(&ns.ctx, p.id).await?))
}
async fn users_create(ns: Ns, Json(i): Json<users::UserInput>) -> AppResult<Json<users::UserDto>> {
    ns.admin()?;
    Ok(Json(users::create(&ns.ctx, i).await?))
}
async fn users_update(ns: Ns, Path(p): Path<Item>, Json(i): Json<users::UserInput>) -> AppResult<Json<users::UserDto>> {
    ns.admin()?;
    Ok(Json(users::update(&ns.ctx, p.id, i).await?))
}
async fn users_delete(ns: Ns, Path(p): Path<Item>) -> AppResult<StatusCode> {
    ns.admin()?;
    users::delete(&ns.ctx, p.id).await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn users_reset_mfa(ns: Ns, Path(p): Path<Item>) -> AppResult<StatusCode> {
    ns.admin()?;
    users::reset_mfa(&ns.ctx, p.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn idps_list(ns: Ns) -> AppResult<Json<Vec<idps::IdpDto>>> {
    ns.admin()?;
    Ok(Json(idps::list(&ns.ctx).await?))
}
async fn idps_get(ns: Ns, Path(p): Path<Item>) -> AppResult<Json<idps::IdpDto>> {
    ns.admin()?;
    Ok(Json(idps::get(&ns.ctx, p.id).await?))
}
async fn idps_create(ns: Ns, Json(i): Json<idps::IdpInput>) -> AppResult<Json<idps::IdpDto>> {
    ns.admin()?;
    Ok(Json(idps::create(&ns.ctx, i).await?))
}
async fn idps_update(ns: Ns, Path(p): Path<Item>, Json(i): Json<idps::IdpInput>) -> AppResult<Json<idps::IdpDto>> {
    ns.admin()?;
    Ok(Json(idps::update(&ns.ctx, p.id, i).await?))
}
async fn idps_delete(ns: Ns, Path(p): Path<Item>) -> AppResult<StatusCode> {
    ns.admin()?;
    idps::delete(&ns.ctx, p.id).await?;
    Ok(StatusCode::NO_CONTENT)
}
