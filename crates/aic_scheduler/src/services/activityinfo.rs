use anyhow::{Context, Result};
use openapi_activityinfo::apis::{configuration::Configuration, Api, ApiClient};
use std::sync::Arc;

#[derive(Clone)]
pub struct ActivityInfoService {
    api: Arc<ApiClient>,
}

impl ActivityInfoService {
    pub fn from_env() -> Result<Self> {
        let token = std::env::var("API_TOKEN").context("Missing API_TOKEN env var")?;
        let mut config = Configuration::default();
        config.bearer_access_token = Some(token);
        let api = Arc::new(ApiClient::new(Arc::new(config)));
        Ok(Self { api })
    }

    pub async fn list_databases(&self) -> Result<Vec<(String, String)>> {
        let list = self
            .api
            .default_api()
            .get_user_databases_get()
            .await
            .map_err(|err| anyhow::anyhow!("list databases: {err:?}"))?;
        let mut out = list
            .into_iter()
            .map(|db| (db.database_id, db.label))
            .collect::<Vec<_>>();
        out.sort_by(|a, b| a.1.cmp(&b.1));
        Ok(out)
    }
}
