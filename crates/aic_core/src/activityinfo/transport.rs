//! Trait implemented by each HTTP backend (native `reqwest`, Cloudflare `fetch`, …).

use openapi_activityinfo::models::{
    DatabaseTree, QueryRowsRequest, UpdateFormRecordsDto,
};
use anyhow::Result;
use async_trait::async_trait;
use std::collections::HashMap;

/// HTTP surface required by [`crate::ExternalCalculationRunner`] against ActivityInfo.
///
/// `?Send` allows Cloudflare Worker `fetch` futures; native `reqwest` implementations are `Send`
/// as well and satisfy the same trait.
#[async_trait(?Send)]
pub trait ActivityInfoTransport: Send + Sync {
    /// Load the hierarchical database tree for `database_id` (same resource as the OpenAPI
    /// “get database tree” operation).
    async fn get_database_tree(&self, database_id: &str) -> Result<DatabaseTree>;

    /// Load all records for a form as JSON values (ActivityInfo `GET …/form/{id}/query`).
    async fn get_form_records(&self, form_id: &str) -> Result<Vec<serde_json::Value>>;

    /// Run a column/query-rows request and return one map per row (`POST …/query/rows`).
    async fn query_rows(
        &self,
        request: QueryRowsRequest,
    ) -> Result<Vec<HashMap<String, serde_json::Value>>>;

    /// Apply record field updates in bulk (`POST …/update`).
    async fn update_form_records(&self, dto: UpdateFormRecordsDto) -> Result<()>;
}
