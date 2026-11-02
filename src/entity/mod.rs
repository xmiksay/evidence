pub mod api_token;
pub mod attachment;
pub mod audit_log;
pub mod auth_flow;
pub mod comment;
pub mod counter;
pub mod counter_value;
pub mod customer;
pub mod device;
pub mod device_tag;
pub mod device_type;
pub mod device_type_parent;
pub mod device_type_template;
pub mod identity_provider;
pub mod label_template;
pub mod namespace;
pub mod recovery_code;
pub mod session;
pub mod tag;
pub mod user;
pub mod user_identity;
pub mod user_totp;
pub mod webauthn_credential;

/// A new primary key: UUIDv7, time-ordered so B-tree inserts stay local.
/// Entities with an `id` call this from `before_save` when the id is not set.
pub fn new_id() -> sea_orm::prelude::Uuid {
    sea_orm::prelude::Uuid::now_v7()
}
