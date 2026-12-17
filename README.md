# TempMail.here for Rust

Receive email in applications you control with the async [TempMail.here v1 API](https://tempmail.here/docs/) client. Use stable Rust and a Tokio runtime.

[TempMail.here](https://tempmail.here/) · [Developer Center](https://tempmail.here/docs/)

## Install from source

Clone this repository next to your application as `tempmail-rust`. Add these dependencies to your application's Cargo.toml.

```toml
[dependencies]
tempmail-here = { path = "../tempmail-rust" }
tokio = { version = "1", features = ["macros", "rt", "time"] }
```

Create a [read-only API key](https://tempmail.here/account/api-keys/) with an active Premium subscription. Inject `TEMPMAIL_KEY` on the server through your secret manager. Run `cargo run --example usage` in the SDK checkout to query your allowance.

```rust
use tempmail_here::Client;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let key = std::env::var("TEMPMAIL_KEY")?;
    let client = Client::new(&key)?;
    println!("{}", client.usage().await?.usage.remaining);
    Ok(())
}
```

## Wait for new mail

Pass the highest message ID already seen, or use `None` to include existing messages.

```rust
use tempmail_here::{Client, Error, WaitOptions};

async fn original(client: &Client, inbox: &str, after_id: Option<String>) -> Result<Vec<u8>, Error> {
    let options = WaitOptions { after_id, ..Default::default() };
    let found = client.wait_for_message(inbox, options).await?;
    client.download_raw(inbox, &found.mail.id).await
}
```

Polling checks the newest page immediately and then every ten seconds, with a default limit of six checks within one minute. It stops on the first error. A burst of deliveries can push older messages off this page. Set `interval`, `max_attempts` and `timeout` in WaitOptions to control the budget.

## Operations

- Check `usage` and `domains` for current allowances and available suffixes.
- Call `create_inbox(Default::default())` for a random address or set username and domain in CreateOptions. Use `get_inbox` for expiry and `delete_inbox` to remove access to all its mail. Creation and all deletions require read/write scope.
- Start with `list_inboxes(None)` or `list_messages(inbox, None)`. Pass `page.next.as_deref()` as the cursor on subsequent calls until next is None. Each page holds up to 25 items. Keep inbox and message IDs as decimal strings.
- Read text and attachment metadata with `get_message`. Call `download_attachment` with a zero-based index or `download_raw` for the original EML. Both buffer bytes in memory. Treat filenames and content as untrusted. Use `delete_message` to remove a message.

## Limits and errors

Each key shares the account limit of ten requests per UTC minute. Successful requests except usage also cost one monthly call, including empty pages, polling checks and downloads. Premium includes 200 calls per UTC month on monthly plans and 300 on annual plans, subject to the account cap.

Match `Error::Api` for status, code, optional request_id and optional retry_after duration. Check credentials on 401, subscription and scope on 403. Expired inboxes can return 404. On 429 stop and respect retry_after. For quota_exhausted check reset_at. Share only a request ID with support. Keep credentials, headers, codes and mail out of logs.

Each request has a ten-second timeout including the download. Drop the future to cancel, or wrap it in `tokio::time::timeout` for a shorter deadline. Request and polling deadlines and attempt exhaustion yield `Error::Timeout`. Other failures include InvalidInput, InvalidResponse and Network. The client disables automatic retries and redirects. Reconcile interrupted writes before repeating them.

## Development

Run `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` and `cargo package --locked`. Tests use synthetic [contract](https://github.com/tempmail-here/tempmail-api) responses and loopback HTTP only.

[Contributing](https://github.com/tempmail-here/.github/blob/main/CONTRIBUTING.md) · [Release checklist](https://github.com/tempmail-here/tempmail-api/blob/main/MAINTENANCE.md) · [MIT license](LICENSE) · support@tempmail.here
