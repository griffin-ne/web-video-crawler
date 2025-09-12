use base64::{engine::general_purpose, Engine as _};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

use crate::models::error::{CrawlerError, Result};

/// Computes SHA-256 hash of the input data
pub fn sha256_hash(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let result = hasher.finalize();
    format!("{:x}", result)
}

/// Computes HMAC-SHA256 signature
pub fn hmac_sha256(key: &[u8], data: &[u8]) -> Result<Vec<u8>> {
    type HmacSha256 = Hmac<Sha256>;
    
    let mut mac = HmacSha256::new_from_slice(key)
        .map_err(|e| CrawlerError::Unknown(format!("HMAC error: {}", e)))?;
    
    mac.update(data);
    let result = mac.finalize();
    
    Ok(result.into_bytes().to_vec())
}

/// Encodes data as Base64
pub fn base64_encode(data: &[u8]) -> String {
    general_purpose::STANDARD.encode(data)
}

/// Decodes Base64 data
pub fn base64_decode(data: &str) -> Result<Vec<u8>> {
    general_purpose::STANDARD.decode(data)
        .map_err(|e| CrawlerError::Unknown(format!("Base64 decode error: {}", e)))
}

/// Generates a URL-safe signature for API requests
pub fn generate_url_signature(url: &str, params: &[(String, String)], secret: &str) -> Result<String> {
    // Sort parameters alphabetically
    let mut sorted_params = params.to_vec();
    sorted_params.sort_by(|a, b| a.0.cmp(&b.0));
    
    // Create parameter string
    let param_str = sorted_params
        .iter()
        .map(|(k, v)| format!("{}{}", k, v))
        .collect::<Vec<String>>()
        .join("");
    
    // Combine URL and parameters
    let data = format!("{}{}", url, param_str);
    
    // Generate HMAC signature
    let signature = hmac_sha256(secret.as_bytes(), data.as_bytes())?;
    
    // Encode as Base64 and make URL-safe
    let base64_sig = base64_encode(&signature)
        .replace("+", "-")
        .replace("/", "_")
        .replace("=", "");
    
    Ok(base64_sig)
}

/// Generates a timestamp-based nonce for API requests
pub fn generate_nonce() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    
    format!("{}", timestamp)
}