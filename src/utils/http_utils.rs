use reqwest::{Client, Response};
use reqwest::header::{HeaderMap, HeaderValue, USER_AGENT};
use std::time::Duration;

use crate::config::settings::{HttpSettings, ProxySettings};
use crate::models::error::{CrawlerError, Result};

#[derive(Clone)]
pub struct HttpClient {
    client: Client,
    settings: HttpSettings,
}

impl HttpClient {
    pub fn new(http_settings: HttpSettings, _proxy_settings: Option<ProxySettings>) -> Result<Self> {
        let client_builder = Client::builder()
            .timeout(Duration::from_secs(http_settings.timeout_secs))
            .user_agent(&http_settings.user_agent);

        let client = client_builder.build()
            .map_err(|e| CrawlerError::RequestError(e.to_string()))?;

        Ok(Self {
            client,
            settings: http_settings,
        })
    }

    pub async fn get(&self, url: &str) -> Result<Response> {
        let response = self.client
            .get(url)
            .headers(self.create_headers(None))
            .send()
            .await
            .map_err(|e| CrawlerError::RequestError(e.to_string()))?;
        
        Ok(response)
    }

    pub async fn get_with_headers(&self, url: &str, headers: Vec<(String, String)>) -> Result<Response> {
        let response = self.client
            .get(url)
            .headers(self.create_headers(Some(headers)))
            .send()
            .await
            .map_err(|e| CrawlerError::RequestError(e.to_string()))?;
        
        Ok(response)
    }

    pub fn create_headers(&self, additional_headers: Option<Vec<(String, String)>>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        
        if let Ok(header_value) = HeaderValue::from_str(&self.settings.user_agent) {
            headers.insert(USER_AGENT, header_value);
        }

        if let Some(additional) = additional_headers {
            for (key, value) in additional {
                if let Ok(header_value) = HeaderValue::from_str(&value) {
                    if let Ok(header_name) = key.parse::<reqwest::header::HeaderName>() {
                        headers.insert(header_name, header_value);
                    }
                }
            }
        }

        headers
    }
}