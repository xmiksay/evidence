use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use openidconnect::core::CoreProviderMetadata;
use sea_orm::DatabaseConnection;
use tokio::sync::Mutex;
use url::Url;
use webauthn_rs::Webauthn;

use crate::config::ServeArgs;
use crate::entity::namespace;
use crate::error::{AppError, AppResult};
use crate::storage::Storage;

#[derive(Clone)]
pub struct AppState {
    pub db: DatabaseConnection,
    pub config: Arc<ServeArgs>,
    pub http: openidconnect::reqwest::Client,
    /// Discovered OIDC provider metadata per issuer URL.
    pub oidc_meta: Arc<Mutex<HashMap<String, (Instant, CoreProviderMetadata)>>>,
    /// Attachment storage, `None` when no bucket is configured.
    pub storage: Option<Storage>,
    /// Label PDF renderer, `None` when not configured.
    pub mdcast: Option<Arc<crate::export::Mdcast>>,
}

impl AppState {
    pub fn secure_cookies(&self, ns: &namespace::Model) -> bool {
        ns.public_url.starts_with("https://")
    }

    /// Redirect URI to register at the namespace's identity providers.
    pub fn oidc_redirect_uri(&self, ns: &namespace::Model) -> String {
        format!("{}/api/auth/oidc/callback", ns.public_url.trim_end_matches('/'))
    }

    /// WebAuthn relying party of the namespace (RP ID = its domain), so passkeys are bound
    /// to the namespace's domain.
    pub fn webauthn(&self, ns: &namespace::Model) -> AppResult<Webauthn> {
        let url = Url::parse(&ns.public_url).map_err(|e| AppError::Internal(e.into()))?;
        crate::auth::webauthn::build(&url).map_err(AppError::Internal)
    }
}
