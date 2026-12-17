//! Async TempMail.here v1 client. Drop any operation's future to cancel it.
mod models;
pub use models::*;
use reqwest::{
    Method,
    header::{AUTHORIZATION, CONTENT_TYPE, HeaderValue},
};
use serde::de::DeserializeOwned;
use std::time::Duration;
use tokio::time::{sleep, timeout};

#[derive(Debug)]
pub enum Error {
    InvalidInput,
    InvalidResponse,
    Network,
    Timeout,
    Api {
        status: u16,
        code: &'static str,
        request_id: Option<String>,
        retry_after: Option<Duration>,
    },
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Api { status, code, .. } => write!(f, "TempMail.here HTTP {status} {code}"),
            _ => write!(f, "TempMail.here {self:?}"),
        }
    }
}
impl std::error::Error for Error {}
impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        if e.is_timeout() {
            Self::Timeout
        } else {
            Self::Network
        }
    }
}
type Result<T> = std::result::Result<T, Error>;
fn id(s: &str) -> Result<&str> {
    if s.starts_with('0')
        || !s.as_bytes().iter().all(u8::is_ascii_digit)
        || s.parse::<u64>().is_err()
    {
        return Err(Error::InvalidInput);
    }
    Ok(s)
}
fn valid_request_id(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
fn message_path(inbox: &str, message: &str) -> Result<String> {
    Ok(format!("/inboxes/{}/messages/{}", id(inbox)?, id(message)?))
}
async fn api_error(mut response: reqwest::Response) -> Error {
    const KNOWN: &[&str] = &[
        "invalid_request",
        "invalid_cursor",
        "invalid_domain",
        "invalid_username",
        "invalid_key",
        "premium_required",
        "insufficient_scope",
        "not_found",
        "inbox_not_found",
        "message_not_found",
        "attachment_not_found",
        "download_unavailable",
        "method_not_allowed",
        "address_unavailable",
        "mailbox_limit",
        "rate_limited",
        "quota_exhausted",
        "premium_custom_limit",
        "service_unavailable",
        "domains_unavailable",
        "storage_unavailable",
    ];
    let mut body = Vec::new();
    while let Ok(Some(chunk)) = response.chunk().await {
        if body.len() + chunk.len() > 8192 {
            break;
        }
        body.extend_from_slice(&chunk);
    }
    let data: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
    let code = KNOWN
        .iter()
        .copied()
        .find(|&name| data["error"] == name)
        .unwrap_or("http_error");
    let header = |name: &str| response.headers().get(name)?.to_str().ok();
    Error::Api {
        status: response.status().as_u16(),
        code,
        request_id: header("x-request-id")
            .filter(|s| valid_request_id(s))
            .map(str::to_owned),
        retry_after: header("retry-after")
            .and_then(|s| s.parse::<u32>().ok())
            .map(|n| Duration::from_secs(n.into())),
    }
}

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    auth: HeaderValue,
    base: String,
}
impl Client {
    pub fn new(key: &str) -> Result<Self> {
        if key.is_empty()
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(Error::InvalidInput);
        }
        let mut auth =
            HeaderValue::from_str(&format!("Bearer {key}")).map_err(|_| Error::InvalidInput)?;
        auth.set_sensitive(true);
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()?;
        Ok(Self {
            http,
            auth,
            base: "https://tempmail.here/api/v1".into(),
        })
    }
    async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<CreateOptions>,
        media: &str,
    ) -> Result<Vec<u8>> {
        let expected = match method {
            Method::POST => 201,
            Method::DELETE => 204,
            _ => 200,
        };
        let mut req = self
            .http
            .request(method, format!("{}{path}", self.base))
            .header(AUTHORIZATION, self.auth.clone());
        if let Some(opts) = body {
            req = req.json(&opts)
        }
        let response = req.send().await?;
        if !response.status().is_success() {
            return Err(api_error(response).await);
        }
        let typ = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap_or_default()
            .trim();
        if response.status() != expected || (!media.is_empty() && !typ.eq_ignore_ascii_case(media))
        {
            return Err(Error::InvalidResponse);
        }
        Ok(response.bytes().await?.to_vec())
    }
    async fn json<T: DeserializeOwned>(
        &self,
        path: &str,
        body: Option<CreateOptions>,
    ) -> Result<T> {
        let method = if body.is_some() {
            Method::POST
        } else {
            Method::GET
        };
        let bytes = self.request(method, path, body, "application/json").await?;
        serde_json::from_slice(&bytes).map_err(|_| Error::InvalidResponse)
    }
    async fn list<T: DeserializeOwned>(
        &self,
        mut path: String,
        before: Option<&str>,
    ) -> Result<Page<T>> {
        if let Some(cursor) = before {
            path.push_str("?before=");
            path.push_str(id(cursor)?)
        }
        let page: Page<T> = self.json(&path, None).await?;
        if page.items.len() > 25 || page.next.as_deref().is_some_and(|s| id(s).is_err()) {
            return Err(Error::InvalidResponse);
        }
        Ok(page)
    }
    pub async fn usage(&self) -> Result<UsageResponse> {
        self.json("/usage", None).await
    }
    pub async fn domains(&self) -> Result<DomainsResponse> {
        let data: DomainsResponse = self.json("/domains", None).await?;
        if data.domains.iter().any(String::is_empty) {
            return Err(Error::InvalidResponse);
        }
        Ok(data)
    }
    pub async fn list_inboxes(&self, before: Option<&str>) -> Result<Page<Inbox>> {
        self.list("/inboxes".into(), before).await
    }
    pub async fn create_inbox(&self, options: CreateOptions) -> Result<InboxResponse> {
        self.json("/inboxes", Some(options)).await
    }
    pub async fn get_inbox(&self, inbox: &str) -> Result<InboxResponse> {
        self.json(&format!("/inboxes/{}", id(inbox)?), None).await
    }
    pub async fn delete_inbox(&self, inbox: &str) -> Result<()> {
        self.request(
            Method::DELETE,
            &format!("/inboxes/{}", id(inbox)?),
            None,
            "",
        )
        .await
        .map(drop)
    }
    pub async fn list_messages(&self, inbox: &str, before: Option<&str>) -> Result<Page<Summary>> {
        let page: Page<Summary> = self
            .list(format!("/inboxes/{}/messages", id(inbox)?), before)
            .await?;
        if page.items.iter().any(|m| m.has_attachments > Some(1)) {
            return Err(Error::InvalidResponse);
        }
        Ok(page)
    }
    pub async fn get_message(&self, inbox: &str, message: &str) -> Result<Message> {
        self.json(&message_path(inbox, message)?, None).await
    }
    pub async fn delete_message(&self, inbox: &str, message: &str) -> Result<()> {
        self.request(Method::DELETE, &message_path(inbox, message)?, None, "")
            .await
            .map(drop)
    }
    pub async fn download_raw(&self, inbox: &str, message: &str) -> Result<Vec<u8>> {
        self.request(
            Method::GET,
            &format!("{}/raw", message_path(inbox, message)?),
            None,
            "message/rfc822",
        )
        .await
    }
    pub async fn download_attachment(
        &self,
        inbox: &str,
        message: &str,
        index: u32,
    ) -> Result<Vec<u8>> {
        if index > 9999999 {
            return Err(Error::InvalidInput);
        }
        self.request(
            Method::GET,
            &format!("{}/attachments/{index}", message_path(inbox, message)?),
            None,
            "application/octet-stream",
        )
        .await
    }
    /// Search the newest page, stopping at the first failure or exhausted budget.
    pub async fn wait_for_message(&self, inbox: &str, o: WaitOptions) -> Result<Summary> {
        let after = o.after_id.as_deref().map(id).transpose()?.unwrap_or("");
        if o.max_attempts == 0 || o.timeout.is_zero() || o.interval.is_zero() {
            return Err(Error::InvalidInput);
        }
        timeout(o.timeout, async {
            for n in 0..o.max_attempts {
                if n > 0 {
                    sleep(o.interval).await
                }
                let page = self.list_messages(inbox, None).await?;
                if let Some(item) = page
                    .items
                    .into_iter()
                    .find(|m| (m.mail.id.len(), m.mail.id.as_str()) > (after.len(), after))
                {
                    return Ok(item);
                }
            }
            Err(Error::Timeout)
        })
        .await
        .map_err(|_| Error::Timeout)?
    }
}
#[cfg(test)]
mod tests;
