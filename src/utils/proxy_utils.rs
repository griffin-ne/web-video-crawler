use log::{debug, error, info, warn};
use proxies::{Proxy, ProxyPool};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::config::settings::ProxySettings;
use crate::models::error::{CrawlerError, Result};

/// Proxy rotator for avoiding IP bans
pub struct ProxyRotator {
    proxies: Arc<Mutex<Vec<String>>>,
    current_index: Arc<Mutex<usize>>,
    timeout: Duration,
}

impl ProxyRotator {
    /// Create a new proxy rotator with the given proxies
    pub fn new(proxies: Vec<String>, timeout_secs: u64) -> Self {
        Self {
            proxies: Arc::new(Mutex::new(proxies)),
            current_index: Arc::new(Mutex::new(0)),
            timeout: Duration::from_secs(timeout_secs),
        }
    }

    /// Create a new proxy rotator from proxy settings
    pub fn from_settings(settings: &ProxySettings) -> Option<Self> {
        if !settings.enabled || settings.url.is_none() {
            return None;
        }

        let proxies = vec![settings.url.clone().unwrap()];
        Some(Self::new(proxies, settings.timeout_secs))
    }

    /// Get the next proxy in the rotation
    pub fn next(&self) -> Option<String> {
        let proxies = self.proxies.lock().unwrap();
        if proxies.is_empty() {
            return None;
        }

        let mut index = self.current_index.lock().unwrap();
        let proxy = proxies[*index].clone();

        // Move to the next proxy
        *index = (*index + 1) % proxies.len();

        Some(proxy)
    }

    /// Add a new proxy to the rotation
    pub fn add(&self, proxy: String) {
        let mut proxies = self.proxies.lock().unwrap();
        proxies.push(proxy);
    }

    /// Remove a proxy from the rotation
    pub fn remove(&self, proxy: &str) {
        let mut proxies = self.proxies.lock().unwrap();
        if let Some(index) = proxies.iter().position(|p| p == proxy) {
            proxies.remove(index);
        }
    }

    /// Get the current number of proxies
    pub fn count(&self) -> usize {
        let proxies = self.proxies.lock().unwrap();
        proxies.len()
    }

    /// Get the timeout duration
    pub fn timeout(&self) -> Duration {
        self.timeout
    }
}

/// Loads proxies from a file
pub fn load_proxies_from_file(path: &str) -> Result<Vec<String>> {
    use std::fs::File;
    use std::io::{BufRead, BufReader};

    let file = File::open(path).map_err(|e| {
        CrawlerError::IoError(std::io::Error::new(
            std::io::ErrorKind::Other,
            format!("Failed to open proxy file '{}': {}", path, e),
        ))
    })?;

    let reader = BufReader::new(file);
    let mut proxies = Vec::new();

    for line in reader.lines() {
        let line = line.map_err(|e| {
            CrawlerError::IoError(std::io::Error::new(
                std::io::ErrorKind::Other,
                format!("Failed to read line from proxy file: {}", e),
            ))
        })?;

        let line = line.trim();
        if !line.is_empty() && !line.starts_with('#') {
            proxies.push(line.to_string());
        }
    }

    Ok(proxies)
}

/// Tests if a proxy is working
pub async fn test_proxy(proxy_url: &str, timeout: Duration) -> bool {
    let client = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(proxy_url).unwrap_or_else(|_| reqwest::Proxy::custom(|_| None)))
        .timeout(timeout)
        .build();

    if let Ok(client) = client {
        match client.get("https://www.google.com").send().await {
            Ok(response) => response.status().is_success(),
            Err(_) => false,
        }
    } else {
        false
    }
}

/// Finds working proxies from a list
pub async fn find_working_proxies(proxies: &[String], timeout: Duration, max_count: usize) -> Vec<String> {
    use futures::future::join_all;

    let mut tasks = Vec::new();
    for proxy in proxies {
        let proxy = proxy.clone();
        tasks.push(tokio::spawn(async move {
            let is_working = test_proxy(&proxy, timeout).await;
            (proxy, is_working)
        }));
    }

    let results = join_all(tasks).await;
    let mut working_proxies = Vec::new();

    for result in results {
        if let Ok((proxy, is_working)) = result {
            if is_working {
                working_proxies.push(proxy);
                if working_proxies.len() >= max_count {
                    break;
                }
            }
        }
    }

    working_proxies
}