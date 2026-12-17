use tempmail_here::Client;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let key = std::env::var("TEMPMAIL_KEY")?;
    let client = Client::new(&key)?;
    println!("{}", client.usage().await?.usage.remaining);
    Ok(())
}
