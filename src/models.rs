use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize, de::Error};
use std::time::Duration;

// Nullable fields in the contract still have to be present.
fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    Option::deserialize(d)
}
fn identifier<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let s = String::deserialize(d)?;
    super::id(&s).map_err(D::Error::custom)?;
    Ok(s)
}
fn request_id<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let s = String::deserialize(d)?;
    if !super::valid_request_id(&s) {
        return Err(D::Error::custom("invalid request ID"));
    }
    Ok(s)
}

#[derive(Default, Serialize)]
pub struct CreateOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
}
pub struct WaitOptions {
    pub after_id: Option<String>,
    pub interval: Duration,
    pub timeout: Duration,
    pub max_attempts: u32,
}
impl Default for WaitOptions {
    fn default() -> Self {
        Self {
            after_id: None,
            interval: Duration::from_secs(10),
            timeout: Duration::from_secs(60),
            max_attempts: 6,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageResponse {
    #[serde(deserialize_with = "request_id")]
    pub request_id: String,
    pub usage: Limits,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    pub included: u64,
    #[serde(deserialize_with = "nullable")]
    pub cap: Option<u64>,
    pub limit: u64,
    pub used: u64,
    pub remaining: u64,
    pub reset_at: DateTime<Utc>,
    pub per_minute: u64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DomainsResponse {
    #[serde(deserialize_with = "request_id")]
    pub request_id: String,
    pub domains: Vec<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page<T> {
    #[serde(deserialize_with = "request_id")]
    pub request_id: String,
    pub items: Vec<T>,
    #[serde(deserialize_with = "nullable")]
    pub next: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Inbox {
    #[serde(deserialize_with = "identifier")]
    pub id: String,
    pub address: String,
    pub expires_at: DateTime<Utc>,
    pub short: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxResponse {
    #[serde(deserialize_with = "request_id")]
    pub request_id: String,
    #[serde(flatten)]
    pub inbox: Inbox,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mail {
    #[serde(deserialize_with = "identifier")]
    pub id: String,
    #[serde(deserialize_with = "nullable")]
    pub sender: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub subject: Option<String>,
    pub received_at: DateTime<Utc>,
    #[serde(deserialize_with = "nullable")]
    pub raw_size: Option<u64>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    #[serde(flatten)]
    pub mail: Mail,
    #[serde(deserialize_with = "nullable")]
    pub has_attachments: Option<u8>,
}
#[derive(Deserialize)]
pub struct Attachment {
    pub id: u64,
    pub filename: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    #[serde(deserialize_with = "request_id")]
    pub request_id: String,
    #[serde(flatten)]
    pub mail: Mail,
    #[serde(deserialize_with = "nullable")]
    pub text: Option<String>,
    pub attachments: Vec<Attachment>,
}
