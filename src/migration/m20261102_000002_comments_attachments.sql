-- Comments & attachments of devices ----------------------------------------------

CREATE TABLE comments (
    id           BIGSERIAL PRIMARY KEY,
    namespace_id BIGINT NOT NULL REFERENCES namespaces(id) ON DELETE CASCADE,
    device_id    BIGINT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
    -- author; NULL for the CLI or a deleted user (`author` keeps the name)
    user_id      BIGINT REFERENCES users(id) ON DELETE SET NULL,
    author       TEXT NOT NULL,
    -- markdown
    body         TEXT NOT NULL,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX comments_device_idx ON comments (device_id, created_at);

CREATE TABLE attachments (
    id           BIGSERIAL PRIMARY KEY,
    namespace_id BIGINT NOT NULL REFERENCES namespaces(id) ON DELETE CASCADE,
    device_id    BIGINT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
    -- optional: the comment the file was attached to
    comment_id   BIGINT REFERENCES comments(id) ON DELETE CASCADE,
    user_id      BIGINT REFERENCES users(id) ON DELETE SET NULL,
    author       TEXT NOT NULL,
    file_name    TEXT NOT NULL,
    content_type TEXT NOT NULL,
    size         BIGINT NOT NULL,
    sha256       TEXT NOT NULL,
    -- object key in the S3 bucket
    storage_key  TEXT NOT NULL UNIQUE,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX attachments_device_idx ON attachments (device_id, created_at);
CREATE INDEX attachments_comment_idx ON attachments (comment_id);
