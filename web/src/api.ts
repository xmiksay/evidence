// Typed client for the Evidence REST API (see docs/API.md).

// ---------- types ----------

/** Entity id: a UUID (v7) string. */
export type Id = string

export type Role = 'viewer' | 'editor' | 'admin'
export type SessionState = 'authenticated' | 'mfa_required' | 'mfa_setup_required'
export type MfaMethod = 'totp' | 'webauthn'

export interface NamespaceInfo {
  slug: string
  name: string
}

export interface SessionUser {
  id: Id
  username: string
  display_name: string
  email: string
  role: Role
}

export interface Session {
  state: SessionState
  namespace: NamespaceInfo
  user: SessionUser
  mfa_methods: MfaMethod[]
}

export interface AuthConfig {
  namespace: NamespaceInfo
  local_login: boolean
  idps: { slug: string; name: string }[]
}

export interface Passkey {
  id: Id
  name: string
  created_at: string
  last_used_at: string | null
}

export interface Account {
  user: SessionUser
  has_password: boolean
  totp_enabled: boolean
  passkeys: Passkey[]
}

export type TokenScope = 'read' | 'write'

/** Personal access token (Bearer auth for /api and /mcp). */
export interface Token {
  id: Id
  name: string
  scope: TokenScope
  /** Visible start of the secret, e.g. "evd_ab12cd". */
  prefix: string
  created_at: string
  expires_at: string | null
  last_used_at: string | null
}

export interface TokenWithUser extends Token {
  user: { id: Id; username: string }
}

export interface TokenCreate {
  name: string
  scope: TokenScope
  expires_in_days?: number | null
}

export interface TotpSetup {
  secret: string
  otpauth_url: string
  qr_svg: string
}

export interface CustomerRef {
  id: Id
  code: string
  name: string
}

export interface Customer extends CustomerRef {
  ico: string
  dic: string
  address: string
  contact_person: string
  email: string
  phone: string
  note: string
  active: boolean
  device_count: number
  created_at: string
  updated_at: string
}

export type CustomerWrite = Omit<Customer, 'id' | 'device_count' | 'created_at' | 'updated_at'>

export interface TagRef {
  id: Id
  name: string
  color: string
}

export interface Tag extends TagRef {
  device_count: number
}

export interface CounterValue {
  /** 0 when the counter does not reset yearly. */
  year: number
  /** null when the counter does not reset per customer. */
  customer: CustomerRef | null
  value: number
}

export interface Counter {
  id: Id
  name: string
  reset_yearly: boolean
  reset_per_customer: boolean
  values: CounterValue[]
  /** Device types numbered from this counter. */
  device_types: TypeRef[]
  created_at: string
}

export interface CounterValueWrite {
  /** Required for yearly counters, otherwise ignored. */
  year: number
  /** Required for per-customer counters, otherwise ignored. */
  customer_id: Id | null
  value: number
}

export interface CounterWrite {
  name: string
  reset_yearly: boolean
  reset_per_customer: boolean
}

export type TemplateFormat = 'svg' | 'html'
export type LabelPdfLayout = 'sheet' | 'labels'

export interface Template {
  id: Id
  name: string
  format: TemplateFormat
  body: string
  width_mm: number
  height_mm: number
  created_at: string
  updated_at: string
}

export type TemplateWrite = Pick<Template, 'name' | 'format' | 'body' | 'width_mm' | 'height_mm'>

export type ParamType = 'text' | 'number' | 'integer' | 'bool' | 'date' | 'enum'
export type ParamValue = string | number | boolean | null

export interface ParamDef {
  key: string
  label: string
  type: ParamType
  required: boolean
  default: ParamValue
  options: string[] | null
  unit: string
  description: string
}

export interface DeviceType {
  id: Id
  code: string
  name: string
  description: string
  /** Pattern of device numbers, e.g. `A{YYYY}{seq:03}`. */
  number_pattern: string
  counter_id: Id
  counter: CounterRef
  /** Derived from the pattern and the counter (read-only). */
  requires_customer: boolean
  params: ParamDef[]
  allowed_parent_type_ids: Id[]
  template_ids: Id[]
  default_template_id: Id | null
  created_at: string
  updated_at: string
}

export interface CounterRef {
  id: Id
  name: string
  reset_yearly: boolean
  reset_per_customer: boolean
}

export type DeviceTypeWrite = Omit<
  DeviceType,
  'id' | 'counter_id' | 'counter' | 'requires_customer' | 'created_at' | 'updated_at'
> & {
  /** null = a new counter named after the type, with the resets below. */
  counter_id: Id | null
  counter_reset_yearly?: boolean
  counter_reset_per_customer?: boolean
}

export interface TypeRef {
  id: Id
  code: string
  name: string
}

export interface DeviceRef {
  id: Id
  number: string
  description: string
  device_type: TypeRef
}

export interface Device {
  id: Id
  number: string
  device_type: TypeRef
  parent: DeviceRef | null
  description: string
  customer: CustomerRef | null
  tags: TagRef[]
  params: Record<string, ParamValue>
  ancestors?: DeviceRef[]
  children?: DeviceRef[]
  created_at: string
  updated_at: string
  created_by: string
  updated_by: string
}

export interface DeviceCreate {
  device_type_id: Id
  parent_id?: Id | null
  /** Omitted = inherit the parent's customer, null = none. */
  customer_id?: Id | null
  tag_ids?: Id[]
  description: string
  params: Record<string, ParamValue>
}

export interface DeviceUpdate {
  /** Omitted = keep; otherwise overrides the number (must stay unique). */
  number?: string
  parent_id: Id | null
  customer_id: Id | null
  /** Omitted = keep. */
  tag_ids?: Id[]
  description: string
  params: Record<string, ParamValue>
}

export interface DeviceQuery {
  q?: string
  type_id?: Id | null
  parent_id?: Id | null
  customer_id?: Id | null
  tag_id?: Id | null
  root?: boolean
  page?: number
  per_page?: number
}

/** Filters of the device list (without paging). */
export type DeviceFilter = Omit<DeviceQuery, 'page' | 'per_page'>

/** Devices to make labels for: explicit ids, or all matching the list filters (max. 1000). */
export type LabelTarget = { device_ids: Id[] } | { filter: DeviceFilter }

export interface Page<T> {
  items: T[]
  total: number
}

export interface Attachment {
  id: Id
  device_id: Id
  /** null = attached to the device itself. */
  comment_id: Id | null
  /** null for the CLI or a deleted user. */
  user_id: Id | null
  author: string
  file_name: string
  content_type: string
  size: number
  sha256: string
  /** Download URL (`?download=1` forces saving instead of showing inline). */
  url: string
  created_at: string
}

export interface Comment {
  id: Id
  device_id: Id
  user_id: Id | null
  author: string
  /** Markdown. */
  body: string
  attachments: Attachment[]
  created_at: string
  updated_at: string
}

export interface AuditEntry {
  id: Id
  entity: string
  entity_id: Id
  action: 'create' | 'update' | 'delete' | 'backup' | 'restore'
  actor: string
  before: unknown
  after: unknown
  at: string
}

/** `manifest.json` of a namespace backup. */
export interface BackupManifest {
  format: string
  format_version: number
  app_version: string
  migration: string | null
  namespace: { slug: string; name: string; public_url: string }
  created_at: string
  created_by: string
  counts: Record<string, number>
  with_audit: boolean
  missing_files: Id[]
}

/** Result of checking (and with `dry_run=false` applying) a backup. */
export interface RestoreReport {
  dry_run: boolean
  source: BackupManifest
  /** Rows the restore inserts, per table. */
  restore: Record<string, number>
  /** Rows of this namespace the restore deletes, per table. */
  replace: Record<string, number>
  /** The rows got fresh ids instead of the backup's. */
  new_ids: boolean
  /** Anything here blocks the restore. */
  problems: string[]
  warnings: string[]
  restored: boolean
}

export interface Settings {
  name: string
  local_login_enabled: boolean
  local_require_mfa: boolean
  /** Own domain of the namespace (read-only, set via CLI). */
  public_url?: string | null
}

export interface UserIdentity {
  idp_id: Id
  idp_slug: string
  subject: string
}

export interface User {
  id: Id
  username: string
  email: string
  display_name: string
  role: Role
  active: boolean
  has_password: boolean
  totp_enabled: boolean
  passkey_count: number
  identities: UserIdentity[]
  created_at: string
}

export interface UserWrite {
  username: string
  email: string
  display_name: string
  role: Role
  active: boolean
  password?: string
}

export interface Idp {
  id: Id
  slug: string
  name: string
  issuer_url: string
  client_id: string
  has_secret: boolean
  scopes: string
  username_claim: string
  auto_provision: boolean
  default_role: Role
  require_mfa: boolean
  enabled: boolean
}

export type IdpWrite = Omit<Idp, 'id' | 'has_secret'> & { client_secret?: string | null }

// ---------- errors ----------

export type ErrorCode =
  | 'unauthorized'
  | 'mfa_required'
  | 'forbidden'
  | 'not_found'
  | 'validation'
  | 'conflict'
  | 'bad_request'
  | 'internal'
  | 'network'

export class ApiError extends Error {
  readonly status: number
  readonly code: ErrorCode
  readonly fields: Record<string, string>

  constructor(status: number, code: ErrorCode, message: string, fields?: Record<string, string>) {
    super(message)
    this.name = 'ApiError'
    this.status = status
    this.code = code
    this.fields = fields ?? {}
  }

  field(key: string): string | undefined {
    return this.fields[key]
  }
}

/** Normalises anything thrown into an ApiError (for display). */
export function toApiError(e: unknown): ApiError {
  if (e instanceof ApiError) return e
  if (e instanceof Error) return new ApiError(0, 'network', e.message)
  return new ApiError(0, 'network', String(e))
}

const DEFAULT_MESSAGES: Record<number, string> = {
  400: 'Neplatný požadavek',
  401: 'Nejste přihlášeni',
  403: 'Nedostatečná oprávnění',
  404: 'Nenalezeno',
  409: 'Konflikt',
  413: 'Soubory jsou příliš velké',
  422: 'Neplatná data',
  500: 'Chyba serveru',
}

// ---------- low level ----------

let unauthorizedHandler: ((e: ApiError) => void) | null = null

/** Called when a non-auth endpoint answers 401 (expired session). */
export function setUnauthorizedHandler(fn: (e: ApiError) => void) {
  unauthorizedHandler = fn
}

type Query = Record<string, string | number | boolean | null | undefined>

function withQuery(path: string, query?: Query): string {
  if (!query) return path
  const sp = new URLSearchParams()
  for (const [k, v] of Object.entries(query)) {
    if (v === undefined || v === null || v === '') continue
    sp.set(k, String(v))
  }
  const s = sp.toString()
  return s ? `${path}?${s}` : path
}

async function raw(method: string, path: string, body?: unknown): Promise<Response> {
  let res: Response
  try {
    // FormData sets its own multipart content type (with the boundary)
    const form = body instanceof FormData
    res = await fetch(path, {
      method,
      credentials: 'include',
      headers:
        body !== undefined && !form
          ? { 'Content-Type': 'application/json', Accept: 'application/json' }
          : { Accept: 'application/json' },
      body: form ? body : body !== undefined ? JSON.stringify(body) : undefined,
    })
  } catch (e) {
    throw new ApiError(0, 'network', 'Server je nedostupný: ' + (e instanceof Error ? e.message : String(e)))
  }
  if (!res.ok) {
    let code: ErrorCode = 'internal'
    let message = DEFAULT_MESSAGES[res.status] ?? `HTTP ${res.status}`
    let fields: Record<string, string> | undefined
    try {
      const text = await res.text()
      if (text) {
        try {
          const j = JSON.parse(text) as { error?: ErrorCode; message?: string; fields?: Record<string, string> }
          if (j.error) code = j.error
          if (j.message) message = j.message
          if (j.fields) fields = j.fields
        } catch {
          message = text.slice(0, 500)
        }
      }
    } catch {
      /* ignore body read errors */
    }
    // the body limit answers with plain text
    if (res.status === 413) message = DEFAULT_MESSAGES[413]!
    if (code === 'internal' && res.status !== 500) {
      code = (
        { 400: 'bad_request', 401: 'unauthorized', 403: 'forbidden', 404: 'not_found', 409: 'conflict', 413: 'bad_request', 422: 'validation' } as Record<
          number,
          ErrorCode
        >
      )[res.status] ?? 'internal'
    }
    const err = new ApiError(res.status, code, message, fields)
    if (res.status === 401 && unauthorizedHandler && !path.includes('/auth/') && !path.startsWith('/api/account')) {
      unauthorizedHandler(err)
    }
    throw err
  }
  return res
}

async function json<T>(method: string, path: string, body?: unknown): Promise<T> {
  const res = await raw(method, path, body)
  if (res.status === 204) return undefined as T
  const text = await res.text()
  return (text ? JSON.parse(text) : undefined) as T
}

async function text(method: string, path: string, body?: unknown): Promise<string> {
  const res = await raw(method, path, body)
  return res.text()
}

/** A file download: the body plus the file name from `Content-Disposition`. */
export interface Download {
  blob: Blob
  filename: string
}

async function file(method: string, path: string, body?: unknown): Promise<Download> {
  const res = await raw(method, path, body)
  const cd = res.headers.get('Content-Disposition') ?? ''
  const filename = /filename="([^"]+)"/.exec(cd)?.[1] ?? 'export'
  return { blob: await res.blob(), filename }
}

const get = <T>(p: string) => json<T>('GET', p)
const post = <T>(p: string, b?: unknown) => json<T>('POST', p, b ?? {})
const put = <T>(p: string, b: unknown) => json<T>('PUT', p, b)
const del = (p: string) => json<void>('DELETE', p)

const enc = encodeURIComponent

// ---------- endpoints ----------

export const auth = {
  /** Namespace owning the current domain (null on the shared host). */
  host: () => get<{ namespace: NamespaceInfo | null }>('/api/host'),
  /** 404 = the current domain has no namespace configured. */
  config: () => get<AuthConfig>('/api/auth/config'),
  login: (username: string, password: string) => post<Session>('/api/auth/login', { username, password }),
  oidcStartUrl: (idp: string) => `/api/auth/oidc/${enc(idp)}/start`,
  me: () => get<Session>('/api/auth/me'),
  mfaTotp: (code: string) => post<Session>('/api/auth/mfa/totp', { code }),
  mfaWebauthnStart: () => post<{ publicKey: Record<string, unknown> }>('/api/auth/mfa/webauthn/start'),
  mfaWebauthnFinish: (credential: unknown) => post<Session>('/api/auth/mfa/webauthn/finish', credential),
  logout: () => post<void>('/api/auth/logout'),
}

export const account = {
  get: () => get<Account>('/api/account'),
  changePassword: (current: string, next: string) => post<void>('/api/account/password', { current, new: next }),
  totpSetup: () => post<TotpSetup>('/api/account/totp/setup'),
  totpConfirm: (code: string) => post<{ recovery_codes: string[] }>('/api/account/totp/confirm', { code }),
  totpDisable: () => del('/api/account/totp'),
  webauthnRegisterStart: (name: string) =>
    post<{ publicKey: Record<string, unknown> }>('/api/account/webauthn/register/start', { name }),
  webauthnRegisterFinish: (credential: unknown) => post<Passkey>('/api/account/webauthn/register/finish', credential),
  webauthnDelete: (id: Id) => del(`/api/account/webauthn/${id}`),
  tokens: () => get<Token[]>('/api/account/tokens'),
  createToken: (b: TokenCreate) => post<{ token: Token; secret: string }>('/api/account/tokens', b),
  deleteToken: (id: Id) => del(`/api/account/tokens/${id}`),
}

const base = '/api'

/** Data API of the namespace owning the current domain. */
export const api = {
  counters: {
    list: () => get<Counter[]>(`${base}/counters`),
    get: (id: Id) => get<Counter>(`${base}/counters/${id}`),
    create: (b: CounterWrite) => post<Counter>(`${base}/counters`, b),
    update: (id: Id, b: CounterWrite) => put<Counter>(`${base}/counters/${id}`, b),
    remove: (id: Id) => del(`${base}/counters/${id}`),
    /** Sets the last issued number of one period; 0 restarts it from 1. */
    setValue: (id: Id, b: CounterValueWrite) => put<Counter>(`${base}/counters/${id}/value`, b),
    /** Next number of `pattern` on the counter (nothing is consumed). */
    preview: (id: Id, pattern: string, customerId?: Id | null) =>
      get<{ next: string }>(withQuery(`${base}/counters/${id}/preview`, { pattern, customer_id: customerId })),
  },
  customers: {
    list: (q: { q?: string; active?: boolean } = {}) => get<Customer[]>(withQuery(`${base}/customers`, q)),
    get: (id: Id) => get<Customer>(`${base}/customers/${id}`),
    create: (b: CustomerWrite) => post<Customer>(`${base}/customers`, b),
    update: (id: Id, b: CustomerWrite) => put<Customer>(`${base}/customers/${id}`, b),
    remove: (id: Id) => del(`${base}/customers/${id}`),
  },
  tags: {
    list: () => get<Tag[]>(`${base}/tags`),
    get: (id: Id) => get<Tag>(`${base}/tags/${id}`),
    create: (b: { name: string; color: string }) => post<Tag>(`${base}/tags`, b),
    update: (id: Id, b: { name: string; color: string }) => put<Tag>(`${base}/tags/${id}`, b),
    remove: (id: Id) => del(`${base}/tags/${id}`),
  },
  templates: {
    list: () => get<Template[]>(`${base}/templates`),
    get: (id: Id) => get<Template>(`${base}/templates/${id}`),
    create: (b: TemplateWrite) => post<Template>(`${base}/templates`, b),
    update: (id: Id, b: TemplateWrite) => put<Template>(`${base}/templates/${id}`, b),
    remove: (id: Id) => del(`${base}/templates/${id}`),
    /** Without `device_id` the template is rendered with sample data. */
    preview: (b: {
      format: TemplateFormat
      body: string
      device_id?: Id | null
      width_mm?: number | null
      height_mm?: number | null
    }) =>
      text('POST', `${base}/templates/preview`, b),
  },
  types: {
    list: () => get<DeviceType[]>(`${base}/device-types`),
    get: (id: Id) => get<DeviceType>(`${base}/device-types/${id}`),
    create: (b: DeviceTypeWrite) => post<DeviceType>(`${base}/device-types`, b),
    update: (id: Id, b: DeviceTypeWrite) => put<DeviceType>(`${base}/device-types/${id}`, b),
    remove: (id: Id) => del(`${base}/device-types/${id}`),
    nextNumber: (id: Id, customerId?: Id | null) =>
      get<{ next: string }>(withQuery(`${base}/device-types/${id}/next-number`, { customer_id: customerId })),
  },
  devices: {
    list: (q: DeviceQuery) => get<Page<Device>>(withQuery(`${base}/devices`, { ...q })),
    get: (id: Id) => get<Device>(`${base}/devices/${id}`),
    create: (b: DeviceCreate) => post<Device>(`${base}/devices`, b),
    update: (id: Id, b: DeviceUpdate) => put<Device>(`${base}/devices/${id}`, b),
    remove: (id: Id) => del(`${base}/devices/${id}`),
    parentCandidates: (typeId: Id, deviceId: Id | null, q: string) =>
      get<DeviceRef[]>(
        withQuery(`${base}/devices/parent-candidates`, { type_id: typeId, device_id: deviceId, q }),
      ),
    labelUrl: (id: Id, templateId?: Id | null) =>
      withQuery(`${base}/devices/${id}/label`, { template_id: templateId }),
    graphSvgUrl: (id: Id, scope: 'subtree' | 'tree') => withQuery(`${base}/devices/${id}/graph.svg`, { scope }),
    graphMmdUrl: (id: Id, scope: 'subtree' | 'tree') => withQuery(`${base}/devices/${id}/graph.mmd`, { scope }),
    audit: (id: Id) => get<AuditEntry[]>(`${base}/devices/${id}/audit`),
    /** Devices matching the list filters as CSV (`excel`: semicolons + BOM). */
    exportCsv: (q: DeviceFilter, excel: boolean) =>
      file('GET', withQuery(`${base}/devices/export.csv`, { ...q, excel: excel || undefined })),
    comments: (id: Id) => get<Comment[]>(`${base}/devices/${id}/comments`),
    addComment: (id: Id, body: string) => post<Comment>(`${base}/devices/${id}/comments`, { body }),
    /** All attachments of the device, including those of its comments. */
    attachments: (id: Id) => get<Attachment[]>(`${base}/devices/${id}/attachments`),
    upload: (id: Id, files: File[], commentId?: Id | null) => {
      const fd = new FormData()
      if (commentId) fd.append('comment_id', String(commentId))
      for (const f of files) fd.append('file', f, f.name)
      return json<Attachment[]>('POST', `${base}/devices/${id}/attachments`, fd)
    },
  },
  comments: {
    update: (id: Id, body: string) => put<Comment>(`${base}/comments/${id}`, { body }),
    /** Deletes the comment together with its attachments. */
    remove: (id: Id) => del(`${base}/comments/${id}`),
  },
  attachments: {
    remove: (id: Id) => del(`${base}/attachments/${id}`),
  },
  /** Printable HTML sheet. */
  labels: (target: LabelTarget, templateId?: Id | null) =>
    text('POST', `${base}/labels`, { ...target, template_id: templateId ?? undefined }),
  /** Labels as SVG/HTML + PNG for label printers, zipped. */
  labelsZip: (target: LabelTarget, templateId?: Id | null, dpi?: number) =>
    file('POST', `${base}/labels/zip`, { ...target, template_id: templateId ?? undefined, dpi }),
  /** Labels as PDF: `sheet` = A4 with boxes, `labels` = one label per page. */
  labelsPdf: (target: LabelTarget, templateId: Id | null | undefined, layout: LabelPdfLayout) =>
    file('POST', `${base}/labels/pdf`, { ...target, template_id: templateId ?? undefined, layout }),
  audit: (q: { entity?: string; entity_id?: Id | null; limit?: number }) =>
    get<AuditEntry[]>(withQuery(`${base}/audit`, q)),
  backup: {
    /** Plain link: the browser streams the zip straight to disk. */
    downloadUrl: (withAudit: boolean) => withQuery(`${base}/admin/backup`, { with_audit: withAudit || undefined }),
    /**
     * `dryRun` only checks the backup; otherwise the namespace's data is replaced. `newIds`
     * gives every row a fresh id (a backup whose ids another namespace uses fails with 409).
     */
    restore: (file: File, dryRun: boolean, newIds: boolean) => {
      const fd = new FormData()
      fd.append('file', file, file.name)
      return json<RestoreReport>(
        'POST',
        withQuery(`${base}/admin/restore`, { dry_run: dryRun, new_ids: newIds || undefined }),
        fd,
      )
    },
  },
  settings: {
    get: () => get<Settings>(`${base}/settings`),
    update: (b: Settings) => put<Settings>(`${base}/settings`, b),
  },
  users: {
    list: () => get<User[]>(`${base}/users`),
    get: (id: Id) => get<User>(`${base}/users/${id}`),
    create: (b: UserWrite) => post<User>(`${base}/users`, b),
    update: (id: Id, b: UserWrite) => put<User>(`${base}/users/${id}`, b),
    remove: (id: Id) => del(`${base}/users/${id}`),
    resetMfa: (id: Id) => post<void>(`${base}/users/${id}/reset-mfa`),
  },
  /** All tokens in the namespace (admin). */
  tokens: {
    list: () => get<TokenWithUser[]>(`${base}/tokens`),
    revoke: (id: Id) => del(`${base}/tokens/${id}`),
  },
  idps: {
    list: () => get<Idp[]>(`${base}/idps`),
    get: (id: Id) => get<Idp>(`${base}/idps/${id}`),
    create: (b: IdpWrite) => post<Idp>(`${base}/idps`, b),
    update: (id: Id, b: IdpWrite) => put<Idp>(`${base}/idps/${id}`, b),
    remove: (id: Id) => del(`${base}/idps/${id}`),
  },
}
