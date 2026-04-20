//! ActivityInfo REST via `worker::Fetch` (same endpoints as `openapi-activityinfo`’s `reqwest` client).

use aic_core::ActivityInfoTransport;
use anyhow::{Context, Result};
use async_trait::async_trait;
use openapi_activityinfo::models::{
    DatabaseTree, QueryRowsRequest, UpdateFormRecordsDto,
};
use std::collections::HashMap;
use worker::wasm_bindgen::JsValue;
use worker::{Headers, Method, Request, RequestInit};

/// URL-encodes a single path segment the same way the OpenAPI client does for ids in paths.
fn urlencode_path_segment(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

/// Standard JSON request headers including bearer authorization.
fn json_headers(token: &str) -> Result<Headers> {
    let headers = Headers::new();
    headers.set("Accept", "application/json")?;
    headers.set("Content-Type", "application/json")?;
    headers.set("Authorization", &format!("Bearer {token}"))?;
    Ok(headers)
}

/// ActivityInfo API access from a Worker using subrequests (`Fetch::Request`).
///
/// `base_path` is usually `https://www.activityinfo.org/resources` (no trailing slash).
pub struct WorkerFetchTransport {
    base_path: String,
    token: String,
}

impl WorkerFetchTransport {
    /// Creates a transport for the given API root and bearer token.
    pub fn new(base_path: String, token: String) -> Self {
        Self { base_path, token }
    }

    /// Performs a request and deserializes a JSON body on HTTP 2xx.
    async fn send_json<T: serde::de::DeserializeOwned>(
        &self,
        method: Method,
        url: &str,
        body: Option<String>,
    ) -> Result<T> {
        let mut init = RequestInit::new();
        init.with_method(method);
        init.with_headers(json_headers(self.token.as_str())?);
        if let Some(b) = body {
            init.with_body(Some(JsValue::from_str(&b)));
        }

        let request = Request::new_with_init(url, &init)?;
        let mut response = worker::Fetch::Request(request).send().await?;
        let status = response.status_code();
        let text = response.text().await?;

        if !(200..300).contains(&status) {
            anyhow::bail!("HTTP {status} from {url}: {text}");
        }

        serde_json::from_str(&text).with_context(|| format!("invalid JSON from {url}"))
    }

    /// POSTs JSON and expects an empty or ignored body on HTTP 2xx (e.g. `/update`).
    async fn send_json_unit(&self, method: Method, url: &str, body: String) -> Result<()> {
        let mut init = RequestInit::new();
        init.with_method(method);
        init.with_headers(json_headers(self.token.as_str())?);
        init.with_body(Some(JsValue::from_str(&body)));

        let request = Request::new_with_init(url, &init)?;
        let mut response = worker::Fetch::Request(request).send().await?;
        let status = response.status_code();
        let text = response.text().await?;

        if !(200..300).contains(&status) {
            anyhow::bail!("HTTP {status} from {url}: {text}");
        }
        Ok(())
    }
}

#[async_trait(?Send)]
impl ActivityInfoTransport for WorkerFetchTransport {
    async fn get_database_tree(&self, database_id: &str) -> Result<DatabaseTree> {
        let id = urlencode_path_segment(database_id);
        let url = format!("{}/databases/{id}", self.base_path);
        self.send_json(Method::Get, &url, None).await
    }

    async fn get_form_records(&self, form_id: &str) -> Result<Vec<serde_json::Value>> {
        let id = urlencode_path_segment(form_id);
        let url = format!("{}/form/{id}/query", self.base_path);
        self.send_json(Method::Get, &url, None).await
    }

    async fn query_rows(
        &self,
        request: QueryRowsRequest,
    ) -> Result<Vec<HashMap<String, serde_json::Value>>> {
        let url = format!("{}/query/rows", self.base_path);
        let body = serde_json::to_string(&request)?;
        self.send_json(Method::Post, &url, Some(body)).await
    }

    async fn update_form_records(&self, dto: UpdateFormRecordsDto) -> Result<()> {
        let url = format!("{}/update", self.base_path);
        let body = serde_json::to_string(&dto)?;
        self.send_json_unit(Method::Post, &url, body).await
    }
}
