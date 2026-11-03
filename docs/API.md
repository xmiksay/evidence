# Evidence REST API

All endpoints are JSON (`application/json`) unless stated otherwise. IDs are UUIDv7 strings
(shortened to `"0196…07"` in the examples below), timestamps are RFC 3339 strings. The browser
authenticates with an HTTP-only session cookie `evidence_session` (the SPA sends
`credentials: "include"`, same origin); scripts and the MCP server use
personal access tokens (`Authorization: Bearer evd_…`, see *Tokens*).

## Errors

Every non-2xx response has the body

```json
{ "error": "validation", "message": "human readable", "fields": { "params.voltage": "required" } }
```

`error` is one of `unauthorized` (401), `mfa_required` (401), `forbidden` (403), `not_found` (404),
`validation` (422), `conflict` (409), `bad_request` (400), `internal` (500). `fields` is optional.

## Tenancy

Data lives in **namespaces** (full isolation, own users and IdPs). **The domain decides the
namespace**: every namespace has a `public_url` (e.g. `https://vyroba.acme.cz`, set with
`evidence ns create|set --url`), the UI lives at `/` and the API at `/api` of that domain.

- The request host is the `Host` header (`X-Forwarded-Host` with `EVIDENCE_TRUST_FORWARDED_HOST`).
- An unknown domain gets `404` on namespace endpoints.
- A session or token of another namespace gets `403`.
- The WebAuthn RP ID, the OIDC redirect URI and the `Secure` cookie flag derive from `public_url`.

### `GET /api/host` (public)
`{ "namespace": { "slug": "acme", "name": "ACME s.r.o." } }`, or `{ "namespace": null }` for an
unknown domain.

Roles: `viewer` (read), `editor` (+ devices, customers, tags), `admin` (+ everything else:
types, counters, templates, users, IdPs, settings).

## Auth

### `GET /api/auth/config` (public)
```json
{ "namespace": { "slug": "acme", "name": "ACME s.r.o." },
  "local_login": true,
  "idps": [ { "slug": "google", "name": "Google Workspace" } ] }
```

### `POST /api/auth/login` (public)
Body `{ "username": "jan", "password": "..." }` → `Session` (below). Sets the cookie.

### `GET /api/auth/oidc/{idp_slug}/start` (public)
Browser navigation (not fetch). `302` to the IdP. The IdP returns to
`GET /api/auth/oidc/callback`, which sets the cookie and redirects to `/` – or to
`/login?step=mfa` when MFA is still needed, or `/login?error=<message>`.

### `GET /api/auth/me`
`401` without a session, otherwise `Session`:
```json
{ "state": "authenticated",           // | "mfa_required" | "mfa_setup_required"
  "namespace": { "slug": "acme", "name": "ACME s.r.o." },
  "user": { "id": "0196…01", "username": "jan", "display_name": "Jan", "email": "jan@x.cz", "role": "admin" },
  "mfa_methods": ["totp", "webauthn"] } // methods the user can use for the pending step
```
- `mfa_required` – the user must pass a second factor (endpoints below).
- `mfa_setup_required` – the login backend enforces MFA but the user has none; only the
  `/api/account/totp/*` and `/api/account/webauthn/register/*` endpoints work. Completing an
  enrollment upgrades the session to `authenticated`.

### `POST /api/auth/mfa/totp`
Body `{ "code": "123456" }` (a recovery code is accepted too) → `Session`.

### `POST /api/auth/mfa/webauthn/start` → WebAuthn `PublicKeyCredentialRequestOptions` wrapper
`{ "publicKey": { ... } }` (base64url-encoded binary fields, webauthn-rs format).

### `POST /api/auth/mfa/webauthn/finish`
Body: the `PublicKeyCredential` JSON (base64url fields) → `Session`.

### `POST /api/auth/logout` → `204`

## Account (current user)

| Method | Path | Body | Result |
|---|---|---|---|
| GET | `/api/account` | – | `{ user, has_password, totp_enabled, passkeys: [{id,name,created_at,last_used_at}] }` |
| POST | `/api/account/password` | `{ current, new }` | `204` |
| POST | `/api/account/totp/setup` | – | `{ secret, otpauth_url, qr_svg }` |
| POST | `/api/account/totp/confirm` | `{ code }` | `{ recovery_codes: [..] }` |
| DELETE | `/api/account/totp` | – | `204` |
| POST | `/api/account/webauthn/register/start` | `{ name }` | `{ publicKey: {...} }` (creation options) |
| POST | `/api/account/webauthn/register/finish` | PublicKeyCredential JSON | passkey `{id,name,created_at,last_used_at}` |
| DELETE | `/api/account/webauthn/{id}` | – | `204` |

## Tokens (personal access tokens)

`Token`: `{ id, name, scope: "read" | "write", prefix: "evd_ab12cd", created_at, expires_at, last_used_at }`

A token acts as its user (same role); `read` tokens cannot write at all, `write` tokens never
exceed the user's role. Tokens work on all data endpoints and on `/mcp`, not on `/api/auth/*`
and `/api/account/*` – tokens are managed only with a browser session.

| Method | Path | Body | Result |
|---|---|---|---|
| GET | `/api/account/tokens` | – | `[Token]` |
| POST | `/api/account/tokens` | `{ name, scope, expires_in_days?: number \| null }` | `{ token: Token, secret: "evd_…" }` – the secret is shown only once |
| DELETE | `/api/account/tokens/{id}` | – | `204` |
| GET | `/api/tokens` (admin) | – | `[Token & { user: { id, username } }]` |
| DELETE | `/api/tokens/{id}` (admin) | – | `204` |

CLI: `evidence token --ns acme create --user jan --name mcp --scope write --days 90`.

## MCP server

`POST /mcp` – [Model Context Protocol](https://modelcontextprotocol.io) over Streamable HTTP
(stateless, JSON responses), authenticated with `Authorization: Bearer <token>`.
Tools: `search_devices`, `get_device`, `device_tree`, `device_history`, `parent_candidates`,
`create_device`, `update_device` (write, `new_number` overrides the number), `list_device_types` (with pattern, counter and next number), `preview_number` (by type),
`list_customers` (simplified, read-only), `list_tags`, `create_tag` (write),
`list_comments`, `add_comment` (write), `list_attachments` (metadata only – file content is
not transferred over MCP; download `url` via REST with the same token).
Devices are addressed by number, types/customers by code, tags by name.

Connecting a client (the token is a personal access token, `read` is enough for a read-only assistant):

- **claude.ai** (web, desktop and mobile apps): *Settings → Connectors → Add custom connector*,
  URL `https://<namespace domain>/mcp`, the token as the Bearer token. claude.ai connects from
  Anthropic's servers, so the domain must be reachable from the internet.
- **Claude Code**: `claude mcp add --transport http evidence https://<domain>/mcp --header "Authorization: Bearer evd_…"`.
- **HTTP clients with JSON config** (Cursor, VS Code with `servers` instead of `mcpServers`):
  `{ "mcpServers": { "evidence": { "type": "http", "url": "https://<domain>/mcp", "headers": { "Authorization": "Bearer evd_…" } } } }`.
- **stdio-only clients**: bridge with `npx -y mcp-remote https://<domain>/mcp --header "Authorization: Bearer evd_…"`.

The UI shows the same instructions with the domain filled in under *Account → API tokens*.

## Customers (editor write)

`Customer`:
```json
{ "id": "0196…01", "code": "ACME", "name": "ACME s.r.o.", "ico": "12345678", "dic": "CZ12345678",
  "address": "Hlavní 1\n110 00 Praha", "contact_person": "Jan Novák", "email": "…", "phone": "…",
  "note": "", "active": true, "device_count": 12, "created_at": "…", "updated_at": "…" }
```
`code` is short (`A-Z a-z 0-9 _ -`), unique in the namespace and is what `{CUST}` puts into
numbers. `CustomerRef`: `{ id, code, name }`.

- `GET /api/customers?q=&active=true` (`q` searches code, name, IČO) → `[Customer]`
- `POST`, `GET|PUT|DELETE /customers/{id}` – write body = `Customer` without `id`,
  `device_count` and timestamps. Delete → `409` while devices reference it.

## Tags (editor write)

`Tag`: `{ id, name, color: "#rrggbb", device_count }`

`GET /api/tags`, `POST` `{ name, color }`, `GET|PUT|DELETE /tags/{id}`
(delete removes the tag from all devices).

## Counters (admin write)

`Counter`:
```json
{ "id": "0196…01", "name": "global", "reset_yearly": true, "reset_per_customer": true,
  "values": [ { "year": 2026, "customer": CustomerRef | null, "value": 41 } ],
  "device_types": [ { "id": "0196…01", "code": "PLC", "name": "…" } ],
  "created_at": "…" }
```
A counter supplies `{seq}` to the number patterns of device types; types sharing a counter get one
sequence (A001, B002, A003). It restarts from 1 per year (`reset_yearly`), per customer
(`reset_per_customer`) or per customer and year (both). In `values`, `year` is `0` / `customer`
is `null` when that reset is off; `value` is the last issued number.

- `GET /api/counters`, `POST` `{ name, reset_yearly, reset_per_customer }`,
  `GET|PUT|DELETE /counters/{id}`. Delete fails with `409` while a device type uses it; `PUT`
  fails with `422` when a pattern of a type on the counter lacks the year / `{CUST}` it needs.
- `PUT /counters/{id}/value` `{ year, customer_id, value }` → `Counter` – overrides the last issued
  number of one period; `value: 0` resets it (the next device gets `{seq}` 1). `year` is required
  for a yearly counter, `customer_id` for a per-customer one; both are ignored otherwise. `422` on
  `year` / `customer_id` / `value` (negative). A lower value may lead to `409` on the next device
  create when that number already exists.
- `GET /counters/{id}/preview?pattern=&customer_id=` → `{ next: "ACME-2026-004" }` – the next
  number of an (unsaved) pattern on the counter; nothing is consumed.

## Label templates (admin write)

`Template`: `{ id, name, format: "svg" | "html", body, width_mm, height_mm, created_at, updated_at }`

- `GET /api/templates`, `POST`, `GET|PUT|DELETE /templates/{id}`
- `POST /templates/preview` `{ format, body, device_id?, width_mm?, height_mm? }` → rendered
  output; without `device_id` the template gets sample data
  (`image/svg+xml` or `text/html`), `422` with message on template errors.

Templates are MiniJinja. Context: `device` (Device incl. `params`, `device_type`, `parent`,
`customer`, `tags`, `ancestors`, `children`), `customer` (full `Customer` or null), `namespace`,
`now`. Filters/functions:
`{{ device.number | qr }}` → inline `<svg>` QR code, `{{ src | mermaid }}` → inline SVG of a
mermaid diagram, `{{ device_graph() }}` → mermaid source of the device tree.

## Device types (admin write)

`DeviceType`:
```json
{ "id": "0196…01", "code": "PLC", "name": "Řídicí jednotka", "description": "",
  "number_pattern": "A{YYYY}{seq:03}", "counter_id": "0196…03",
  "counter": { "id": "0196…03", "name": "global", "reset_yearly": false, "reset_per_customer": false },
  "requires_customer": false,
  "params": [ { "key": "voltage", "label": "Napětí", "type": "number", "required": true,
                "default": 24, "options": null, "unit": "V", "description": "" } ],
  "allowed_parent_type_ids": ["0196…02", "0196…05"],
  "template_ids": ["0196…01", "0196…04"], "default_template_id": "0196…01",
  "created_at": "...", "updated_at": "..." }
```
Param `type`: `text | number | integer | bool | date | enum` (`enum` needs `options: [string]`,
`date` is `YYYY-MM-DD`). `allowed_parent_type_ids = []` means devices of this type are always roots.

Pattern placeholders: `{seq}`, `{seq:N}` (zero-padded to N), `{YYYY}`, `{YY}`, `{MM}`, `{DD}`,
`{CUST}` (customer code). Example: `{CUST}-{YYYY}-{seq:03}` → `ACME-2026-001`.
A yearly counter needs `{YYYY}`/`{YY}` and a per-customer counter needs `{CUST}` in the pattern
(otherwise numbers would repeat); two types with the same pattern must share the counter.
`requires_customer` = the pattern contains `{CUST}` or the counter resets per customer; devices of
such a type must have a customer.

- `GET /api/device-types`, `GET|DELETE /device-types/{id}` (delete → `409` while devices exist)
- `POST`, `PUT /device-types/{id}` – body is `DeviceType` without `id`, `counter`,
  `requires_customer` and timestamps, plus `counter_id: null` with optional
  `counter_reset_yearly` / `counter_reset_per_customer` to create a new counter named after the type.
- `GET /device-types/{id}/next-number?customer_id=` → `{ next: "A2026005" }` (nothing is consumed;
  without `customer_id` a type that requires one previews with `{CUST}` left in).

## Devices (editor write)

`DeviceRef`: `{ id, number, description, device_type: { id, code, name } }`

`Device`:
```json
{ "id": "0196…10", "number": "A2026001", "device_type": { "id": "0196…01", "code": "PLC", "name": "..." },
  "parent": DeviceRef | null, "description": "...",
  "customer": CustomerRef | null, "tags": [ { "id": "0196…01", "name": "servis", "color": "#e11d48" } ],
  "params": { "voltage": 24 },
  "ancestors": [DeviceRef],   // root first, only in detail
  "children": [DeviceRef],    // only in detail
  "created_at": "...", "updated_at": "...", "created_by": "jan", "updated_by": "jan" }
```

- `GET /api/devices?q=&type_id=&parent_id=&customer_id=&tag_id=&root=true&page=1&per_page=50`
  → `{ items: [Device], total }` (`q` searches number + description).
- `POST /devices` `{ device_type_id, parent_id?, customer_id?, tag_ids?, description, params }`
  → `Device` (number allocated from the type's pattern and counter; params validated + defaults applied).
  `customer_id` **omitted** = take the parent's customer, `null` = no customer. Required when the
  type `requires_customer`.
- `GET /devices/{id}` → `Device` with `ancestors` and `children`.
- `PUT /devices/{id}` `{ number?, parent_id, customer_id, tag_ids?, description, params }` → `Device`
  (`tag_ids` / `number` omitted = keep). `number` overrides the allocated number (the counter is
  not touched) → `422` on `number` when empty or taken by another device. The customer cannot change when the type `requires_customer`
  (it is part of the number) → `422` on `customer_id`.
- `DELETE /devices/{id}` → `204` (`409` if it has children).
- `GET /devices/parent-candidates?type_id=&device_id=&q=` → `[DeviceRef]` — devices allowed as
  parent for a device of `type_id` (excludes `device_id` and its descendants).
- `GET /devices/{id}/label?template_id=` → rendered label (default template of the type).
- `GET /devices/{id}/graph.svg?scope=subtree|tree` → `image/svg+xml`; `graph.mmd` → mermaid source.
  `subtree` = ancestors + descendants, `tree` = whole tree from the root.
- `GET /devices/{id}/audit` → `[AuditEntry]`.
- `POST /api/labels` `{ device_ids: [..] | filter: {..}, template_id? }` → `text/html` print sheet.

### Exports

Downloads carry `Content-Disposition: attachment; filename="<ns>-<what>-<YYYYMMDD-HHMM>.<ext>"`.

- `GET /api/devices/export.csv?<filters of GET /api/devices>&excel=true` → `text/csv`, every
  matching device (max. 50 000, no paging). Columns `number, type_code, type_name, description,
  customer_code, customer_name, parent_number, tags, created_at, created_by, updated_at,
  updated_by` + `param.<key>` for every parameter of the exported types. Default: comma
  separated UTF-8; `excel=true`: semicolons + UTF-8 BOM (Excel with a Czech locale).
- `POST /api/labels/zip` `{ device_ids: [..] | filter: {..}, template_id?, dpi?: 203 }` → `application/zip`
  with `<number>.svg` (or `.html`) per device and, for SVG labels, `png/<number>.png` – black &
  white, sized to the label at `dpi` (203 = 8 dots/mm of common thermal label printers such as
  Niimbot, Brother QL, Zebra; 300 for 300 dpi models).
- `POST /api/labels/pdf` `{ device_ids: [..] | filter: {..}, template_id?, layout?: "sheet" | "labels" }` →
  `application/pdf`, rendered by an [mdcast](https://github.com/xmiksay/mdcast) server
  (`EVIDENCE_MDCAST_URL`; `400` when not configured). `sheet` (default) = A4 pages with the
  labels as boxes with cut lines, `labels` = one label per page, page size = label size (label
  printers with a driver, print at 100 %). SVG templates only (`422` for HTML ones).

The label endpoints take either `device_ids` or `filter` with the filters of
`GET /api/devices` (`{ q, type_id, parent_id, customer_id, tag_id, root }`, `{}` = all devices);
`422` with neither. At most 1000 labels per request (a broader filter is a `422` on `filter`). The label size is the template's `width_mm`/`height_mm`,
else the size of the rendered SVG.
## Comments & attachments (any user writes)

Any user of the namespace (also `viewer`, but not a `read` token) may comment and upload.
The author edits/deletes their own comments and files, an admin any (`403` otherwise).
Attachment bytes are stored in S3 (`EVIDENCE_S3_*`) and always go through the API;
without a configured bucket the attachment endpoints answer `400`.

`Attachment`:
```json
{ "id": "0196…03", "device_id": "0196…10", "comment_id": "0196…07",   // null = attached to the device itself
  "user_id": "0196…02", "author": "jan", "file_name": "foto.jpg", "content_type": "image/jpeg",
  "size": 182044, "sha256": "…", "url": "/api/attachments/0196…03/content", "created_at": "..." }
```

`Comment` (`body` is markdown, `user_id` null for the CLI or a deleted user):
```json
{ "id": "0196…07", "device_id": "0196…10", "user_id": "0196…02", "author": "jan", "body": "**Revize** OK",
  "attachments": [Attachment], "created_at": "...", "updated_at": "..." }
```

- `GET /devices/{id}/comments` → `[Comment]` (oldest first, each with its attachments).
- `POST /devices/{id}/comments` `{ body }` → `Comment`.
- `GET|PUT|DELETE /comments/{id}` (`PUT` `{ body }`) – deleting a comment deletes its attachments.
- `GET /devices/{id}/attachments` → `[Attachment]` – all files of the device, including those of
  its comments.
- `POST /devices/{id}/attachments` `multipart/form-data`: one or more `file` parts, optional
  `comment_id` (only the comment's author or an admin) → `[Attachment]`. One request may be at
  most `EVIDENCE_MAX_UPLOAD_MB` (default 50 MiB) → `413`.
- `GET|DELETE /attachments/{id}` → `Attachment` / `204`.
- `GET /attachments/{id}/content[?download=1]` → the file. Images (except SVG), PDF, plain text,
  audio and video are served `inline`, everything else (and with `download=1`) as `attachment`;
  always with `X-Content-Type-Options: nosniff` and a sandboxing CSP.

Deleting a device deletes its comments and attachments (S3 objects best effort, failures logged).

## Audit

`AuditEntry`: `{ id, entity, entity_id, action: "create"|"update"|"delete"|"backup"|"restore", actor, before, after, at }`

`entity` is one of `device`, `comment`, `attachment`, `device_type`, `counter`, `customer`, `tag`, `template`,
`user`, `idp`,
`namespace` (settings, `backup`, `restore`). `actor` is the username, or `cli:<os user>` for CLI changes.

`GET /api/audit?entity=device&entity_id=&limit=100` (admin).

## Administration (admin)

- Settings: `GET|PUT /api/settings` `{ name, local_login_enabled, local_require_mfa }`;
  `GET` also returns the read-only `public_url`.
- Users: `GET|POST /users`, `GET|PUT|DELETE /users/{id}`.
  `User`: `{ id, username, email, display_name, role, active, has_password, totp_enabled,
  passkey_count, identities: [{ idp_id, idp_slug, subject }], created_at }`.
  `POST`/`PUT` body `{ username, email, display_name, role, active, password? }`.
  `POST /users/{id}/reset-mfa` → `204`.
- Identity providers: `GET|POST /idps`, `GET|PUT|DELETE /idps/{id}`.
  `Idp`: `{ id, slug, name, issuer_url, client_id, has_secret, scopes, username_claim,
  auto_provision, default_role, require_mfa, enabled }`; write body also accepts
  `client_secret` (write-only; omitted/null keeps the stored one).
  Redirect URI to register at the IdP: `{namespace origin}/api/auth/oidc/callback` (its own
  domain, or the default public URL).
- Backup & restore (admin, **browser session only**, tokens get `403`), see [BACKUP.md](BACKUP.md):
  `GET /api/admin/backup?with_audit=` → `application/zip`;
  `POST /api/admin/restore?dry_run=false&new_ids=true` (multipart `file`; without `dry_run=false`
  only checks) → `RestoreReport` `{ dry_run, source, restore, replace, new_ids, problems, warnings,
  restored }`. The restore **replaces** the namespace's data and keeps users, settings and the
  audit log. A backup whose ids already belong to another namespace fails with `409 conflict`
  (also for a dry run); `new_ids=true` gives every row a fresh id instead.
