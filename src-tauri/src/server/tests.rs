use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::thread;
use tauri::async_runtime::block_on;

#[test]
fn only_server_origins_and_explicit_loopback_http_are_allowed() {
    assert_eq!(
        endpoint("https://server.example:8000/").unwrap(),
        "https://server.example:8000"
    );
    assert_eq!(
        endpoint("http://127.0.0.1:8000").unwrap(),
        "http://127.0.0.1:8000"
    );
    for invalid in [
        "http://192.168.1.1:8000",
        "http://example.org",
        "https://user:pass@example.org",
        "https://example.org/api",
        "https://example.org/?password=x",
        "https://example.org/#x",
        "file:///a",
        "mariadb://db:3306",
        "https://example.org/../",
    ] {
        assert!(endpoint(invalid).is_err(), "{invalid}");
    }
}

#[test]
fn stale_session_cannot_access_a_different_workspace() {
    let store = Server::default();
    let mut first = Session::new("https://first.example", 10).unwrap();
    first.username = "one".into();
    let key = first.key.clone();
    store.replace(None, Some(first)).unwrap();
    let other = Session::new("https://second.example", 10).unwrap();
    assert!(store.replace(Some(&key), Some(other)).is_err());
    assert_eq!(store.session(&key).unwrap().username, "one");
    store.replace(Some(&key), None).unwrap();
    assert!(store.session(&key).is_err());
}

#[test]
fn never_write_sheets_or_pages_without_a_valid_revision() {
    let mut p = json!({"id":8,"page_type":"sheet","title":"Example","content":"Body","revision":"a".repeat(64)});
    assert!(page(&p, Some(8)).is_err());
    p["page_type"] = json!("markdown");
    assert!(page(&p, Some(9)).is_err());
    p["revision"] = Value::Null;
    assert!(page(&p, Some(8)).is_err());
    assert!(revision(&"G".repeat(64)).is_err());
}

struct Exchange(&'static str, Value, u16, Value);
fn mock(exchanges: Vec<Exchange>) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let worker = thread::spawn(move || {
        for Exchange(route, expected, code, result) in exchanges {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line.trim(), format!("{route} HTTP/1.1"));
            let mut length = 0;
            let mut auth = None;
            loop {
                line.clear();
                assert!(reader.read_line(&mut line).unwrap() > 0);
                if line.trim().is_empty() {
                    break;
                }
                let (key, value) = line.trim().split_once(':').unwrap();
                if key.eq_ignore_ascii_case("content-length") {
                    length = value.trim().parse().unwrap();
                }
                if key.eq_ignore_ascii_case("authorization") {
                    auth = Some(value.trim().to_owned());
                }
            }
            if matches!(route, "POST /api/login" | "GET /api/health") {
                assert!(auth.is_none());
            } else {
                assert_eq!(auth.as_deref(), Some("Bearer test-token"));
            }
            let mut bytes = vec![0; length];
            reader.read_exact(&mut bytes).unwrap();
            let actual: Value = if length == 0 {
                Value::Null
            } else {
                serde_json::from_slice(&bytes).unwrap()
            };
            assert_eq!(actual, expected);
            if code == 0 {
                continue;
            } // The server received the write but the response was lost.
            let body = result.to_string();
            write!(socket,"HTTP/1.1 {code} Mock\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
        }
    });
    (address, worker)
}

#[test]
fn connector_uses_existing_doc_and_journal_routes() {
    let old = "b".repeat(64);
    let new = "c".repeat(64);
    let note =
        json!({"id":5,"title":"Test","content":"Text","page_type":"markdown","revision":old});
    let changed =
        json!({"id":5,"title":"Test","content":"Ä 😀","page_type":"markdown","revision":new});
    let update = json!({"title":"Test","content":"Ä 😀","revision":old});
    let capture = json!({"body":"Quick note"});
    let (url, worker) = mock(vec![
        Exchange(
            "GET /api/health",
            Value::Null,
            200,
            json!({"app":"1ntdb","status":"ok"}),
        ),
        Exchange(
            "POST /api/login",
            json!({"username":"alex","password":"example"}),
            200,
            json!({"username":"alex","access_token":"test-token","token_type":"bearer"}),
        ),
        Exchange(
            "GET /api/auth/me",
            Value::Null,
            200,
            json!({"username":"alex"}),
        ),
        Exchange(
            "GET /api/docart/books",
            Value::Null,
            200,
            json!([{"id":2,"name":"Notes","status_id":1}]),
        ),
        Exchange(
            "POST /api/docart/books",
            json!({"name":"New"}),
            201,
            json!({"id":3,"name":"New"}),
        ),
        Exchange(
            "GET /api/docart/books/2",
            Value::Null,
            200,
            json!({"id":2,"pages":[
            {"id":4,"title":"Grid","page_type":"sheet"},{"id":5,"title":"Test","page_type":"markdown","is_pinned":true}]}),
        ),
        Exchange(
            "GET /api/docart/books/2/pages/5",
            Value::Null,
            200,
            note.clone(),
        ),
        Exchange(
            "POST /api/docart/books/2/pages",
            json!({"title":"Test","content":"Text"}),
            201,
            note,
        ),
        Exchange(
            "PUT /api/docart/books/2/pages/5",
            update.clone(),
            200,
            changed,
        ),
        Exchange(
            "PUT /api/docart/books/2/pages/5",
            update,
            409,
            json!({"detail":"Conflict"}),
        ),
        Exchange("POST /api/journal", capture.clone(), 201, json!({"id":21})),
        Exchange(
            "GET /api/journal?before=21",
            Value::Null,
            200,
            json!([{"id":20,"entry_at":"2026-03-02T18:00:00Z",
            "body":"Event","context_ref":"1234","titles":{"1234":"Example"}}]),
        ),
        Exchange(
            "GET /api/docart/books",
            Value::Null,
            401,
            json!({"detail":"Expired"}),
        ),
        Exchange("POST /api/journal", capture, 0, Value::Null),
    ]);
    block_on(async {
        assert!(server_check(url.clone(), 5)
            .await
            .unwrap()
            .contains("1ntdb"));
        let mut session = Session::new(&url, 5).unwrap();
        session.login("alex", "example").await.unwrap();
        let books = session.perform(Action::Books).await.unwrap();
        assert_eq!(books[0]["id"], "2");
        assert_eq!(
            session
                .perform(Action::CreateBook {
                    title: "New".into()
                })
                .await
                .unwrap(),
            "3"
        );
        let pages = session.perform(Action::Pages { book: 2 }).await.unwrap();
        assert_eq!(pages[0]["unsupported"], true);
        assert_eq!(pages[1]["pinned"], true);
        let opened = session
            .perform(Action::Open { book: 2, id: 5 })
            .await
            .unwrap();
        assert_eq!(opened["revision"], old);
        session
            .perform(Action::Write {
                book: 2,
                title: "Test".into(),
                content: "Text".into(),
                existing: None,
            })
            .await
            .unwrap();
        let edit = || Action::Write {
            book: 2,
            title: "Test".into(),
            content: "Ä 😀".into(),
            existing: Some(Edit {
                id: 5,
                revision: old.clone(),
            }),
        };
        assert_eq!(session.perform(edit()).await.unwrap()["revision"], new);
        assert!(session
            .perform(edit())
            .await
            .unwrap_err()
            .contains("Save as copy"));
        let quick = || Action::Capture {
            body: " Quick note ".into(),
        };
        session.perform(quick()).await.unwrap();
        let events = session
            .perform(Action::History { before: Some(21) })
            .await
            .unwrap();
        assert_eq!(events[0]["references"][0], "1234 · Example");
        assert!(session
            .perform(Action::Books)
            .await
            .unwrap_err()
            .contains("expired"));
        assert_eq!(session.perform(quick()).await.unwrap_err(), UNCERTAIN);
    });
    worker.join().unwrap();
}

#[test]
fn rejected_login_and_redirection_do_not_establish_a_session() {
    let (url, worker) = mock(vec![
        Exchange(
            "POST /api/login",
            json!({"username":"alex","password":"example"}),
            401,
            json!({"detail":"Private response"}),
        ),
        Exchange("GET /api/health", Value::Null, 307, Value::Null),
    ]);
    block_on(async {
        let mut client = Session::new(&url, 5).unwrap();
        let problem = client.login("alex", "example").await.unwrap_err();
        assert!(problem.contains("Incorrect"));
        assert!(!problem.contains("Private response"));
        assert!(client.token.is_empty());
        assert!(server_check(url, 5)
            .await
            .unwrap_err()
            .contains("redirects"));
    });
    worker.join().unwrap();
}
