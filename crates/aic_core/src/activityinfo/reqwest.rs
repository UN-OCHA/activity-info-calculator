//! [`ActivityInfoTransport`] via the generated OpenAPI `reqwest` client.

use super::transport::ActivityInfoTransport;
use anyhow::{Context, Result};
use async_trait::async_trait;
use openapi_activityinfo::apis::{Api, ApiClient};
use openapi_activityinfo::apis::configuration::Configuration;
use openapi_activityinfo::models::{
    DatabaseTree, QueryRowsRequest, UpdateFormRecordsDto,
};
use std::sync::Arc;

/// Native / CLI ActivityInfo access using the generated OpenAPI [`ApiClient`] (`reqwest`).
pub struct ReqwestTransport {
    inner: Arc<ApiClient>,
    configuration: Arc<Configuration>,
}

impl ReqwestTransport {
    /// Wrap an existing [`ApiClient`] (typically built from [`openapi_activityinfo::apis::configuration::Configuration`]).
    pub fn new(inner: Arc<ApiClient>, configuration: Arc<Configuration>) -> Self {
        Self { inner, configuration }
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
    ) -> Result<Vec<serde_json::Value>> {
        let url = format!("{}/query/rows", self.configuration.base_path);
        let mut req = self
            .configuration
            .client
            .post(url)
            .header("content-type", "application/json");

        if let Some(user_agent) = &self.configuration.user_agent {
            req = req.header("user-agent", user_agent.as_str());
        }
        if let Some(token) = &self.configuration.bearer_access_token {
            req = req.header("authorization", format!("Bearer {token}"));
        }

        req.json(&request)
            .send()
            .await
            .context("query_rows request failed")?
            .error_for_status()
            .context("query_rows returned non-success status")?
            .json::<Vec<serde_json::Value>>()
            .await
            .context("query_rows JSON decode failed")
    }

    async fn update_form_records(&self, dto: UpdateFormRecordsDto) -> Result<()> {
        let url = format!("{}/update", self.configuration.base_path);
        let mut request = self
            .configuration
            .client
            .post(url)
            .header("content-type", "application/json");

        if let Some(user_agent) = &self.configuration.user_agent {
            request = request.header("user-agent", user_agent.as_str());
        }
        if let Some(token) = &self.configuration.bearer_access_token {
            request = request.header("authorization", format!("Bearer {token}"));
        }

        request
            .json(&dto)
            .send()
            .await
            .context("update_form_records request failed")?
            .error_for_status()
            .map(|_| ())
            .context("failed to push record updates to ActivityInfo")
    }
}
