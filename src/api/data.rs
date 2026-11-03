use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart, Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{Seek, Write};

use uuid::Uuid;

use super::{Ns, document};
use crate::error::{AppError, AppResult};
use crate::service::{
    attachments, audit, backup, comments, counters, customers, device_types, devices, idps, namespaces, tags,
    templates, users,
};
use crate::state::AppState;
use crate::{export, labels};

pub fn router(state: &AppState) -> Router<AppState> {
    // one upload request (all its files) plus some room for the multipart framing
    let upload_limit = state.storage.as_ref().map_or(0, |s| s.max_size as usize) + 1024 * 1024;
    let restore_limit = (state.config.max_restore_mb as usize).saturating_mul(1024 * 1024);
    Router::new()
        .route("/counters", get(counters_list).post(counters_create))
        .route(
            "/counters/{id}",
            get(counters_get).put(counters_update).delete(counters_delete),
        )
        .route("/counters/{id}/preview", get(counters_preview))
        .route("/counters/{id}/value", put(counters_set_value))
        .route("/customers", get(customers_list).post(customers_create))
        .route(
            "/customers/{id}",
            get(customers_get).put(customers_update).delete(customers_delete),
        )
        .route("/tags", get(tags_list).post(tags_create))
        .route("/tags/{id}", get(tags_get).put(tags_update).delete(tags_delete))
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
        .route("/device-types/{id}/next-number", get(types_next_number))
        .route("/devices", get(devices_list).post(devices_create))
        .route("/devices/export.csv", get(devices_export_csv))
        .route("/devices/parent-candidates", get(devices_parent_candidates))
        .route(
            "/devices/{id}",
            get(devices_get).put(devices_update).delete(devices_delete),
        )
        .route("/devices/{id}/label", get(devices_label))
        .route("/devices/{id}/graph.svg", get(devices_graph_svg))
        .route("/devices/{id}/graph.mmd", get(devices_graph_mmd))
        .route("/devices/{id}/audit", get(devices_audit))
        .route("/devices/{id}/comments", get(comments_list).post(comments_create))
        .route(
            "/devices/{id}/attachments",
            get(attachments_list)
                .post(attachments_upload)
                .layer(DefaultBodyLimit::max(upload_limit)),
        )
        .route(
            "/comments/{id}",
            get(comments_get).put(comments_update).delete(comments_delete),
        )
        .route("/attachments/{id}", get(attachments_get).delete(attachments_delete))
        .route("/attachments/{id}/content", get(attachments_content))
        .route("/labels", post(labels_sheet))
        .route("/labels/zip", post(labels_zip))
        .route("/labels/pdf", post(labels_pdf))
        .route("/audit", get(audit_list))
        .route("/settings", get(settings_get).put(settings_update))
        .route("/admin/backup", get(admin_backup))
        .route(
            "/admin/restore",
            post(admin_restore).layer(DefaultBodyLimit::max(restore_limit)),
        )
        .route("/users", get(users_list).post(users_create))
        .route("/users/{id}", get(users_get).put(users_update).delete(users_delete))
        .route("/users/{id}/reset-mfa", post(users_reset_mfa))
        .route("/idps", get(idps_list).post(idps_create))
        .route("/idps/{id}", get(idps_get).put(idps_update).delete(idps_delete))
}

/// Path of an item: `/api/<collection>/{id}`.
#[derive(Deserialize)]
struct Item {
    id: Uuid,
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

async fn counters_set_value(
    ns: Ns,
    Path(p): Path<Item>,
    Json(i): Json<counters::CounterValueInput>,
) -> AppResult<Json<counters::CounterDto>> {
    ns.admin()?;
    Ok(Json(counters::set_value(&ns.ctx, p.id, i).await?))
}

#[derive(Deserialize)]
struct CounterPreviewQuery {
    pattern: String,
    customer_id: Option<Uuid>,
}

async fn counters_preview(ns: Ns, Path(p): Path<Item>, Query(q): Query<CounterPreviewQuery>) -> AppResult<Json<Value>> {
    Ok(Json(
        json!({ "next": counters::preview(&ns.ctx, p.id, &q.pattern, q.customer_id).await? }),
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
    /// Missing = sample data.
    device_id: Option<Uuid>,
    width_mm: Option<f64>,
    height_mm: Option<f64>,
}

async fn templates_preview(ns: Ns, Json(i): Json<PreviewInput>) -> AppResult<Response> {
    let r = templates::preview(&ns.ctx, &i.format, &i.body, i.device_id, i.width_mm, i.height_mm).await?;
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
#[derive(Deserialize)]
struct NextNumberQuery {
    customer_id: Option<Uuid>,
}

async fn types_next_number(ns: Ns, Path(p): Path<Item>, Query(q): Query<NextNumberQuery>) -> AppResult<Json<Value>> {
    Ok(Json(
        json!({ "next": device_types::next_number(&ns.ctx, p.id, q.customer_id).await? }),
    ))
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
    type_id: Uuid,
    device_id: Option<Uuid>,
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
    template_id: Option<Uuid>,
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

// --- comments & attachments -------------------------------------------------

async fn comments_list(ns: Ns, Path(p): Path<Item>) -> AppResult<Json<Vec<comments::CommentDto>>> {
    Ok(Json(comments::list(&ns.ctx, p.id).await?))
}
async fn comments_get(ns: Ns, Path(p): Path<Item>) -> AppResult<Json<comments::CommentDto>> {
    Ok(Json(comments::get(&ns.ctx, p.id).await?))
}
async fn comments_create(
    ns: Ns,
    Path(p): Path<Item>,
    Json(i): Json<comments::CommentInput>,
) -> AppResult<Json<comments::CommentDto>> {
    ns.writer()?;
    Ok(Json(comments::create(&ns.ctx, p.id, i).await?))
}
async fn comments_update(
    ns: Ns,
    Path(p): Path<Item>,
    Json(i): Json<comments::CommentInput>,
) -> AppResult<Json<comments::CommentDto>> {
    ns.writer()?;
    Ok(Json(comments::update(&ns.ctx, p.id, i, ns.admin().is_ok()).await?))
}
async fn comments_delete(ns: Ns, Path(p): Path<Item>) -> AppResult<StatusCode> {
    ns.writer()?;
    comments::delete(&ns.ctx, p.id, ns.admin().is_ok()).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn attachments_list(ns: Ns, Path(p): Path<Item>) -> AppResult<Json<Vec<attachments::AttachmentDto>>> {
    Ok(Json(attachments::list(&ns.ctx, p.id).await?))
}
async fn attachments_get(ns: Ns, Path(p): Path<Item>) -> AppResult<Json<attachments::AttachmentDto>> {
    Ok(Json(attachments::get(&ns.ctx, p.id).await?))
}
async fn attachments_delete(ns: Ns, Path(p): Path<Item>) -> AppResult<StatusCode> {
    ns.writer()?;
    attachments::delete(&ns.ctx, p.id, ns.admin().is_ok()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `multipart/form-data`: one or more `file` parts, optionally `comment_id`.
async fn attachments_upload(
    ns: Ns,
    Path(p): Path<Item>,
    mut form: Multipart,
) -> AppResult<Json<Vec<attachments::AttachmentDto>>> {
    ns.writer()?;
    attachments::storage(&ns.ctx)?;
    let bad = |e: axum::extract::multipart::MultipartError| {
        AppError::BadRequest(format!("neplatný formulář: {}", e.body_text()))
    };
    let mut files = Vec::new();
    let mut comment_id = None;
    while let Some(field) = form.next_field().await.map_err(bad)? {
        match field.name() {
            Some("file") => {
                let file_name = field.file_name().unwrap_or_default().to_string();
                let content_type = field.content_type().map(str::to_string);
                let data = field.bytes().await.map_err(bad)?;
                files.push(attachments::Upload {
                    file_name,
                    content_type,
                    data,
                });
            }
            Some("comment_id") => {
                let v = field.text().await.map_err(bad)?;
                let v = v.trim();
                if !v.is_empty() {
                    comment_id = Some(
                        v.parse::<Uuid>()
                            .map_err(|_| AppError::field("comment_id", "neplatné ID"))?,
                    );
                }
            }
            _ => {}
        }
    }
    Ok(Json(
        attachments::upload(&ns.ctx, p.id, comment_id, files, ns.admin().is_ok()).await?,
    ))
}

#[derive(Deserialize)]
struct ContentQuery {
    /// Force `Content-Disposition: attachment`.
    #[serde(default)]
    download: bool,
}

/// Types safe to show inline on our origin (no script: SVG and HTML are always downloaded).
fn inline_safe(content_type: &str) -> bool {
    matches!(
        content_type,
        "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/avif" | "application/pdf" | "text/plain"
    ) || content_type.starts_with("video/")
        || content_type.starts_with("audio/")
}

/// `filename*` (RFC 5987) plus an ASCII fallback.
fn content_disposition(kind: &str, name: &str) -> String {
    let ascii: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let encoded: String = name
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    format!("{kind}; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

async fn attachments_content(ns: Ns, Path(p): Path<Item>, Query(q): Query<ContentQuery>) -> AppResult<Response> {
    let (m, stream) = attachments::download(&ns.ctx, p.id).await?;
    let kind = if !q.download && inline_safe(&m.content_type) {
        "inline"
    } else {
        "attachment"
    };
    let content_type = if m.content_type == "text/plain" {
        "text/plain; charset=utf-8".to_string()
    } else {
        m.content_type.clone()
    };
    Ok((
        [
            (header::CONTENT_TYPE, content_type),
            (header::CONTENT_LENGTH, m.size.to_string()),
            (header::CONTENT_DISPOSITION, content_disposition(kind, &m.file_name)),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
            (
                header::CONTENT_SECURITY_POLICY,
                "sandbox; default-src 'none'; style-src 'unsafe-inline'".into(),
            ),
            // files never change (a new upload is a new id)
            (header::CACHE_CONTROL, "private, max-age=86400, immutable".into()),
        ],
        Body::from_stream(stream),
    )
        .into_response())
}

/// Which devices get labels: `device_ids`, or every device matching `filter` (the filters
/// of the device list, `{}` = all).
#[derive(Deserialize)]
struct LabelTarget {
    device_ids: Option<Vec<Uuid>>,
    filter: Option<devices::ListQuery>,
    template_id: Option<Uuid>,
}

impl LabelTarget {
    async fn ids(&self, ns: &Ns) -> AppResult<Vec<Uuid>> {
        match (&self.device_ids, &self.filter) {
            (Some(ids), _) => Ok(ids.clone()),
            (None, Some(f)) => {
                let max = templates::MAX_LABELS as u64;
                let found = devices::list_all(&ns.ctx, f, max + 1).await?;
                if found.len() as u64 > max {
                    return Err(AppError::field(
                        "filter",
                        format!("filtru odpovídá víc než {max} zařízení, zužte jej"),
                    ));
                }
                Ok(found.into_iter().map(|d| d.id).collect())
            }
            (None, None) => Err(AppError::field("device_ids", "zadejte device_ids nebo filter")),
        }
    }

    async fn render(&self, ns: &Ns) -> AppResult<Vec<(String, labels::Rendered)>> {
        templates::render_many(&ns.ctx, &self.ids(ns).await?, self.template_id).await
    }
}

async fn labels_sheet(ns: Ns, Json(i): Json<LabelTarget>) -> AppResult<Response> {
    let html = templates::sheet(&ns.ctx, &i.ids(&ns).await?, i.template_id).await?;
    Ok(document("text/html; charset=utf-8", html))
}

/// Binary download with a file name.
fn download(content_type: &'static str, filename: &str, body: Vec<u8>) -> Response {
    (
        [
            (header::CONTENT_TYPE, content_type.to_string()),
            (header::CACHE_CONTROL, "no-store".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{filename}\""),
            ),
        ],
        body,
    )
        .into_response()
}

/// `<namespace>-<what>-<YYYYMMDD-HHMM>.<ext>`
fn export_name(ns: &Ns, what: &str, ext: &str) -> String {
    format!(
        "{}-{what}-{}.{ext}",
        ns.ctx.ns.slug,
        chrono::Local::now().format("%Y%m%d-%H%M")
    )
}

/// Output options of the CSV export; filters are the ones of the device list (a separate
/// extractor, `serde(flatten)` would break numbers in query strings).
#[derive(Deserialize)]
struct CsvQuery {
    #[serde(default)]
    excel: bool,
}

async fn devices_export_csv(
    ns: Ns,
    Query(filter): Query<devices::ListQuery>,
    Query(q): Query<CsvQuery>,
) -> AppResult<Response> {
    let items = devices::list_all(&ns.ctx, &filter, export::MAX_CSV_ROWS).await?;
    let types: Vec<_> = device_types::list(&ns.ctx)
        .await?
        .into_iter()
        .map(|t| (t.id, t.params))
        .collect();
    let csv = export::devices_csv(&items, &types, q.excel)?;
    Ok(download(
        "text/csv; charset=utf-8",
        &export_name(&ns, "zarizeni", "csv"),
        csv,
    ))
}

#[derive(Deserialize)]
struct ZipInput {
    #[serde(flatten)]
    target: LabelTarget,
    dpi: Option<u32>,
}

async fn labels_zip(ns: Ns, Json(i): Json<ZipInput>) -> AppResult<Response> {
    let dpi = i.dpi.unwrap_or(export::DEFAULT_DPI);
    if !(72..=1200).contains(&dpi) {
        return Err(AppError::field("dpi", "72–1200"));
    }
    let items = i.target.render(&ns).await?;
    let zip = tokio::task::spawn_blocking(move || export::labels_zip(&items, dpi))
        .await
        .map_err(|e| AppError::Internal(e.into()))??;
    Ok(download("application/zip", &export_name(&ns, "stitky", "zip"), zip))
}

#[derive(Deserialize)]
struct PdfInput {
    #[serde(flatten)]
    target: LabelTarget,
    #[serde(default)]
    layout: export::PdfLayout,
}

async fn labels_pdf(State(state): State<AppState>, ns: Ns, Json(i): Json<PdfInput>) -> AppResult<Response> {
    let Some(mdcast) = state.mdcast.clone() else {
        return Err(AppError::BadRequest(
            "export do PDF není nakonfigurován (EVIDENCE_MDCAST_URL)".into(),
        ));
    };
    let items = i.target.render(&ns).await?;
    let pdf = mdcast.labels_pdf(&items, i.layout).await?;
    Ok(download("application/pdf", &export_name(&ns, "stitky", "pdf"), pdf))
}

// --- audit & administration -------------------------------------------------

#[derive(Deserialize)]
struct AuditQuery {
    entity: Option<String>,
    entity_id: Option<Uuid>,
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

#[derive(Deserialize)]
struct BackupQuery {
    #[serde(default)]
    with_audit: bool,
}

fn io_err(e: std::io::Error) -> AppError {
    AppError::Internal(e.into())
}

/// Zip of the namespace's data, built in an anonymous temporary file and streamed from it.
async fn admin_backup(ns: Ns, Query(q): Query<BackupQuery>) -> AppResult<Response> {
    ns.session_admin()?;
    let mut tmp = tempfile::tempfile().map_err(io_err)?;
    backup::export(&ns.ctx, q.with_audit, &tmp).await?;
    let len = tmp.seek(std::io::SeekFrom::End(0)).map_err(io_err)?;
    tmp.rewind().map_err(io_err)?;
    let body = Body::from_stream(tokio_util::io::ReaderStream::new(tokio::fs::File::from_std(tmp)));
    Ok((
        [
            (header::CONTENT_TYPE, "application/zip".to_string()),
            (header::CONTENT_LENGTH, len.to_string()),
            (header::CACHE_CONTROL, "no-store".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{}\"", export_name(&ns, "zaloha", "zip")),
            ),
        ],
        body,
    )
        .into_response())
}

#[derive(Deserialize)]
struct RestoreQuery {
    /// Only an explicit `dry_run=false` replaces the data.
    #[serde(default = "yes")]
    dry_run: bool,
    /// Give every row a fresh id instead of the backup's.
    #[serde(default)]
    new_ids: bool,
}

fn yes() -> bool {
    true
}

/// `multipart/form-data` with the backup in `file`. The report lists the checks; the data is
/// replaced only when `dry_run=false` and there are no problems (`restored: true`).
async fn admin_restore(
    ns: Ns,
    Query(q): Query<RestoreQuery>,
    mut form: Multipart,
) -> AppResult<Json<backup::RestoreReport>> {
    ns.session_admin()?;
    let bad = |e: axum::extract::multipart::MultipartError| {
        AppError::BadRequest(format!("neplatný formulář: {}", e.body_text()))
    };
    let mut file = None;
    while let Some(mut field) = form.next_field().await.map_err(bad)? {
        if field.name() == Some("file") {
            let mut tmp = tempfile::tempfile().map_err(io_err)?;
            while let Some(chunk) = field.chunk().await.map_err(bad)? {
                tmp.write_all(&chunk).map_err(io_err)?;
            }
            tmp.rewind().map_err(io_err)?;
            file = Some(tmp);
        }
    }
    let file = file.ok_or_else(|| AppError::field("file", "vyberte soubor zálohy"))?;
    Ok(Json(backup::restore(&ns.ctx, file, q.dry_run, q.new_ids).await?))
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
