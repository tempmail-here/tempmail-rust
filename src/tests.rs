use super::*;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
};

fn case(name: &str) -> Value {
    let all: Value = serde_json::from_str(include_str!("../fixtures.json")).unwrap();
    all[name].clone()
}

// One connection per expected request. An unexpected replay has no matching case.
fn server(cases: Vec<Value>) -> (Client, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut client = Client::new("synthetic").unwrap();
    client.base = format!("http://{}/api/v1", listener.local_addr().unwrap());
    let handle = thread::spawn(move || {
        for c in cases {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(
                line,
                format!(
                    "{} /api/v1{} HTTP/1.1\r\n",
                    c["method"].as_str().unwrap(),
                    c["path"].as_str().unwrap()
                )
            );
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert_ne!(reader.read_line(&mut headers).unwrap(), 0)
            }
            let headers = headers.to_ascii_lowercase();
            assert!(headers.contains("authorization: bearer synthetic\r\n"));
            if let Some(body) = c.get("body") {
                assert!(headers.contains("content-type: application/json"));
                let mut buf = vec![0; body.to_string().len()];
                reader.read_exact(&mut buf).unwrap();
                assert_eq!(serde_json::from_slice::<Value>(&buf).unwrap(), *body)
            }
            let body = match &c["response"] {
                Value::String(s) => s.clone(),
                Value::Null => String::new(),
                v => v.to_string(),
            };
            let media = c["type"].as_str().unwrap_or("text/plain");
            write!(socket,"HTTP/1.1 {} Test\r\nConnection: close\r\nContent-Type: {media}\r\nRetry-After: 7\r\nX-Request-ID: synthetic\r\nContent-Length: {}\r\n\r\n",c["status"],body.len()).unwrap();
            if c["delay"] == true {
                thread::sleep(Duration::from_millis(200));
                return;
            }
            socket.write_all(body.as_bytes()).unwrap();
        }
    });
    (client, handle)
}
#[tokio::test]
async fn contract() {
    let (c, h) = server(
        [
            "usage",
            "domains",
            "listInboxes",
            "createInbox",
            "getInbox",
            "listMessages",
            "getMessage",
            "downloadRaw",
            "downloadAttachment",
            "deleteMessage",
            "deleteInbox",
        ]
        .map(case)
        .into(),
    );
    assert_eq!(c.usage().await.unwrap().usage.remaining, 199);
    assert_eq!(c.domains().await.unwrap().domains, ["example.org"]);
    assert_eq!(c.list_inboxes(None).await.unwrap().items[0].id, "12");
    assert_eq!(
        c.create_inbox(Default::default()).await.unwrap().inbox.id,
        "12"
    );
    assert!(!c.get_inbox("12").await.unwrap().inbox.short);
    assert_eq!(
        c.list_messages("12", None).await.unwrap().items[0].has_attachments,
        Some(1)
    );
    assert_eq!(
        c.get_message("12", "34").await.unwrap().attachments[0].id,
        0
    );
    assert_eq!(
        c.download_raw("12", "34").await.unwrap(),
        case("downloadRaw")["response"].as_str().unwrap().as_bytes()
    );
    assert_eq!(c.download_attachment("12", "34", 0).await.unwrap(), b"Test");
    c.delete_message("12", "34").await.unwrap();
    c.delete_inbox("12").await.unwrap();
    h.join().unwrap();
}
#[tokio::test]
async fn pages_and_poll() {
    let mut first = case("listMessages");
    first["response"]["next"] = json!("34");
    let mut second = case("listMessages");
    second["path"] = json!("/inboxes/12/messages?before=34");
    second["response"]["items"] = json!([]);
    let (c, h) = server(vec![
        first,
        second,
        case("listMessages"),
        case("listMessages"),
        case("listMessages"),
    ]);
    let page = c.list_messages("12", None).await.unwrap();
    assert!(
        c.list_messages("12", page.next.as_deref())
            .await
            .unwrap()
            .next
            .is_none()
    );
    let found = c
        .wait_for_message(
            "12",
            WaitOptions {
                after_id: Some("9".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let opts = WaitOptions {
        after_id: Some(found.mail.id),
        interval: Duration::from_millis(1),
        max_attempts: 2,
        ..Default::default()
    };
    assert!(matches!(
        c.wait_for_message("12", opts).await,
        Err(Error::Timeout)
    ));
    h.join().unwrap();
}
#[tokio::test]
async fn errors_and_redaction() {
    let mut rate = case("usage");
    rate["status"] = json!(429);
    rate["response"] = json!({"error":"rate_limited","message":"synthetic"});
    let mut unknown = rate.clone();
    unknown["response"]["error"] = json!("synthetic");
    let mut missing = case("usage");
    missing["response"]["usage"]
        .as_object_mut()
        .unwrap()
        .remove("cap");
    let mut wrong = case("downloadRaw");
    wrong["type"] = json!("text/html");
    let (c, h) = server(vec![rate, unknown, missing, wrong]);
    for expected in ["rate_limited", "http_error"] {
        let err = c.usage().await.err().unwrap();
        assert!(!format!("{err} {err:?}").contains("synthetic"));
        assert!(
            matches!(err,Error::Api{status:429,code,request_id:None,retry_after:Some(t)} if code==expected&&t.as_secs()==7)
        );
    }
    assert!(matches!(c.usage().await, Err(Error::InvalidResponse)));
    assert!(matches!(
        c.download_raw("12", "34").await,
        Err(Error::InvalidResponse)
    ));
    h.join().unwrap();
}
#[tokio::test]
async fn cancellation_and_limits() {
    assert!(Client::new("bad\n").is_err());
    let mut slow = case("downloadRaw");
    slow["delay"] = json!(true);
    let (c, h) = server(vec![slow]);
    assert!(matches!(c.get_inbox("../").await, Err(Error::InvalidInput)));
    assert!(matches!(
        c.list_inboxes(Some("0")).await,
        Err(Error::InvalidInput)
    ));
    assert!(matches!(
        c.download_attachment("12", "34", 10000000).await,
        Err(Error::InvalidInput)
    ));
    assert!(
        timeout(Duration::from_millis(100), c.download_raw("12", "34"))
            .await
            .is_err()
    );
    h.join().unwrap();
}
