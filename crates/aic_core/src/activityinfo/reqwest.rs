//! [`ActivityInfoTransport`] via the generated OpenAPI `reqwest` client.

use super::transport::ActivityInfoTransport;
use anyhow::{Context, Result};
use async_trait::async_trait;
use openapi_activityinfo::apis::{Api, ApiClient};
use openapi_activityinfo::models::{
    DatabaseTree, QueryRowsRequest, UpdateFormRecordsDto,
};
use std::collections::HashMap;
use std::sync::Arc;

/// Native / CLI ActivityInfo access using the generated OpenAPI [`ApiClient`] (`reqwest`).
pub struct ReqwestTransport {
    inner: Arc<ApiClient>,
}

impl ReqwestTransport {
    /// Wrap an existing [`ApiClient`] (typically built from [`openapi_activityinfo::apis::configuration::Configuration`]).
    pub fn new(inner: Arc<ApiClient>) -> Self {
        Self { inner }
    }
}

#[async_trait(?Send)]
impl ActivityInfoTransport for ReqwestTransport {
    async fn get_database_tree(&self, database_id: &str) -> Result<DatabaseTree> {
        self.inner
            .default_api()
            .get_database_tree_get(database_id)
            .await
            .map_err(|e| anyhow::anyhow!("get_database_tree: {e:?}"))
    }

    async fn get_form_records(&self, form_id: &str) -> Result<Vec<serde_json::Value>> {
        self.inner
            .default_api()
            .get_form_get(form_id)
            .await
            .map_err(|e| anyhow::anyhow!("get_form: {e:?}"))
    }

    async fn query_rows(
        &self,
        request: QueryRowsRequest,
    ) -> Result<Vec<HashMap<String, serde_json::Value>>> {
        self.inner
            .default_api()
            .query_rows_post(request)
            .await
            .map_err(|e| anyhow::anyhow!("query_rows: {e:?}"))
    }

    async fn update_form_records(&self, dto: UpdateFormRecordsDto) -> Result<()> {
        self.inner
            .default_api()
            .update_form_records_post(Some(dto))
            .await
            .map_err(|e| anyhow::anyhow!("update_form_records: {e:?}"))
            .context("failed to push record updates to ActivityInfo")
    }
}
