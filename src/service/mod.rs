//! Business logic shared by the REST API and the CLI. Every operation is scoped to a namespace.

pub mod audit;
pub mod counters;
pub mod customers;
pub mod device_types;
pub mod devices;
pub mod idps;
pub mod namespaces;
pub mod series;
pub mod tags;
pub mod templates;
pub mod users;

use sea_orm::DatabaseConnection;

use crate::entity::namespace;

/// Who does what where.
#[derive(Clone)]
pub struct Ctx {
    pub db: DatabaseConnection,
    pub ns: namespace::Model,
    /// Username recorded in the audit log and `created_by`/`updated_by`.
    pub actor: String,
}

impl Ctx {
    pub fn ns_id(&self) -> i64 {
        self.ns.id
    }
}

pub fn trimmed(s: &str, field: &str) -> crate::error::AppResult<String> {
    let s = s.trim();
    if s.is_empty() {
        Err(crate::error::AppError::field(field, "nesmí být prázdné"))
    } else {
        Ok(s.to_string())
    }
}
