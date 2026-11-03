# Namespace backup & restore

An admin can download a backup of a namespace's data and restore it into the same or another
namespace, on the same instance or a different one. Uses: disaster recovery, moving to another
server, going back to an earlier state.

## What is included

| Included | Not included |
|---|---|
| customers, tags, counters **with their current values**, label templates, device types (+ allowed parents, templates), devices (+ tags), comments, attachments (metadata + files) | users, identity providers, passwords, TOTP, passkeys, sessions, tokens, namespace settings |
| the audit log, only with `--with-audit` / *Přiložit audit log* (archive only) | |

Comment and attachment authors are kept by name (`author`). The link to a user account
(`user_id`) is kept only when a user with that id exists in the target namespace. Otherwise it
becomes `null`, and the report says so.

## Archive format (v1)

One `.zip`:

```
manifest.json                     see below
data/customers.jsonl              one JSON object per line, original UUIDs as `id`
data/tags.jsonl
data/counters.jsonl
data/counter_values.jsonl         numbering continues where it stopped
data/label_templates.jsonl
data/device_types.jsonl
data/device_type_parents.jsonl
data/device_type_templates.jsonl
data/devices.jsonl
data/device_tags.jsonl
data/comments.jsonl
data/attachments.jsonl            metadata incl. sha256 of the file (no S3 key)
files/<attachment id>             attachment contents (stored, not compressed)
audit.jsonl                       only with --with-audit; never restored
```

`manifest.json`:

```json
{
  "format": "evidence-backup", "format_version": 1,
  "app_version": "2026.11.1", "migration": "m20261103_000003_audit_backup",
  "namespace": { "slug": "acme", "name": "ACME s.r.o.", "public_url": "https://vyroba.acme.cz" },
  "created_at": "2026-11-03T10:00:00Z", "created_by": "jan",
  "counts": { "devices": 1250, "…": 0 },
  "checksums": { "data/devices.jsonl": "<sha256>", "…": "…" },
  "with_audit": false,
  "missing_files": []
}
```

Rows are explicit DTOs: every column except `namespace_id`. Timestamps are RFC 3339. Rows are
ordered by id. A backup taken right after a restore therefore has byte-identical `data/` files.
`missing_files` lists attachments whose object was missing in S3 at export time. Their rows are
restored without a file.

Compatibility: `format_version` is bumped on breaking changes, and a newer version is
rejected. A backup whose `migration` is unknown to the running version (taken by a newer
release) is rejected too. Update the application first.

## Export

The database is read in one `REPEATABLE READ, READ ONLY` transaction, so the snapshot is
consistent. The attachment objects are streamed from S3 into the zip afterwards. The zip is
written to a temporary file (the REST endpoint streams it from there), never held in memory.
An audit entry `namespace` / `backup` records who exported it.

## Restore

Restore **replaces** the target namespace's data with the backup and keeps the original UUIDs.
Users, IdPs, settings, sessions, tokens and the audit log are not touched.

With **new ids** (`--new-ids`, `new_ids=true`, *Přidělit nová ID*) every row gets a fresh UUIDv7
and all references between the rows are rewritten. This is how a namespace is copied on the
same instance (e.g. a test copy next to production). User ids are not remapped, comment and
attachment authors are linked as described above.

0. **Id collision**: without new ids, the backup's ids must not belong to another namespace of
   this instance. Otherwise the restore fails right away with `409 conflict` (a dry run too) and
   the error suggests restoring with new ids.

1. Checks (the report of a dry run):
   - format, version and SHA-256 of every data file and attachment file
   - references between the rows of the backup, and no cycles in the device hierarchy
   - S3 is configured when the backup has attachments
2. Attachment files are uploaded under the target namespace's prefix **before** the database
   transaction. They are deleted again when anything fails. The archive's `files/` stay named by
   the original ids.
3. One transaction deletes the namespace's data and inserts the backup's rows (devices parents
   first), then records an audit entry `namespace` / `restore` with the source manifest.
4. After the commit, the replaced attachment objects are deleted from S3.

## Interfaces

- CLI:
  - `evidence ns export <slug> -o backup.zip [--with-audit]`
  - `evidence ns import <slug> backup.zip [--dry-run] [--yes] [--new-ids]`. Without `--yes` it only checks
    and prints the report. Create the target namespace first with `evidence ns create`.
- REST (admin, **browser session only**, personal access tokens get `403`):
  - `GET /api/admin/backup?with_audit=true` → `application/zip`
  - `POST /api/admin/restore?dry_run=false[&new_ids=true]`, multipart `file` → `RestoreReport` (without
    `dry_run=false` it only checks)
    (size limit `EVIDENCE_MAX_RESTORE_MB`, default 2048; larger backups go through the CLI)
- UI: Admin → **Záloha**. Download, then restore: check the backup first, confirm, then restore. A collision
suggests ticking *Přidělit nová ID*.

`RestoreReport`: `{ dry_run, source: Manifest, restore: {table: rows}, replace: {table: rows},
new_ids, problems: [string], warnings: [string], restored }`. Problems block the restore. `restored` is
`true` once the data was replaced.
