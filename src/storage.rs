//! S3 object storage of attachments. Bytes always go through the backend (no presigned URLs),
//! so the bucket never has to be reachable from clients.

use std::sync::Arc;
use uuid::Uuid;

use bytes::Bytes;
use futures::stream::BoxStream;
use object_store::aws::{AmazonS3, AmazonS3Builder};
use object_store::path::Path;
use object_store::{ObjectStoreExt, PutPayload};

use crate::config::StorageArgs;
use crate::error::{AppError, AppResult};

#[derive(Clone)]
pub struct Storage {
    store: Arc<AmazonS3>,
    prefix: String,
    /// Maximum size of one file in bytes.
    pub max_size: u64,
}

impl Storage {
    /// `None` when no bucket is configured.
    pub fn from_args(a: &StorageArgs) -> anyhow::Result<Option<Self>> {
        let Some(bucket) = a.s3_bucket.as_deref().filter(|b| !b.is_empty()) else {
            return Ok(None);
        };
        let mut b = AmazonS3Builder::from_env()
            .with_bucket_name(bucket)
            .with_region(&a.s3_region)
            .with_virtual_hosted_style_request(a.s3_virtual_hosted);
        if let Some(e) = a.s3_endpoint.as_deref().filter(|e| !e.is_empty()) {
            b = b.with_endpoint(e).with_allow_http(e.starts_with("http://"));
        }
        if let Some(k) = &a.s3_access_key_id {
            b = b.with_access_key_id(k);
        }
        if let Some(k) = &a.s3_secret_access_key {
            b = b.with_secret_access_key(k);
        }
        Ok(Some(Self {
            store: Arc::new(b.build()?),
            prefix: a.s3_prefix.trim_matches('/').to_string(),
            max_size: a.max_upload_mb * 1024 * 1024,
        }))
    }

    /// New unique key for a file of a device.
    pub fn new_key(&self, ns_slug: &str, device_id: Uuid) -> String {
        let key = format!("{ns_slug}/devices/{device_id}/{}", uuid::Uuid::new_v4());
        if self.prefix.is_empty() {
            key
        } else {
            format!("{}/{key}", self.prefix)
        }
    }

    pub async fn put(&self, key: &str, data: Bytes) -> AppResult<()> {
        self.store
            .put(&Path::from(key), PutPayload::from_bytes(data))
            .await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("S3 put {key}: {e}")))?;
        Ok(())
    }

    pub async fn get(&self, key: &str) -> AppResult<BoxStream<'static, object_store::Result<Bytes>>> {
        let r = self.store.get(&Path::from(key)).await.map_err(|e| match e {
            object_store::Error::NotFound { .. } => AppError::NotFound("soubor přílohy v úložišti chybí".into()),
            e => AppError::Internal(anyhow::anyhow!("S3 get {key}: {e}")),
        })?;
        Ok(r.into_stream())
    }

    /// Best effort: a failure is only logged (the database row is already gone).
    pub async fn delete(&self, keys: &[String]) {
        for key in keys {
            match self.store.delete(&Path::from(key.as_str())).await {
                Ok(()) | Err(object_store::Error::NotFound { .. }) => {}
                Err(e) => tracing::warn!(key, error = %e, "S3 delete failed, object left behind"),
            }
        }
    }
}
