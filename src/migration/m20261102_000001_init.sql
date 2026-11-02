-- Tenancy -------------------------------------------------------------------

CREATE TABLE namespaces (
    id                  BIGSERIAL PRIMARY KEY,
    slug                TEXT NOT NULL UNIQUE CHECK (slug ~ '^[a-z0-9][a-z0-9-]*$'),
    name                TEXT NOT NULL,
    local_login_enabled BOOLEAN NOT NULL DEFAULT TRUE,
    local_require_mfa   BOOLEAN NOT NULL DEFAULT FALSE,
    -- domain of the namespace, e.g. https://vyroba.acme.cz (origin only);
    -- the request host decides the namespace
    public_url          TEXT NOT NULL UNIQUE,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Users & authentication ------------------------------------------------------

CREATE TABLE users (
    id            BIGSERIAL PRIMARY KEY,
    namespace_id  BIGINT NOT NULL REFERENCES namespaces(id) ON DELETE CASCADE,
    username      TEXT NOT NULL,
    email         TEXT,
    display_name  TEXT NOT NULL DEFAULT '',
    password_hash TEXT,
    role          TEXT NOT NULL CHECK (role IN ('viewer', 'editor', 'admin')),
    active        BOOLEAN NOT NULL DEFAULT TRUE,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (namespace_id, username)
);

CREATE TABLE identity_providers (
    id             BIGSERIAL PRIMARY KEY,
    namespace_id   BIGINT NOT NULL REFERENCES namespaces(id) ON DELETE CASCADE,
    slug           TEXT NOT NULL CHECK (slug ~ '^[a-z0-9][a-z0-9-]*$'),
    name           TEXT NOT NULL,
    issuer_url     TEXT NOT NULL,
    client_id      TEXT NOT NULL,
    client_secret  TEXT,
    scopes         TEXT NOT NULL DEFAULT 'openid email profile',
    username_claim TEXT NOT NULL DEFAULT 'preferred_username',
    auto_provision BOOLEAN NOT NULL DEFAULT FALSE,
    default_role   TEXT NOT NULL DEFAULT 'viewer' CHECK (default_role IN ('viewer', 'editor', 'admin')),
    require_mfa    BOOLEAN NOT NULL DEFAULT FALSE,
    enabled        BOOLEAN NOT NULL DEFAULT TRUE,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (namespace_id, slug)
);

CREATE TABLE user_identities (
    id         BIGSERIAL PRIMARY KEY,
    user_id    BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    idp_id     BIGINT NOT NULL REFERENCES identity_providers(id) ON DELETE CASCADE,
    subject    TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (idp_id, subject)
);

CREATE TABLE user_totp (
    user_id    BIGINT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    secret     TEXT NOT NULL,
    confirmed  BOOLEAN NOT NULL DEFAULT FALSE,
    last_step  BIGINT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE recovery_codes (
    id        BIGSERIAL PRIMARY KEY,
    user_id   BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    code_hash TEXT NOT NULL,
    used_at   TIMESTAMPTZ
);

CREATE TABLE webauthn_credentials (
    id            BIGSERIAL PRIMARY KEY,
    user_id       BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name          TEXT NOT NULL,
    credential_id TEXT NOT NULL UNIQUE,
    passkey       JSONB NOT NULL,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_used_at  TIMESTAMPTZ
);

-- state: 'authenticated' | 'mfa_required' | 'mfa_setup_required'
CREATE TABLE sessions (
    id           BIGSERIAL PRIMARY KEY,
    token_hash   TEXT NOT NULL UNIQUE,
    user_id      BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    namespace_id BIGINT NOT NULL REFERENCES namespaces(id) ON DELETE CASCADE,
    state        TEXT NOT NULL,
    backend      TEXT NOT NULL,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at   TIMESTAMPTZ NOT NULL
);

-- Personal access tokens (Bearer auth for the REST API and the MCP server).
-- scope: 'read' | 'write'; effective rights never exceed the user's role.
CREATE TABLE api_tokens (
    id           BIGSERIAL PRIMARY KEY,
    user_id      BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    namespace_id BIGINT NOT NULL REFERENCES namespaces(id) ON DELETE CASCADE,
    name         TEXT NOT NULL,
    scope        TEXT NOT NULL CHECK (scope IN ('read', 'write')),
    token_hash   TEXT NOT NULL UNIQUE,
    prefix       TEXT NOT NULL,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at   TIMESTAMPTZ,
    last_used_at TIMESTAMPTZ
);
CREATE INDEX api_tokens_user_idx ON api_tokens (user_id);

-- Short-lived state of multi-step flows (OIDC state/nonce/PKCE, WebAuthn challenges).
CREATE TABLE auth_flows (
    id         TEXT PRIMARY KEY,
    kind       TEXT NOT NULL,
    data       JSONB NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL
);

-- Customers & tags -------------------------------------------------------------

CREATE TABLE customers (
    id             BIGSERIAL PRIMARY KEY,
    namespace_id   BIGINT NOT NULL REFERENCES namespaces(id) ON DELETE CASCADE,
    -- short code, usable as {CUST} in number patterns
    code           TEXT NOT NULL CHECK (code ~ '^[A-Za-z0-9_-]+$'),
    name           TEXT NOT NULL,
    ico            TEXT,
    dic            TEXT,
    address        TEXT NOT NULL DEFAULT '',
    contact_person TEXT,
    email          TEXT,
    phone          TEXT,
    note           TEXT NOT NULL DEFAULT '',
    active         BOOLEAN NOT NULL DEFAULT TRUE,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (namespace_id, code)
);

CREATE TABLE tags (
    id           BIGSERIAL PRIMARY KEY,
    namespace_id BIGINT NOT NULL REFERENCES namespaces(id) ON DELETE CASCADE,
    name         TEXT NOT NULL,
    color        TEXT NOT NULL DEFAULT '#64748b' CHECK (color ~ '^#[0-9a-fA-F]{6}$'),
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (namespace_id, name)
);

-- Numbering ------------------------------------------------------------------

-- A counter restarts from 1 per year and/or per customer (both = per customer and year).
CREATE TABLE counters (
    id                 BIGSERIAL PRIMARY KEY,
    namespace_id       BIGINT NOT NULL REFERENCES namespaces(id) ON DELETE CASCADE,
    name               TEXT NOT NULL,
    reset_yearly       BOOLEAN NOT NULL DEFAULT FALSE,
    reset_per_customer BOOLEAN NOT NULL DEFAULT FALSE,
    created_at         TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (namespace_id, name)
);

-- year = 0 unless reset_yearly, customer_id = 0 unless reset_per_customer;
-- value = last issued number
CREATE TABLE counter_values (
    counter_id  BIGINT NOT NULL REFERENCES counters(id) ON DELETE CASCADE,
    year        INT NOT NULL,
    customer_id BIGINT NOT NULL,
    value       BIGINT NOT NULL,
    PRIMARY KEY (counter_id, year, customer_id)
);

CREATE TABLE number_series (
    id           BIGSERIAL PRIMARY KEY,
    namespace_id BIGINT NOT NULL REFERENCES namespaces(id) ON DELETE CASCADE,
    code         TEXT NOT NULL,
    name         TEXT NOT NULL,
    pattern      TEXT NOT NULL,
    counter_id   BIGINT NOT NULL REFERENCES counters(id) ON DELETE RESTRICT,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (namespace_id, code)
);

-- Templates & types ------------------------------------------------------------

CREATE TABLE label_templates (
    id           BIGSERIAL PRIMARY KEY,
    namespace_id BIGINT NOT NULL REFERENCES namespaces(id) ON DELETE CASCADE,
    name         TEXT NOT NULL,
    format       TEXT NOT NULL CHECK (format IN ('svg', 'html')),
    body         TEXT NOT NULL,
    width_mm     DOUBLE PRECISION,
    height_mm    DOUBLE PRECISION,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (namespace_id, name)
);

CREATE TABLE device_types (
    id           BIGSERIAL PRIMARY KEY,
    namespace_id BIGINT NOT NULL REFERENCES namespaces(id) ON DELETE CASCADE,
    code         TEXT NOT NULL,
    name         TEXT NOT NULL,
    description  TEXT NOT NULL DEFAULT '',
    series_id    BIGINT NOT NULL REFERENCES number_series(id) ON DELETE RESTRICT,
    params       JSONB NOT NULL DEFAULT '[]',
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (namespace_id, code)
);

CREATE TABLE device_type_parents (
    device_type_id BIGINT NOT NULL REFERENCES device_types(id) ON DELETE CASCADE,
    parent_type_id BIGINT NOT NULL REFERENCES device_types(id) ON DELETE CASCADE,
    PRIMARY KEY (device_type_id, parent_type_id)
);

CREATE TABLE device_type_templates (
    device_type_id BIGINT NOT NULL REFERENCES device_types(id) ON DELETE CASCADE,
    template_id    BIGINT NOT NULL REFERENCES label_templates(id) ON DELETE CASCADE,
    is_default     BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (device_type_id, template_id)
);

-- Devices ----------------------------------------------------------------------

CREATE TABLE devices (
    id             BIGSERIAL PRIMARY KEY,
    namespace_id   BIGINT NOT NULL REFERENCES namespaces(id) ON DELETE CASCADE,
    number         TEXT NOT NULL,
    device_type_id BIGINT NOT NULL REFERENCES device_types(id) ON DELETE RESTRICT,
    series_id      BIGINT NOT NULL REFERENCES number_series(id) ON DELETE RESTRICT,
    parent_id      BIGINT REFERENCES devices(id) ON DELETE RESTRICT,
    customer_id    BIGINT REFERENCES customers(id) ON DELETE RESTRICT,
    description    TEXT NOT NULL DEFAULT '',
    params         JSONB NOT NULL DEFAULT '{}',
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_by     TEXT NOT NULL,
    updated_by     TEXT NOT NULL,
    UNIQUE (namespace_id, number),
    CHECK (parent_id IS NULL OR parent_id <> id)
);
CREATE INDEX devices_parent_idx ON devices (parent_id);
CREATE INDEX devices_type_idx ON devices (device_type_id);
CREATE INDEX devices_customer_idx ON devices (customer_id);

CREATE TABLE device_tags (
    device_id BIGINT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
    tag_id    BIGINT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    PRIMARY KEY (device_id, tag_id)
);
CREATE INDEX device_tags_tag_idx ON device_tags (tag_id);

CREATE TABLE audit_log (
    id           BIGSERIAL PRIMARY KEY,
    namespace_id BIGINT NOT NULL REFERENCES namespaces(id) ON DELETE CASCADE,
    entity       TEXT NOT NULL,
    entity_id    BIGINT NOT NULL,
    action       TEXT NOT NULL CHECK (action IN ('create', 'update', 'delete')),
    actor        TEXT NOT NULL,
    before       JSONB,
    after        JSONB,
    at           TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX audit_entity_idx ON audit_log (namespace_id, entity, entity_id);
