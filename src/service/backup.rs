//! Backup and restore of a namespace's data (format described in docs/BACKUP.md).
//!
//! A backup is a zip with `manifest.json`, one JSONL file per table under `data/`, the
//! attachment objects under `files/<attachment id>` and optionally `audit.jsonl`. Users, IdPs,
//! credentials, sessions and tokens are never included. A restore **replaces** the data of the
//! target namespace with the backup, keeping the original ids (or, with `new_ids`, giving every
//! row a fresh one); the audit log is left alone.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read, Seek, Write};

use futures::StreamExt;
use sea_orm::{
    AccessMode, ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, EntityTrait, FromQueryResult,
    IsolationLevel, PaginatorTrait, QueryFilter, QueryOrder, Set, Statement, TransactionTrait,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{Ctx, audit};
use crate::entity::{
    attachment, audit_log, comment, counter, counter_value, customer, device, device_tag, device_type,
    device_type_parent, device_type_template, label_template, tag, user,
};
use crate::error::{AppError, AppResult};

pub const FORMAT: &str = "evidence-backup";
pub const FORMAT_VERSION: u32 = 1;

const MANIFEST: &str = "manifest.json";
const AUDIT: &str = "audit.jsonl";

#[derive(Serialize, Deserialize, Clone)]
pub struct Manifest {
    pub format: String,
    pub format_version: u32,
    pub app_version: String,
    /// Last applied database migration of the exporting instance.
    pub migration: Option<String>,
    pub namespace: SourceNamespace,
    pub created_at: String,
    pub created_by: String,
    /// Rows per table (`data/<table>.jsonl`).
    pub counts: BTreeMap<String, u64>,
    /// SHA-256 of every data file (attachment objects are checked against `attachments.sha256`).
    pub checksums: BTreeMap<String, String>,
    pub with_audit: bool,
    /// Attachments whose object was missing in S3 at export time.
    #[serde(default)]
    pub missing_files: Vec<Uuid>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct SourceNamespace {
    pub slug: String,
    pub name: String,
    /// Only for information, never restored.
    pub public_url: String,
}

// --- rows -------------------------------------------------------------------------------

/// One backup DTO per table. The struct lists every column except `namespace_id`, so a new
/// column fails to compile here until the format is updated.
macro_rules! row {
    ($dto:ident, $m:ident, ns, { $($f:ident: $t:ty),* $(,)? }) => {
        #[derive(Serialize, Deserialize, Clone)]
        pub struct $dto { $(pub $f: $t),* }
        impl From<$m::Model> for $dto {
            fn from(m: $m::Model) -> Self { Self { $($f: m.$f),* } }
        }
        impl $dto {
            fn active(self, ns: Uuid) -> $m::ActiveModel {
                $m::ActiveModel { namespace_id: Set(ns), $($f: Set(self.$f)),* }
            }
        }
    };
    ($dto:ident, $m:ident, { $($f:ident: $t:ty),* $(,)? }) => {
        #[derive(Serialize, Deserialize, Clone)]
        pub struct $dto { $(pub $f: $t),* }
        impl From<$m::Model> for $dto {
            fn from(m: $m::Model) -> Self { Self { $($f: m.$f),* } }
        }
        impl $dto {
            fn active(self) -> $m::ActiveModel {
                $m::ActiveModel { $($f: Set(self.$f)),* }
            }
        }
    };
}

type Ts = sea_orm::prelude::DateTimeWithTimeZone;

row!(CustomerRow, customer, ns, {
    id: Uuid, code: String, name: String, ico: Option<String>, dic: Option<String>, address: String,
    contact_person: Option<String>, email: Option<String>, phone: Option<String>, note: String,
    active: bool, created_at: Ts, updated_at: Ts,
});
row!(TagRow, tag, ns, { id: Uuid, name: String, color: String, created_at: Ts });
row!(CounterRow, counter, ns, {
    id: Uuid, name: String, reset_yearly: bool, reset_per_customer: bool, created_at: Ts,
});
row!(CounterValueRow, counter_value, { counter_id: Uuid, year: i32, customer_id: Uuid, value: i64 });
row!(TemplateRow, label_template, ns, {
    id: Uuid, name: String, format: String, body: String, width_mm: Option<f64>, height_mm: Option<f64>,
    created_at: Ts, updated_at: Ts,
});
row!(DeviceTypeRow, device_type, ns, {
    id: Uuid, code: String, name: String, description: String, counter_id: Uuid, number_pattern: String,
    params: serde_json::Value, created_at: Ts, updated_at: Ts,
});
row!(TypeParentRow, device_type_parent, { device_type_id: Uuid, parent_type_id: Uuid });
row!(TypeTemplateRow, device_type_template, { device_type_id: Uuid, template_id: Uuid, is_default: bool });
row!(DeviceRow, device, ns, {
    id: Uuid, number: String, device_type_id: Uuid, parent_id: Option<Uuid>, customer_id: Option<Uuid>,
    description: String, params: serde_json::Value, created_at: Ts, updated_at: Ts, created_by: String,
    updated_by: String,
});
row!(DeviceTagRow, device_tag, { device_id: Uuid, tag_id: Uuid });
row!(CommentRow, comment, ns, {
    id: Uuid, device_id: Uuid, user_id: Option<Uuid>, author: String, body: String, created_at: Ts, updated_at: Ts,
});

/// The object key is specific to the instance, so it is not part of the backup.
#[derive(Serialize, Deserialize, Clone)]
pub struct AttachmentRow {
    pub id: Uuid,
    pub device_id: Uuid,
    pub comment_id: Option<Uuid>,
    pub user_id: Option<Uuid>,
    pub author: String,
    pub file_name: String,
    pub content_type: String,
    pub size: i64,
    pub sha256: String,
    pub created_at: Ts,
}

impl From<attachment::Model> for AttachmentRow {
    fn from(m: attachment::Model) -> Self {
        Self {
            id: m.id,
            device_id: m.device_id,
            comment_id: m.comment_id,
            user_id: m.user_id,
            author: m.author,
            file_name: m.file_name,
            content_type: m.content_type,
            size: m.size,
            sha256: m.sha256,
            created_at: m.created_at,
        }
    }
}

impl AttachmentRow {
    fn active(self, ns: Uuid, storage_key: String) -> attachment::ActiveModel {
        attachment::ActiveModel {
            id: Set(self.id),
            namespace_id: Set(ns),
            device_id: Set(self.device_id),
            comment_id: Set(self.comment_id),
            user_id: Set(self.user_id),
            author: Set(self.author),
            file_name: Set(self.file_name),
            content_type: Set(self.content_type),
            size: Set(self.size),
            sha256: Set(self.sha256),
            storage_key: Set(storage_key),
            created_at: Set(self.created_at),
        }
    }
}

/// All data of a namespace that a backup carries.
#[derive(Default)]
struct Data {
    customers: Vec<CustomerRow>,
    tags: Vec<TagRow>,
    counters: Vec<CounterRow>,
    counter_values: Vec<CounterValueRow>,
    label_templates: Vec<TemplateRow>,
    device_types: Vec<DeviceTypeRow>,
    device_type_parents: Vec<TypeParentRow>,
    device_type_templates: Vec<TypeTemplateRow>,
    devices: Vec<DeviceRow>,
    device_tags: Vec<DeviceTagRow>,
    comments: Vec<CommentRow>,
    attachments: Vec<AttachmentRow>,
}

/// Calls `$f!(name, field)` for every table, in insert order.
macro_rules! tables {
    ($f:ident) => {
        $f!("customers", customers);
        $f!("tags", tags);
        $f!("counters", counters);
        $f!("counter_values", counter_values);
        $f!("label_templates", label_templates);
        $f!("device_types", device_types);
        $f!("device_type_parents", device_type_parents);
        $f!("device_type_templates", device_type_templates);
        $f!("devices", devices);
        $f!("device_tags", device_tags);
        $f!("comments", comments);
        $f!("attachments", attachments);
    };
}

fn data_path(table: &str) -> String {
    format!("data/{table}.jsonl")
}

fn file_path(attachment: Uuid) -> String {
    format!("files/{attachment}")
}

fn rows<M: Into<R>, R>(v: Vec<M>) -> Vec<R> {
    v.into_iter().map(Into::into).collect()
}

/// Link-table rows of a namespace (tables without `namespace_id`, joined through `parent`).
async fn linked<E, C>(db: &C, table: &str, sql_join: &str, ns: Uuid) -> AppResult<Vec<E::Model>>
where
    E: EntityTrait,
    E::Model: FromQueryResult,
    C: ConnectionTrait,
{
    Ok(E::find()
        .from_raw_sql(Statement::from_sql_and_values(
            DbBackend::Postgres,
            format!("SELECT t.* FROM {table} t {sql_join} WHERE p.namespace_id = $1"),
            [ns.into()],
        ))
        .all(db)
        .await?)
}

async fn load<C: ConnectionTrait>(db: &C, ns: Uuid) -> AppResult<Data> {
    Ok(Data {
        customers: rows(
            customer::Entity::find()
                .filter(customer::Column::NamespaceId.eq(ns))
                .order_by_asc(customer::Column::Id)
                .all(db)
                .await?,
        ),
        tags: rows(
            tag::Entity::find()
                .filter(tag::Column::NamespaceId.eq(ns))
                .order_by_asc(tag::Column::Id)
                .all(db)
                .await?,
        ),
        counters: rows(
            counter::Entity::find()
                .filter(counter::Column::NamespaceId.eq(ns))
                .order_by_asc(counter::Column::Id)
                .all(db)
                .await?,
        ),
        counter_values: rows(
            linked::<counter_value::Entity, _>(db, "counter_values", "JOIN counters p ON p.id = t.counter_id", ns)
                .await?,
        ),
        label_templates: rows(
            label_template::Entity::find()
                .filter(label_template::Column::NamespaceId.eq(ns))
                .order_by_asc(label_template::Column::Id)
                .all(db)
                .await?,
        ),
        device_types: rows(
            device_type::Entity::find()
                .filter(device_type::Column::NamespaceId.eq(ns))
                .order_by_asc(device_type::Column::Id)
                .all(db)
                .await?,
        ),
        device_type_parents: rows(
            linked::<device_type_parent::Entity, _>(
                db,
                "device_type_parents",
                "JOIN device_types p ON p.id = t.device_type_id",
                ns,
            )
            .await?,
        ),
        device_type_templates: rows(
            linked::<device_type_template::Entity, _>(
                db,
                "device_type_templates",
                "JOIN device_types p ON p.id = t.device_type_id",
                ns,
            )
            .await?,
        ),
        devices: rows(
            device::Entity::find()
                .filter(device::Column::NamespaceId.eq(ns))
                .order_by_asc(device::Column::Id)
                .all(db)
                .await?,
        ),
        device_tags: rows(
            linked::<device_tag::Entity, _>(db, "device_tags", "JOIN devices p ON p.id = t.device_id", ns).await?,
        ),
        comments: rows(
            comment::Entity::find()
                .filter(comment::Column::NamespaceId.eq(ns))
                .order_by_asc(comment::Column::Id)
                .all(db)
                .await?,
        ),
        attachments: rows(
            attachment::Entity::find()
                .filter(attachment::Column::NamespaceId.eq(ns))
                .order_by_asc(attachment::Column::Id)
                .all(db)
                .await?,
        ),
    })
}

async fn last_migration<C: ConnectionTrait>(db: &C) -> AppResult<Option<String>> {
    let row = db
        .query_one_raw(Statement::from_string(
            DbBackend::Postgres,
            "SELECT version FROM seaql_migrations ORDER BY version DESC LIMIT 1",
        ))
        .await?;
    Ok(match row {
        Some(r) => Some(r.try_get("", "version")?),
        None => None,
    })
}

// --- export -----------------------------------------------------------------------------

fn zerr(e: impl std::fmt::Display) -> AppError {
    AppError::Internal(anyhow::anyhow!("zip: {e}"))
}

fn jsonl<T: Serialize>(items: &[T]) -> AppResult<Vec<u8>> {
    let mut out = Vec::new();
    for i in items {
        serde_json::to_writer(&mut out, i).map_err(|e| AppError::Internal(e.into()))?;
        out.push(b'\n');
    }
    Ok(out)
}

/// Writes a backup of the namespace to `out`. The database is read in one consistent
/// snapshot; the attachment objects are streamed from S3 afterwards (one missing in S3 is
/// listed in `missing_files`).
pub async fn export<W: Write + Seek>(ctx: &Ctx, with_audit: bool, out: W) -> AppResult<Manifest> {
    let ns = ctx.ns_id();
    let txn = ctx
        .db
        .begin_with_config(Some(IsolationLevel::RepeatableRead), Some(AccessMode::ReadOnly))
        .await?;
    let data = load(&txn, ns).await?;
    let migration = last_migration(&txn).await?;
    let audit_rows: Vec<audit::AuditEntry> = if with_audit {
        rows(
            audit_log::Entity::find()
                .filter(audit_log::Column::NamespaceId.eq(ns))
                .order_by_asc(audit_log::Column::Id)
                .all(&txn)
                .await?,
        )
    } else {
        vec![]
    };
    // storage keys are not part of the backup rows
    let keys: HashMap<Uuid, String> = attachment::Entity::find()
        .filter(attachment::Column::NamespaceId.eq(ns))
        .all(&txn)
        .await?
        .into_iter()
        .map(|a| (a.id, a.storage_key))
        .collect();
    txn.commit().await?;

    let mut zip = zip::ZipWriter::new(out);
    let deflate = zip::write::SimpleFileOptions::default();
    let stored = deflate.compression_method(zip::CompressionMethod::Stored);
    let mut manifest = Manifest {
        format: FORMAT.into(),
        format_version: FORMAT_VERSION,
        app_version: crate::VERSION.into(),
        migration,
        namespace: SourceNamespace {
            slug: ctx.ns.slug.clone(),
            name: ctx.ns.name.clone(),
            public_url: ctx.ns.public_url.clone(),
        },
        created_at: chrono::Utc::now().to_rfc3339(),
        created_by: ctx.actor.clone(),
        counts: BTreeMap::new(),
        checksums: BTreeMap::new(),
        with_audit,
        missing_files: vec![],
    };
    let mut put = |zip: &mut zip::ZipWriter<W>, path: String, bytes: Vec<u8>, count: Option<(&str, usize)>| {
        zip.start_file(path.as_str(), deflate).map_err(zerr)?;
        zip.write_all(&bytes).map_err(zerr)?;
        manifest.checksums.insert(path, hex::encode(Sha256::digest(&bytes)));
        if let Some((table, n)) = count {
            manifest.counts.insert(table.into(), n as u64);
        }
        AppResult::Ok(())
    };
    macro_rules! write_table {
        ($name:literal, $field:ident) => {
            put(
                &mut zip,
                data_path($name),
                jsonl(&data.$field)?,
                Some(($name, data.$field.len())),
            )?;
        };
    }
    tables!(write_table);
    if with_audit {
        put(&mut zip, AUDIT.into(), jsonl(&audit_rows)?, None)?;
    }

    for a in &data.attachments {
        let found = match (&ctx.storage, keys.get(&a.id)) {
            (Some(s), Some(key)) => match s.get(key).await {
                Ok(stream) => Some(stream),
                Err(AppError::NotFound(_)) => None,
                Err(e) => return Err(e),
            },
            _ => None,
        };
        let Some(mut stream) = found else {
            tracing::warn!(attachment = %a.id, "attachment object missing, left out of the backup");
            manifest.missing_files.push(a.id);
            continue;
        };
        let opts = stored.large_file(a.size > u32::MAX as i64);
        zip.start_file(file_path(a.id), opts).map_err(zerr)?;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| AppError::Internal(anyhow::anyhow!("S3 get: {e}")))?;
            zip.write_all(&chunk).map_err(zerr)?;
        }
    }

    zip.start_file(MANIFEST, deflate).map_err(zerr)?;
    serde_json::to_writer_pretty(&mut zip, &manifest).map_err(zerr)?;
    zip.finish().map_err(zerr)?;

    audit::record(
        &ctx.db,
        ctx,
        "namespace",
        ns,
        "backup",
        None,
        serde_json::to_value(serde_json::json!({
            "counts": manifest.counts,
            "with_audit": with_audit,
            "missing_files": manifest.missing_files.len(),
        }))
        .ok(),
    )
    .await?;
    Ok(manifest)
}

// --- restore ----------------------------------------------------------------------------

#[derive(Serialize)]
pub struct RestoreReport {
    pub dry_run: bool,
    pub source: Manifest,
    /// Rows that the restore inserts, per table.
    pub restore: BTreeMap<String, u64>,
    /// Rows of the target namespace that the restore deletes, per table.
    pub replace: BTreeMap<String, u64>,
    /// Whether the rows got fresh ids instead of the backup's.
    pub new_ids: bool,
    /// Anything here blocks the restore.
    pub problems: Vec<String>,
    pub warnings: Vec<String>,
    /// `true` when the data was replaced (not a dry run and no problems).
    pub restored: bool,
}

struct Archive<R: Read + Seek> {
    zip: zip::ZipArchive<R>,
}

impl<R: Read + Seek> Archive<R> {
    fn read(&mut self, path: &str) -> AppResult<Option<Vec<u8>>> {
        let mut f = match self.zip.by_name(path) {
            Ok(f) => f,
            Err(zip::result::ZipError::FileNotFound) => return Ok(None),
            Err(e) => return Err(AppError::BadRequest(format!("poškozený archiv: {e}"))),
        };
        let mut buf = Vec::with_capacity(f.size() as usize);
        f.read_to_end(&mut buf)
            .map_err(|e| AppError::BadRequest(format!("poškozený archiv ({path}): {e}")))?;
        Ok(Some(buf))
    }
}

fn parse_jsonl<T: DeserializeOwned>(path: &str, bytes: &[u8]) -> AppResult<Vec<T>> {
    bytes
        .split(|b| *b == b'\n')
        .enumerate()
        .filter(|(_, l)| !l.iter().all(u8::is_ascii_whitespace))
        .map(|(i, l)| {
            serde_json::from_slice(l).map_err(|e| AppError::BadRequest(format!("{path}, řádek {}: {e}", i + 1)))
        })
        .collect()
}

/// Reads and checks the manifest and the data files.
fn open<R: Read + Seek>(reader: R) -> AppResult<(Archive<R>, Manifest, Data)> {
    let zip = zip::ZipArchive::new(reader).map_err(|e| AppError::BadRequest(format!("není to zip archiv: {e}")))?;
    let mut ar = Archive { zip };
    let manifest: Manifest = serde_json::from_slice(
        &ar.read(MANIFEST)?
            .ok_or_else(|| AppError::BadRequest("archiv neobsahuje manifest.json, není to záloha evidence".into()))?,
    )
    .map_err(|e| AppError::BadRequest(format!("neplatný manifest.json: {e}")))?;
    if manifest.format != FORMAT {
        return Err(AppError::BadRequest(format!("neznámý formát {}", manifest.format)));
    }
    if manifest.format_version > FORMAT_VERSION {
        return Err(AppError::BadRequest(format!(
            "záloha ve formátu verze {} je novější, než umí tato verze aplikace ({FORMAT_VERSION})",
            manifest.format_version
        )));
    }
    let mut data = Data::default();
    macro_rules! read_table {
        ($name:literal, $field:ident) => {
            let path = data_path($name);
            let bytes = ar
                .read(&path)?
                .ok_or_else(|| AppError::BadRequest(format!("v archivu chybí {path}")))?;
            if manifest.checksums.get(&path).map(String::as_str) != Some(hex::encode(Sha256::digest(&bytes)).as_str()) {
                return Err(AppError::BadRequest(format!(
                    "kontrolní součet {path} nesouhlasí"
                )));
            }
            data.$field = parse_jsonl(&path, &bytes)?;
        };
    }
    tables!(read_table);
    Ok((ar, manifest, data))
}

fn counts(d: &Data) -> BTreeMap<String, u64> {
    let mut m = BTreeMap::new();
    macro_rules! count {
        ($name:literal, $field:ident) => {
            m.insert($name.to_string(), d.$field.len() as u64);
        };
    }
    tables!(count);
    m
}

/// References between the rows of the backup.
fn check_references(d: &Data, problems: &mut Vec<String>) {
    let ids = |v: &mut dyn Iterator<Item = Uuid>| v.collect::<HashSet<Uuid>>();
    let customers = ids(&mut d.customers.iter().map(|r| r.id));
    let tags = ids(&mut d.tags.iter().map(|r| r.id));
    let counters = ids(&mut d.counters.iter().map(|r| r.id));
    let templates = ids(&mut d.label_templates.iter().map(|r| r.id));
    let types = ids(&mut d.device_types.iter().map(|r| r.id));
    let devices = ids(&mut d.devices.iter().map(|r| r.id));
    let comments = ids(&mut d.comments.iter().map(|r| r.id));
    let mut bad = |what: &str, n: usize| {
        if n > 0 {
            problems.push(format!("{what}: {n} odkazů na záznam, který v záloze není"));
        }
    };
    bad(
        "counter_values",
        d.counter_values
            .iter()
            .filter(|r| !counters.contains(&r.counter_id))
            .count(),
    );
    bad(
        "device_types",
        d.device_types
            .iter()
            .filter(|r| !counters.contains(&r.counter_id))
            .count(),
    );
    bad(
        "device_type_parents",
        d.device_type_parents
            .iter()
            .filter(|r| !types.contains(&r.device_type_id) || !types.contains(&r.parent_type_id))
            .count(),
    );
    bad(
        "device_type_templates",
        d.device_type_templates
            .iter()
            .filter(|r| !types.contains(&r.device_type_id) || !templates.contains(&r.template_id))
            .count(),
    );
    bad(
        "devices",
        d.devices
            .iter()
            .filter(|r| {
                !types.contains(&r.device_type_id)
                    || r.parent_id.is_some_and(|p| !devices.contains(&p))
                    || r.customer_id.is_some_and(|c| !customers.contains(&c))
            })
            .count(),
    );
    bad(
        "device_tags",
        d.device_tags
            .iter()
            .filter(|r| !devices.contains(&r.device_id) || !tags.contains(&r.tag_id))
            .count(),
    );
    bad(
        "comments",
        d.comments.iter().filter(|r| !devices.contains(&r.device_id)).count(),
    );
    bad(
        "attachments",
        d.attachments
            .iter()
            .filter(|r| !devices.contains(&r.device_id) || r.comment_id.is_some_and(|c| !comments.contains(&c)))
            .count(),
    );
}

/// Devices ordered so that every parent comes before its children (`None` on a cycle).
fn parents_first(devices: Vec<DeviceRow>) -> Option<Vec<DeviceRow>> {
    let mut children: HashMap<Option<Uuid>, Vec<DeviceRow>> = HashMap::new();
    let ids: HashSet<Uuid> = devices.iter().map(|d| d.id).collect();
    let total = devices.len();
    for d in devices {
        // a parent outside the backup is reported by check_references
        let key = d.parent_id.filter(|p| ids.contains(p));
        children.entry(key).or_default().push(d);
    }
    let mut out = Vec::with_capacity(total);
    let mut queue: Vec<Option<Uuid>> = vec![None];
    while let Some(p) = queue.pop() {
        for d in children.remove(&p).unwrap_or_default() {
            queue.push(Some(d.id));
            out.push(d);
        }
    }
    (out.len() == total).then_some(out)
}

/// Rows of other namespaces that already use an id of the backup (e.g. the source
/// namespace on the same instance).
async fn foreign_ids<E, C>(db: &C, ns: Uuid, id: E::Column, ns_col: E::Column, ids: &[Uuid]) -> AppResult<u64>
where
    E: EntityTrait,
    E::Model: Sync,
    C: ConnectionTrait,
{
    let mut n = 0;
    for chunk in ids.chunks(1000) {
        n += E::find()
            .filter(ns_col.ne(ns))
            .filter(id.is_in(chunk.iter().copied()))
            .count(db)
            .await?;
    }
    Ok(n)
}

/// Ids of the backup already used by another namespace, per table.
async fn id_conflicts<C: ConnectionTrait>(db: &C, ns: Uuid, d: &Data) -> AppResult<BTreeMap<&'static str, u64>> {
    let mut out = BTreeMap::new();
    macro_rules! check {
        ($name:literal, $m:ident, $field:ident) => {
            let ids: Vec<Uuid> = d.$field.iter().map(|r| r.id).collect();
            let n = foreign_ids::<$m::Entity, _>(db, ns, $m::Column::Id, $m::Column::NamespaceId, &ids).await?;
            if n > 0 {
                out.insert($name, n);
            }
        };
    }
    check!("customers", customer, customers);
    check!("tags", tag, tags);
    check!("counters", counter, counters);
    check!("label_templates", label_template, label_templates);
    check!("device_types", device_type, device_types);
    check!("devices", device, devices);
    check!("comments", comment, comments);
    check!("attachments", attachment, attachments);
    Ok(out)
}

/// Gives every row a fresh id and rewrites the references between them. User ids are not
/// part of the backup's ids and stay as they are. Returns the original id of every attachment
/// (its file in the archive) by its new id.
fn remap(d: &mut Data) -> HashMap<Uuid, Uuid> {
    let mut map: HashMap<Uuid, Uuid> = HashMap::new();
    let mut fresh = |id: &mut Uuid| {
        let new = crate::entity::new_id();
        map.insert(*id, new);
        *id = new;
    };
    d.customers.iter_mut().for_each(|r| fresh(&mut r.id));
    d.tags.iter_mut().for_each(|r| fresh(&mut r.id));
    d.counters.iter_mut().for_each(|r| fresh(&mut r.id));
    d.label_templates.iter_mut().for_each(|r| fresh(&mut r.id));
    d.device_types.iter_mut().for_each(|r| fresh(&mut r.id));
    d.devices.iter_mut().for_each(|r| fresh(&mut r.id));
    d.comments.iter_mut().for_each(|r| fresh(&mut r.id));
    let mut files = HashMap::new();
    for r in &mut d.attachments {
        let old = r.id;
        fresh(&mut r.id);
        files.insert(r.id, old);
    }
    // a reference outside the backup is reported by check_references and kept as is;
    // the nil customer of counter_values ("not per customer") is never in the map
    let to = |id: &mut Uuid| {
        if let Some(n) = map.get(id) {
            *id = *n;
        }
    };
    for r in &mut d.counter_values {
        to(&mut r.counter_id);
        to(&mut r.customer_id);
    }
    for r in &mut d.device_types {
        to(&mut r.counter_id);
    }
    for r in &mut d.device_type_parents {
        to(&mut r.device_type_id);
        to(&mut r.parent_type_id);
    }
    for r in &mut d.device_type_templates {
        to(&mut r.device_type_id);
        to(&mut r.template_id);
    }
    for r in &mut d.devices {
        to(&mut r.device_type_id);
        r.parent_id.iter_mut().for_each(to);
        r.customer_id.iter_mut().for_each(to);
    }
    for r in &mut d.device_tags {
        to(&mut r.device_id);
        to(&mut r.tag_id);
    }
    for r in &mut d.comments {
        to(&mut r.device_id);
    }
    for r in &mut d.attachments {
        to(&mut r.device_id);
        r.comment_id.iter_mut().for_each(to);
    }
    files
}

/// Current row counts of the target namespace (what the restore deletes).
async fn current_counts<C: ConnectionTrait>(db: &C, ns: Uuid) -> AppResult<BTreeMap<String, u64>> {
    let d = load(db, ns).await?;
    Ok(counts(&d))
}

/// Deletes the business data of a namespace (not users, IdPs, settings or the audit log).
async fn wipe<C: ConnectionTrait>(db: &C, ns: Uuid) -> AppResult<()> {
    for sql in [
        // devices reference each other with ON DELETE RESTRICT
        "UPDATE devices SET parent_id = NULL WHERE namespace_id = $1 AND parent_id IS NOT NULL",
        "DELETE FROM attachments WHERE namespace_id = $1",
        "DELETE FROM comments WHERE namespace_id = $1",
        "DELETE FROM devices WHERE namespace_id = $1",
        "DELETE FROM device_types WHERE namespace_id = $1",
        "DELETE FROM label_templates WHERE namespace_id = $1",
        "DELETE FROM counters WHERE namespace_id = $1",
        "DELETE FROM tags WHERE namespace_id = $1",
        "DELETE FROM customers WHERE namespace_id = $1",
    ] {
        db.execute_raw(Statement::from_sql_and_values(DbBackend::Postgres, sql, [ns.into()]))
            .await?;
    }
    Ok(())
}

async fn insert_all<C, A>(db: &C, rows: Vec<A>) -> AppResult<()>
where
    C: ConnectionTrait,
    A: ActiveModelTrait,
{
    let mut it = rows.into_iter().peekable();
    while it.peek().is_some() {
        let chunk: Vec<A> = it.by_ref().take(500).collect();
        <A::Entity as EntityTrait>::insert_many(chunk)
            .exec_without_returning(db)
            .await?;
    }
    Ok(())
}

/// Checks a backup and, unless `dry_run`, replaces the namespace's data with it. With
/// `new_ids` every row gets a fresh id, so a backup can be restored next to its source
/// namespace on the same instance.
///
/// Attachment objects are uploaded under the target namespace before the database
/// transaction and removed again when it fails; the replaced objects are deleted after the
/// commit.
pub async fn restore<R: Read + Seek>(ctx: &Ctx, reader: R, dry_run: bool, new_ids: bool) -> AppResult<RestoreReport> {
    let ns = ctx.ns_id();
    let (mut ar, manifest, mut data) = open(reader)?;
    let mut problems = Vec::new();
    let mut warnings = Vec::new();

    if let Some(m) = &manifest.migration {
        let known = <crate::migration::Migrator as sea_orm_migration::MigratorTrait>::migrations()
            .iter()
            .any(|x| x.name() == m);
        if !known {
            problems.push(format!(
                "záloha pochází z novější verze aplikace ({}, migrace {m}), nejprve aktualizujte",
                manifest.app_version
            ));
        }
    }
    check_references(&data, &mut problems);
    // attachment files in the archive are named by the original id
    let mut file_of: HashMap<Uuid, Uuid> = data.attachments.iter().map(|a| (a.id, a.id)).collect();
    if new_ids {
        file_of = remap(&mut data);
    } else {
        // the backup comes from this instance: fail right away, even for a dry run
        let found = id_conflicts(&ctx.db, ns, &data).await?;
        if !found.is_empty() {
            let tables: Vec<String> = found.iter().map(|(t, n)| format!("{t} {n}")).collect();
            return Err(AppError::Conflict(format!(
                "ID ze zálohy už patří jinému namespace ({}), záloha pochází z této instance; \
                 obnovte ji s novými ID",
                tables.join(", ")
            )));
        }
    }
    let devices = parents_first(std::mem::take(&mut data.devices));
    match devices {
        Some(d) => data.devices = d,
        None => problems.push("devices: cyklus v hierarchii zařízení".into()),
    }

    // attachment objects: present and intact?
    let missing: HashSet<Uuid> = manifest.missing_files.iter().copied().collect();
    let mut without_file = 0;
    for a in &data.attachments {
        match ar.read(&file_path(file_of[&a.id]))? {
            Some(bytes) if hex::encode(Sha256::digest(&bytes)) == a.sha256 => {}
            Some(_) => problems.push(format!(
                "příloha {} ({}): kontrolní součet nesouhlasí",
                a.id, a.file_name
            )),
            None => {
                if !missing.contains(&file_of[&a.id]) {
                    problems.push(format!("příloha {} ({}): soubor v archivu chybí", a.id, a.file_name));
                }
                without_file += 1;
            }
        }
    }
    if without_file > 0 {
        warnings.push(format!(
            "{without_file} příloh nemělo soubor už při zálohování, obnoví se jen jejich záznam"
        ));
    }
    if !data.attachments.is_empty() && ctx.storage.is_none() {
        problems.push("záloha obsahuje přílohy, ale úložiště S3 není nakonfigurováno".into());
    }

    // authors are kept by name; the link to a user account only when it exists here
    let users: HashSet<Uuid> = user::Entity::find()
        .filter(user::Column::NamespaceId.eq(ns))
        .all(&ctx.db)
        .await?
        .into_iter()
        .map(|u| u.id)
        .collect();
    let mut unlinked = 0;
    for uid in data
        .comments
        .iter_mut()
        .map(|c| &mut c.user_id)
        .chain(data.attachments.iter_mut().map(|a| &mut a.user_id))
    {
        if uid.is_some_and(|u| !users.contains(&u)) {
            *uid = None;
            unlinked += 1;
        }
    }
    if unlinked > 0 {
        warnings.push(format!(
            "{unlinked} komentářů a příloh ztratí odkaz na uživatelský účet (autor zůstane jménem)"
        ));
    }

    let mut report = RestoreReport {
        dry_run,
        source: manifest.clone(),
        restore: counts(&data),
        replace: current_counts(&ctx.db, ns).await?,
        new_ids,
        problems,
        warnings,
        restored: false,
    };
    if dry_run || !report.problems.is_empty() {
        return Ok(report);
    }

    // upload the files first; on any failure remove what was uploaded
    let mut uploaded: Vec<String> = Vec::new();
    let mut keys: HashMap<Uuid, String> = HashMap::new();
    if let Some(storage) = &ctx.storage {
        for a in &data.attachments {
            let key = storage.new_key(&ctx.ns.slug, a.device_id);
            if let Some(bytes) = ar.read(&file_path(file_of[&a.id]))? {
                if let Err(e) = storage.put(&key, bytes.into()).await {
                    storage.delete(&uploaded).await;
                    return Err(e);
                }
                uploaded.push(key.clone());
            }
            keys.insert(a.id, key);
        }
    }

    match replace(ctx, data, keys, &manifest, new_ids).await {
        Ok(old_keys) => {
            if let Some(storage) = &ctx.storage {
                storage.delete(&old_keys).await;
            }
            report.restored = true;
            Ok(report)
        }
        Err(e) => {
            if let Some(storage) = &ctx.storage {
                storage.delete(&uploaded).await;
            }
            Err(e)
        }
    }
}

/// The database part of a restore, in one transaction. Returns the object keys of the
/// replaced attachments.
async fn replace(
    ctx: &Ctx,
    d: Data,
    mut keys: HashMap<Uuid, String>,
    manifest: &Manifest,
    new_ids: bool,
) -> AppResult<Vec<String>> {
    let ns = ctx.ns_id();
    let txn = ctx.db.begin().await?;
    let old_keys: Vec<String> = attachment::Entity::find()
        .filter(attachment::Column::NamespaceId.eq(ns))
        .all(&txn)
        .await?
        .into_iter()
        .map(|a| a.storage_key)
        .collect();
    wipe(&txn, ns).await?;
    insert_all(&txn, d.customers.into_iter().map(|r| r.active(ns)).collect()).await?;
    insert_all(&txn, d.tags.into_iter().map(|r| r.active(ns)).collect()).await?;
    insert_all(&txn, d.counters.into_iter().map(|r| r.active(ns)).collect()).await?;
    insert_all(&txn, d.counter_values.into_iter().map(|r| r.active()).collect()).await?;
    insert_all(&txn, d.label_templates.into_iter().map(|r| r.active(ns)).collect()).await?;
    insert_all(&txn, d.device_types.into_iter().map(|r| r.active(ns)).collect()).await?;
    insert_all(&txn, d.device_type_parents.into_iter().map(|r| r.active()).collect()).await?;
    insert_all(&txn, d.device_type_templates.into_iter().map(|r| r.active()).collect()).await?;
    // parents first: each chunk only references rows inserted before it
    insert_all(&txn, d.devices.into_iter().map(|r| r.active(ns)).collect()).await?;
    insert_all(&txn, d.device_tags.into_iter().map(|r| r.active()).collect()).await?;
    insert_all(&txn, d.comments.into_iter().map(|r| r.active(ns)).collect()).await?;
    let attachments = d
        .attachments
        .into_iter()
        .map(|r| {
            let key = keys.remove(&r.id).unwrap_or_default();
            r.active(ns, key)
        })
        .collect();
    insert_all(&txn, attachments).await?;
    audit::record(
        &txn,
        ctx,
        "namespace",
        ns,
        "restore",
        None,
        Some(serde_json::json!({
            "source": manifest.namespace.slug,
            "source_name": manifest.namespace.name,
            "created_at": manifest.created_at,
            "created_by": manifest.created_by,
            "app_version": manifest.app_version,
            "counts": manifest.counts,
            "new_ids": new_ids,
        })),
    )
    .await?;
    txn.commit().await?;
    Ok(old_keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(id: u128, parent: Option<u128>) -> DeviceRow {
        let now = chrono::Utc::now().into();
        DeviceRow {
            id: Uuid::from_u128(id),
            number: format!("D{id}"),
            device_type_id: Uuid::nil(),
            parent_id: parent.map(Uuid::from_u128),
            customer_id: None,
            description: String::new(),
            params: serde_json::json!({}),
            created_at: now,
            updated_at: now,
            created_by: "t".into(),
            updated_by: "t".into(),
        }
    }

    #[test]
    fn parents_come_first() {
        let sorted = parents_first(vec![dev(3, Some(2)), dev(2, Some(1)), dev(1, None), dev(4, None)]).unwrap();
        let pos = |id: u128| sorted.iter().position(|d| d.id == Uuid::from_u128(id)).unwrap();
        assert!(pos(1) < pos(2) && pos(2) < pos(3));
        assert_eq!(sorted.len(), 4);
    }

    #[test]
    fn cycle_is_detected() {
        assert!(parents_first(vec![dev(1, Some(2)), dev(2, Some(1))]).is_none());
    }

    #[test]
    fn remap_keeps_references() {
        let mut d = Data {
            devices: vec![dev(1, None), dev(2, Some(1))],
            device_tags: vec![DeviceTagRow {
                device_id: Uuid::from_u128(2),
                tag_id: Uuid::from_u128(9),
            }],
            ..Default::default()
        };
        remap(&mut d);
        assert_ne!(d.devices[0].id, Uuid::from_u128(1));
        assert_eq!(d.devices[1].parent_id, Some(d.devices[0].id));
        assert_eq!(d.device_tags[0].device_id, d.devices[1].id);
        // not in the backup: left for check_references
        assert_eq!(d.device_tags[0].tag_id, Uuid::from_u128(9));
        assert_eq!(d.devices[0].device_type_id, Uuid::nil());
    }

    #[test]
    fn jsonl_round_trip() {
        let rows = vec![dev(1, None), dev(2, Some(1))];
        let back: Vec<DeviceRow> = parse_jsonl("x", &jsonl(&rows).unwrap()).unwrap();
        assert_eq!(back.len(), 2);
        assert_eq!(back[1].parent_id, Some(Uuid::from_u128(1)));
    }
}
