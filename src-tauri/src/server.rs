//! Online workspace. No SQL or filesystem operations belong in this module.
#[cfg(test)]
mod tests;
use crate::{name, Result};
use reqwest::{redirect, Client, Method, Url};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::State;
use uuid::Uuid;

const BOOKS: &str = "/api/docart/books";
const INVALID: &str = "Unexpected 1ntdb response. Check the server address and version.";
const CHANGED: &str = "The server session changed. Reopen the workspace.";
const UNCERTAIN: &str = "Save not confirmed. Check the server before trying again.";

#[derive(Default)]
pub struct Server(Mutex<Option<Arc<Session>>>);

struct Session {
    key: String,
    base: String,
    client: Client,
    username: String,
    token: String,
}

fn endpoint(input: &str) -> Result<String> {
    let bad =
        "Enter the 1ntdb HTTPS address including the port, without a path, credentials or /api.";
    let input = input.trim();
    let url = Url::parse(input).map_err(|_| bad)?;
    let local = matches!(url.host_str(), Some("127.0.0.1" | "[::1]"));
    if !(url.scheme() == "https" || (local && url.scheme() == "http"))
        || !url.has_host()
        || url.path() != "/"
        || url.port() == Some(0)
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || input.contains(['@', '\\'])
        || input.chars().any(char::is_whitespace)
        || input
            .split_once("://")
            .is_none_or(|(_, rest)| rest.trim_end_matches('/').contains('/'))
    {
        return Err(bad.into());
    }
    Ok(url.origin().ascii_serialization())
}

fn id(value: &Value) -> Result<u64> {
    value["id"]
        .as_u64()
        .filter(|n| *n > 0)
        .ok_or_else(|| INVALID.into())
}
fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value[key].as_str().ok_or_else(|| INVALID.into())
}
fn rows(value: &Value) -> Result<&[Value]> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| INVALID.into())
}
fn revision(value: &str) -> Result<&str> {
    if value.len() == 64
        && value
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        Ok(value)
    } else {
        Err("Missing or invalid server revision. This page cannot be edited.".into())
    }
}
fn page(value: &Value, expected: Option<u64>) -> Result<Value> {
    let number = id(value)?;
    if expected.is_some_and(|n| n != number) || value["page_type"] != "markdown" {
        return Err("Only Markdown pages can be opened in this version.".into());
    }
    Ok(json!({"id":number.to_string(),"title":text(value,"title")?,
        "content":text(value,"content")?,"revision":revision(text(value,"revision")?)?}))
}

impl Session {
    fn new(address: &str, timeout: u64) -> Result<Self> {
        let base = endpoint(address)?;
        if !(3..=90).contains(&timeout) {
            return Err("Choose a timeout between 3 and 90 seconds.".into());
        }
        let client = Client::builder()
            .redirect(redirect::Policy::none())
            .retry(reqwest::retry::never())
            .no_proxy()
            .timeout(Duration::from_secs(timeout))
            .build()
            .map_err(|_| "Could not initialize the server client.")?;
        Ok(Self {
            key: Uuid::new_v4().to_string(),
            base,
            client,
            username: String::new(),
            token: String::new(),
        })
    }

    async fn request(&self, method: Method, path: &str, data: Option<Value>) -> Result<Value> {
        let writing = method != Method::GET && path != "/api/login";
        let lost = if writing {
            UNCERTAIN
        } else {
            "Connection failed. Check the address, network and certificate."
        };
        let mut req = self.client.request(method, format!("{}{path}", self.base));
        if !self.token.is_empty() {
            req = req.bearer_auth(&self.token);
        }
        if let Some(body) = data {
            req = req
                .header("Content-Type", "application/json")
                .body(body.to_string());
        }
        let mut res = req.send().await.map_err(|_| lost)?;
        match res.status().as_u16() {
            200 | 201 => (),
            300..=399 => {
                return Err("The address redirects. Enter the final 1ntdb server address.".into())
            }
            401 if path == "/api/login" => return Err("Incorrect username or password.".into()),
            401 => return Err("Session expired. Open Connection and sign in again.".into()),
            403 => return Err("Access denied by the server.".into()),
            404 => return Err("Server route or record not found. Refresh the library.".into()),
            409 => {
                return Err(
                    "The server page has changed. Save as copy or reload to discard your edits."
                        .into(),
                )
            }
            422 => {
                return Err(
                    "The server rejected the input. Check the fields and their lengths.".into(),
                )
            }
            429 => {
                return Err("Too many attempts. Wait a few minutes before signing in again.".into())
            }
            500..=599 if writing => return Err(UNCERTAIN.into()),
            code => return Err(format!("Server returned HTTP {code}.")),
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = res.chunk().await.map_err(|_| lost)? {
            if bytes.len() + chunk.len() > 12 * 1024 * 1024 {
                return Err("Server response too large.".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| if writing { UNCERTAIN } else { INVALID }.into())
    }

    async fn get(&self, path: &str) -> Result<Value> {
        self.request(Method::GET, path, None).await
    }

    async fn login(&mut self, user: &str, password: &str) -> Result<()> {
        let user = name(user, 100)?;
        if password.is_empty() || password.chars().count() > 256 {
            return Err("Enter a password of 1–256 characters.".into());
        }
        let login = self
            .request(
                Method::POST,
                "/api/login",
                Some(json!({"username":user,"password":password})),
            )
            .await?;
        let token = text(&login, "access_token")?;
        if token.is_empty() || !text(&login, "token_type")?.eq_ignore_ascii_case("bearer") {
            return Err(INVALID.into());
        }
        self.token = token.into();
        let profile = self.get("/api/auth/me").await?;
        self.username = name(text(&profile, "username")?, 100)?.into();
        if self.username.to_lowercase() != user.to_lowercase() {
            return Err("Unexpected server account.".into());
        }
        Ok(())
    }

    async fn perform(&self, action: Action) -> Result<Value> {
        match action {
            Action::Books => {
                let books = self.get(BOOKS).await?;
                let mut out = vec![];
                for b in rows(&books)? {
                    if b["status_id"] == 4 {
                        continue;
                    }
                    out.push(json!({"id":id(b)?.to_string(),"name":text(b,"name")?,
                        "pages":null,"archived":false,"news_enabled":null}));
                }
                Ok(Value::Array(out))
            }
            Action::CreateBook { title } => {
                let book = self
                    .request(Method::POST, BOOKS, Some(json!({"name":name(&title,120)?})))
                    .await?;
                Ok(json!(id(&book)?.to_string()))
            }
            Action::Pages { book } => {
                let detail = self.get(&format!("{BOOKS}/{book}")).await?;
                if id(&detail)? != book {
                    return Err(INVALID.into());
                }
                let mut out = vec![];
                for p in rows(&detail["pages"])? {
                    out.push(json!({"id":id(p)?.to_string(),"name":text(p,"title")?,
                        "unsupported":p["page_type"]!="markdown","pinned":p["is_pinned"]==true}));
                }
                Ok(Value::Array(out))
            }
            Action::Open { book, id } => page(
                &self.get(&format!("{BOOKS}/{book}/pages/{id}")).await?,
                Some(id),
            ),
            Action::Write {
                book,
                title,
                content,
                existing,
            } => {
                if content.contains('\0') || content.chars().count() > 1_000_000 {
                    return Err("Invalid text or page exceeds 1,000,000 characters.".into());
                }
                let mut body = json!({"title":name(&title,255)?,"content":content});
                let mut path = format!("{BOOKS}/{book}/pages");
                let method = if let Some(ref edit) = existing {
                    body["revision"] = json!(revision(&edit.revision)?);
                    path.push_str(&format!("/{}", edit.id));
                    Method::PUT
                } else {
                    Method::POST
                };
                let result = self.request(method, &path, Some(body.clone())).await?;
                let saved = page(&result, existing.map(|e| e.id)).map_err(|_| UNCERTAIN)?;
                if saved["content"] != body["content"] || saved["title"] != body["title"] {
                    return Err(UNCERTAIN.into());
                }
                Ok(saved)
            }
            Action::Capture { body } => {
                let body = body.trim();
                if body.is_empty() || body.contains('\0') || body.chars().count() > 10_000 {
                    return Err("Enter a note of 1–10,000 characters.".into());
                }
                let result = self
                    .request(Method::POST, "/api/journal", Some(json!({"body":body})))
                    .await?;
                id(&result).map_err(|_| UNCERTAIN)?;
                Ok(Value::Null)
            }
            Action::History { before } => {
                let path = before
                    .map(|n| format!("/api/journal?before={n}"))
                    .unwrap_or_else(|| "/api/journal".into());
                let entries = self.get(&path).await?;
                let mut out = vec![];
                for e in rows(&entries)? {
                    let references: Vec<_> = ["context_ref", "target_ref", "detail_ref"]
                        .iter()
                        .filter_map(|field| e[*field].as_str())
                        .map(|code| {
                            e["titles"][code]
                                .as_str()
                                .map(|t| format!("{code} · {t}"))
                                .unwrap_or_else(|| code.into())
                        })
                        .collect();
                    out.push(
                        json!({"id":id(e)?,"body":text(e,"body")?,"created_at":text(e,"entry_at")?,
                        "references":references}),
                    );
                }
                Ok(Value::Array(out))
            }
        }
    }
}

#[derive(Deserialize)]
pub struct Edit {
    id: u64,
    revision: String,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Books,
    CreateBook {
        title: String,
    },
    Pages {
        book: u64,
    },
    Open {
        book: u64,
        id: u64,
    },
    Write {
        book: u64,
        title: String,
        content: String,
        existing: Option<Edit>,
    },
    Capture {
        body: String,
    },
    History {
        before: Option<u32>,
    },
}

impl Server {
    fn session(&self, key: &str) -> Result<Arc<Session>> {
        self.0
            .lock()
            .map_err(|_| CHANGED)?
            .as_ref()
            .filter(|s| s.key == key)
            .cloned()
            .ok_or_else(|| CHANGED.into())
    }
    fn replace(&self, previous: Option<&str>, next: Option<Session>) -> Result<()> {
        let mut current = self.0.lock().map_err(|_| CHANGED)?;
        if current.as_ref().map(|s| s.key.as_str()) != previous {
            return Err(CHANGED.into());
        }
        if let (Some(old), Some(new)) = (&*current, &next) {
            if old.username != new.username || old.base != new.base {
                return Err("Reconnect to the same server and account.".into());
            }
        }
        *current = next.map(Arc::new);
        Ok(())
    }
}

#[tauri::command]
pub async fn server_check(address: String, timeout: u64) -> Result<String> {
    let client = Session::new(&address, timeout)?;
    let result = client.get("/api/health").await?;
    if result["status"] != "ok" {
        return Err(INVALID.into());
    }
    Ok(format!(
        "{} is reachable at {}",
        text(&result, "app")?,
        client.base
    ))
}

#[tauri::command]
pub async fn server_connect(
    state: State<'_, Server>,
    address: String,
    timeout: u64,
    username: String,
    password: String,
    previous: Option<String>,
) -> Result<Value> {
    let mut client = Session::new(&address, timeout)?;
    if let Some(key) = &previous {
        let old = state.session(key)?;
        if old.base != client.base || old.username != username {
            return Err("Reconnect to the same server and account.".into());
        }
    }
    client.login(&username, &password).await?;
    let books = client.perform(Action::Books).await?;
    let info =
        json!({"key":client.key,"username":client.username,"address":client.base,"books":books});
    state.replace(previous.as_deref(), Some(client))?;
    Ok(info)
}

#[tauri::command]
pub fn server_disconnect(state: State<Server>, key: String) -> Result<()> {
    state.replace(Some(&key), None)
}

#[tauri::command]
pub async fn server_action(state: State<'_, Server>, key: String, action: Action) -> Result<Value> {
    let session = state.session(&key)?;
    let result = session.perform(action).await?;
    state.session(&key)?;
    Ok(result)
}
