use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use chrono::{Duration as ChronoDuration, NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::dates;
use crate::parse::{sval, truthy};

pub const BASE: &str = "https://be.mystudylife.com";
pub const WEB_ORIGIN: &str = "https://web.mystudylife.com";
pub const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/156.0.0.0 Safari/537.36";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Login(String),
    AuthExpired(String),
    Msl(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Login(m) | Error::AuthExpired(m) | Error::Msl(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for Error {}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct User {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub first_name: String,
    #[serde(default)]
    pub last_name: String,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub is_subscribed: bool,
    #[serde(default = "default_true")]
    pub using_password: bool,
}

impl Default for User {
    fn default() -> Self {
        User {
            id: String::new(),
            email: String::new(),
            first_name: String::new(),
            last_name: String::new(),
            provider: String::new(),
            is_subscribed: false,
            using_password: true,
        }
    }
}

impl User {
    pub fn name(&self) -> String {
        let full = format!("{} {}", self.first_name, self.last_name)
            .trim()
            .to_string();
        if full.is_empty() {
            self.email.clone()
        } else {
            full
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    #[serde(default)]
    pub user: User,
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: String,
    #[serde(default)]
    pub saved_at: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Credentials {
    pub email: String,
    pub password: String,
    pub provider: String,
}

impl Credentials {
    pub fn new(email: &str, password: &str) -> Self {
        Credentials {
            email: email.to_string(),
            password: password.to_string(),
            provider: "email".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Subject {
    pub id: String,
    pub name: String,
}

#[derive(Default)]
pub struct NewTask<'a> {
    pub title: &'a str,
    pub due: Option<NaiveDate>,
    pub subject_id: Option<&'a str>,
    pub description: &'a str,
    pub start: Option<NaiveDateTime>,
    pub end: Option<NaiveDateTime>,
    pub external_id: Option<&'a str>,
    pub source: Option<&'a str>,
}

#[derive(Default)]
pub struct TaskUpdate<'a> {
    pub title: Option<&'a str>,
    pub due: Option<NaiveDate>,
    pub description: Option<&'a str>,
    pub subject_id: Option<&'a str>,
}

fn epoch_now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn config_dir() -> PathBuf {
    match std::env::var("MSL_CONFIG_DIR") {
        Ok(v) if !v.is_empty() => PathBuf::from(v),
        _ => home().join(".config").join("msl"),
    }
}

pub fn path(name: &str) -> PathBuf {
    config_dir().join(name)
}

pub fn load_credentials() -> BTreeMap<String, String> {
    let config_path = match std::env::var("MSL_CONFIG") {
        Ok(v) if !v.is_empty() => PathBuf::from(v),
        _ => path("config"),
    };
    let mut out = BTreeMap::new();
    let Ok(text) = std::fs::read_to_string(&config_path) else {
        return out;
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim().trim_matches('"').trim_matches('\'');
        out.insert(k.trim().to_lowercase(), v.to_string());
    }
    out
}

pub fn save_session(session: &Session) -> Result<(), Error> {
    let dir = config_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| Error::Msl(format!("could not create {}: {e}", dir.display())))?;
    let target = dir.join("session.json");
    let tmp = dir.join("session.json.tmp");
    let text = serde_json::to_string_pretty(session).map_err(|e| Error::Msl(e.to_string()))?;
    {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp).map_err(|e| Error::Msl(e.to_string()))?;
        file.write_all(text.as_bytes())
            .map_err(|e| Error::Msl(e.to_string()))?;
    }
    std::fs::rename(&tmp, &target).map_err(|e| Error::Msl(e.to_string()))?;
    Ok(())
}

pub fn load_session() -> Option<Session> {
    let file = path("session.json");
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            eprintln!("ignoring unreadable session file {}: {e}", file.display());
            return None;
        }
    };
    match serde_json::from_str(&text) {
        Ok(session) => Some(session),
        Err(e) => {
            eprintln!("ignoring corrupt session file {}: {e}", file.display());
            None
        }
    }
}

pub fn clear_session() {
    let _ = std::fs::remove_file(path("session.json"));
}

pub fn token_alive(token: &str) -> bool {
    let Some(body) = token.split('.').nth(1) else {
        return false;
    };
    let Ok(bytes) =
        base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(body.trim_end_matches('='))
    else {
        return false;
    };
    let Ok(claims) = serde_json::from_slice::<Value>(&bytes) else {
        return false;
    };
    let exp = claims.get("exp").and_then(Value::as_f64).unwrap_or(0.0);
    exp - 60.0 > epoch_now()
}

fn encode_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn truthy_opt(value: Option<&Value>) -> bool {
    value.map(truthy).unwrap_or(false)
}

fn message(payload: &Value) -> String {
    match payload.get("message") {
        Some(Value::Array(items)) => items.iter().map(sval).collect::<Vec<_>>().join("; "),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

fn user_from(value: Option<&Value>) -> User {
    match value {
        Some(v) => serde_json::from_value(v.clone()).unwrap_or_default(),
        None => User::default(),
    }
}

fn meta_title(task: &Value) -> String {
    task.get("meta_data")
        .and_then(|m| m.get("title"))
        .map(sval)
        .unwrap_or_default()
}

fn split_base(base: &str) -> Option<(String, String)> {
    let (scheme, rest) = base.trim().split_once("://")?;
    let scheme = scheme.to_lowercase();
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let host = if let Some(stripped) = authority.strip_prefix('[') {
        let end = stripped.find(']')?;
        format!("[{}]", &stripped[..end]).to_lowercase()
    } else {
        authority.split(':').next()?.to_lowercase()
    };
    Some((scheme, host))
}

fn is_loopback(host: &str) -> bool {
    host == "localhost" || host == "127.0.0.1" || host == "[::1]"
}

fn is_trusted_host(host: &str) -> bool {
    is_loopback(host) || host == "mystudylife.com" || host.ends_with(".mystudylife.com")
}

pub fn validate_base(base: &str) -> Result<(), Error> {
    let trimmed = base.trim();
    if trimmed.is_empty() {
        return Err(Error::Login("base URL must not be empty".to_string()));
    }
    if trimmed.contains('?') || trimmed.contains('#') || trimmed.contains('@') {
        return Err(Error::Login(format!("invalid base URL: {trimmed}")));
    }
    let Some((scheme, host)) = split_base(trimmed) else {
        return Err(Error::Login(format!("invalid base URL: {trimmed}")));
    };
    match scheme.as_str() {
        "https" => Ok(()),
        "http" if is_loopback(&host) => Ok(()),
        "http" => Err(Error::Login(format!(
            "refusing plain http for non-loopback host {host}; use https"
        ))),
        other => Err(Error::Login(format!(
            "unsupported URL scheme '{other}' in base URL"
        ))),
    }
}

pub struct Client {
    base: String,
    trusted: bool,
    agent: ureq::Agent,
    pub session: Option<Session>,
}

impl Client {
    pub fn new(base: &str) -> Self {
        let trimmed = base.trim_end_matches('/');
        let trusted = match split_base(trimmed) {
            Some((scheme, host)) => {
                is_trusted_host(&host) && (scheme == "https" || is_loopback(&host))
            }
            None => false,
        };
        Client {
            base: trimmed.to_string(),
            trusted,
            agent: ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(30))
                .build(),
            session: None,
        }
    }

    pub fn try_new(base: &str) -> Result<Self, Error> {
        validate_base(base)?;
        Ok(Self::new(base))
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    fn raw_request(
        &self,
        method: &str,
        path: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
        auth: bool,
    ) -> Result<(u16, Value), Error> {
        let mut url = format!("{}{}", self.base, path);
        if !query.is_empty() {
            let pairs: Vec<String> = query
                .iter()
                .map(|(k, v)| format!("{}={}", encode_component(k), encode_component(v)))
                .collect();
            url.push('?');
            url.push_str(&pairs.join("&"));
        }
        let mut req = self
            .agent
            .request(method, &url)
            .set("Accept", "application/json")
            .set("Content-Type", "application/json")
            .set("Origin", WEB_ORIGIN)
            .set("Referer", &format!("{WEB_ORIGIN}/"))
            .set("User-Agent", USER_AGENT);
        if auth {
            if !self.trusted {
                return Err(Error::Login(format!(
                    "refusing to send session tokens to untrusted base URL {}",
                    self.base
                )));
            }
            let token = self
                .session
                .as_ref()
                .map(|s| s.access_token.clone())
                .unwrap_or_default();
            if token.is_empty() {
                return Err(Error::Login("not logged in".to_string()));
            }
            req = req.set("Authorization", &format!("Bearer {token}"));
        }
        let response = match body {
            Some(payload) => req.send_json(payload.clone()),
            None => req.call(),
        };
        let response = match response {
            Ok(r) => r,
            Err(ureq::Error::Status(_, r)) => r,
            Err(e) => return Err(Error::Msl(e.to_string())),
        };
        let status = response.status();
        let text = response
            .into_string()
            .map_err(|e| Error::Msl(e.to_string()))?;
        let payload: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(_) => return Err(Error::Msl(format!("HTTP {status}: response was not JSON"))),
        };
        let payload = if payload.is_object() {
            payload
        } else {
            json!({"success": true, "data": payload})
        };
        Ok((status, payload))
    }

    fn data(&self, status: u16, payload: &Value) -> Result<Value, Error> {
        let msg = message(payload);
        if status == 401 || msg.contains("Token Verification Failed") {
            let m = if msg.is_empty() {
                "token rejected".to_string()
            } else {
                msg
            };
            return Err(Error::AuthExpired(m));
        }
        if !(200..300).contains(&status) {
            return Err(Error::Msl(if msg.is_empty() {
                format!("HTTP {status}")
            } else {
                msg
            }));
        }
        if !truthy_opt(payload.get("success")) {
            let m = message(payload);
            let m = if m.is_empty() {
                format!("HTTP {status}")
            } else {
                m
            };
            return Err(Error::Msl(m));
        }
        Ok(payload.get("data").cloned().unwrap_or(Value::Null))
    }

    pub fn login(&mut self, creds: &Credentials) -> Result<Session, Error> {
        let provider = if creds.provider.is_empty() {
            "email"
        } else {
            creds.provider.as_str()
        };
        let body = json!({
            "email": creds.email,
            "password": creds.password,
            "provider": provider,
        });
        let (status, payload) = self.raw_request("POST", "/auth/login", &[], Some(&body), false)?;
        if !(200..300).contains(&status) || !truthy_opt(payload.get("success")) {
            let m = message(&payload);
            return Err(Error::Login(if m.is_empty() {
                "login failed".to_string()
            } else {
                m
            }));
        }
        let data = payload.get("data").cloned().unwrap_or(Value::Null);
        let session = Session {
            user: user_from(data.get("user")),
            access_token: data.get("accessToken").map(sval).unwrap_or_default(),
            refresh_token: data.get("refreshToken").map(sval).unwrap_or_default(),
            saved_at: epoch_now(),
        };
        self.session = Some(session.clone());
        Ok(session)
    }

    pub fn refresh(&mut self, refresh_token: &str) -> Result<Session, Error> {
        let body = json!({"refreshToken": refresh_token});
        let (status, payload) =
            self.raw_request("POST", "/auth/refresh-token", &[], Some(&body), false)?;
        if !(200..300).contains(&status) || !truthy_opt(payload.get("success")) {
            let m = message(&payload);
            return Err(Error::AuthExpired(if m.is_empty() {
                "refresh token rejected".to_string()
            } else {
                m
            }));
        }
        let data = payload.get("data").cloned().unwrap_or(Value::Null);
        let Some(session) = self.session.as_mut() else {
            return Err(Error::AuthExpired("no session to refresh".to_string()));
        };
        session.access_token = data.get("accessToken").map(sval).unwrap_or_default();
        if let Some(rt) = data.get("refreshToken") {
            if truthy(rt) {
                session.refresh_token = sval(rt);
            }
        }
        session.saved_at = epoch_now();
        Ok(session.clone())
    }

    pub fn ensure_session(&mut self, creds: Option<&Credentials>) -> Result<Session, Error> {
        self.ensure_session_with(creds, token_alive)
    }

    pub fn ensure_session_with(
        &mut self,
        creds: Option<&Credentials>,
        alive: impl Fn(&str) -> bool,
    ) -> Result<Session, Error> {
        let cached = load_session();
        if let Some(c) = &cached {
            if !c.access_token.is_empty() && alive(&c.access_token) {
                self.session = Some(c.clone());
                return Ok(c.clone());
            }
        }
        if let Some(c) = cached {
            if !c.refresh_token.is_empty() {
                self.session = Some(c.clone());
                match self.refresh(&c.refresh_token) {
                    Ok(session) => {
                        save_session(&session)?;
                        return Ok(session);
                    }
                    Err(Error::AuthExpired(_)) => {}
                    Err(e) => return Err(e),
                }
            }
        }
        let Some(creds) = creds else {
            return Err(Error::Login(
                "session expired and no credentials to re-login with".to_string(),
            ));
        };
        let session = self.login(creds)?;
        save_session(&session)?;
        Ok(session)
    }

    pub fn get(&self, path: &str, params: &[(&str, String)]) -> Result<Value, Error> {
        let (status, payload) = self.raw_request("GET", path, params, None, true)?;
        self.data(status, &payload)
    }

    pub fn dashboard(&self) -> Result<Value, Error> {
        let value = self.get("/user-calendar/dashboard", &[])?;
        Ok(if value.is_object() { value } else { json!({}) })
    }

    pub fn calendar(&self, start: NaiveDate, end: NaiveDate) -> Result<Vec<Value>, Error> {
        let (start, end) = if end < start {
            (end, start)
        } else {
            (start, end)
        };
        let value = self.get(
            "/user-calendar/calendar",
            &[
                ("start_date", dates::date_iso(start)),
                ("end_date", dates::date_iso(end + ChronoDuration::days(1))),
            ],
        )?;
        Ok(value.as_array().cloned().unwrap_or_default())
    }

    pub fn activities(&self, entity_type: &str) -> Result<Vec<Value>, Error> {
        let params: Vec<(&str, String)> = vec![
            ("entity_type", entity_type.to_uppercase()),
            ("page", "1".to_string()),
            ("limit", "100".to_string()),
            ("order", "asc".to_string()),
        ];
        let value = self.get("/user-calendar/activities", &params)?;
        Ok(value.as_array().cloned().unwrap_or_default())
    }

    pub fn tasks(&self) -> Result<Vec<Value>, Error> {
        self.tasks_window(90, 365)
    }

    pub fn tasks_window(&self, lookback: i64, lookahead: i64) -> Result<Vec<Value>, Error> {
        let today = dates::today();
        let rows = self.calendar(
            today - ChronoDuration::days(lookback),
            today + ChronoDuration::days(lookahead),
        )?;
        let mut seen: Vec<Value> = Vec::new();
        let mut keys: HashSet<String> = HashSet::new();
        for row in rows {
            let entity = row
                .get("entity_type")
                .map(sval)
                .unwrap_or_default()
                .to_uppercase();
            if entity != "TASK" {
                continue;
            }
            let id = row.get("id").map(sval).unwrap_or_default();
            let key = if id.is_empty() {
                row.get("schedule_id").map(sval).unwrap_or_default()
            } else {
                id
            };
            if !key.is_empty() && keys.insert(key) {
                seen.push(row);
            }
        }
        Ok(seen)
    }

    pub fn exams(&self) -> Result<Vec<Value>, Error> {
        self.activities("EXAM")
    }

    pub fn profile(&self) -> Result<Value, Error> {
        let value = self.get("/user/profile", &[])?;
        Ok(if value.is_object() { value } else { json!({}) })
    }

    fn post(&self, path: &str, body: &Value) -> Result<Value, Error> {
        let (status, payload) = self.raw_request("POST", path, &[], Some(body), true)?;
        let data = self.data(status, &payload)?;
        Ok(if data.is_object() { data } else { json!({}) })
    }

    pub fn create_task(&self, req: &NewTask<'_>) -> Result<Value, Error> {
        let when: Option<NaiveDateTime> = req
            .start
            .or_else(|| req.due.and_then(|d| d.and_hms_opt(0, 0, 0)));
        let mut meta = Map::new();
        meta.insert("title".to_string(), json!(req.title.trim()));
        meta.insert("type".to_string(), json!("revision"));
        if !req.description.is_empty() {
            meta.insert("description".to_string(), json!(req.description));
        }
        if let Some(external_id) = req.external_id {
            if !external_id.is_empty() {
                meta.insert("external_id".to_string(), json!(external_id));
            }
        }
        if let Some(source) = req.source {
            if !source.is_empty() {
                meta.insert("source".to_string(), json!(source));
            }
        }
        let mut body = Map::new();
        body.insert("entity_type".to_string(), json!("TASK"));
        body.insert("type".to_string(), json!("ONCE"));
        body.insert("is_reoccuring".to_string(), json!(false));
        body.insert("meta_data".to_string(), Value::Object(meta));
        body.insert("task_has_time".to_string(), json!(req.start.is_some()));
        if let Some(subject_id) = req.subject_id {
            if !subject_id.is_empty() {
                body.insert("subject_id".to_string(), json!(subject_id));
            }
        }
        if let Some(when) = when {
            let stamp = dates::stamp(when);
            body.insert("due_date".to_string(), json!(stamp));
            body.insert("start_time".to_string(), json!(stamp));
        }
        if let Some(end) = req.end {
            body.insert("end_time".to_string(), json!(dates::stamp(end)));
        }
        self.post("/user-schedule", &Value::Object(body))
    }

    pub fn set_task_done(&self, occurrence_id: &str, done: bool) -> Result<Value, Error> {
        let verb = if done {
            "task-completed"
        } else {
            "task-incompleted"
        };
        let value = self.get(
            &format!("/user-calendar/{verb}/{}", encode_component(occurrence_id)),
            &[],
        )?;
        Ok(if value.is_object() {
            value
        } else {
            json!({"ok": true})
        })
    }

    pub fn update_task(&self, task: &Value, update: &TaskUpdate<'_>) -> Result<Value, Error> {
        let mut meta = task
            .get("meta_data")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        if let Some(title) = update.title {
            meta.insert("title".to_string(), json!(title.trim()));
        }
        if let Some(description) = update.description {
            meta.insert("description".to_string(), json!(description));
        }
        let mut start = task.get("start_time").cloned().unwrap_or(Value::Null);
        if let Some(due) = update.due {
            start = json!(format!("{}T00:00:00.000", dates::date_iso(due)));
        }
        let mut body = Map::new();
        body.insert("entity_type".to_string(), json!("TASK"));
        let kind = task
            .get("type")
            .filter(|v| truthy(v))
            .cloned()
            .unwrap_or_else(|| json!("ONCE"));
        body.insert("type".to_string(), kind);
        body.insert(
            "is_reoccuring".to_string(),
            json!(truthy_opt(task.get("is_reoccuring"))),
        );
        body.insert(
            "task_has_time".to_string(),
            json!(truthy_opt(task.get("task_has_time"))),
        );
        body.insert("meta_data".to_string(), Value::Object(meta));
        body.insert("start_time".to_string(), start.clone());
        body.insert("due_date".to_string(), start);
        if let Some(end) = task.get("end_time") {
            if truthy(end) {
                body.insert("end_time".to_string(), end.clone());
            }
        }
        let subject = match update.subject_id {
            Some(id) => Some(Value::String(id.to_string())),
            None => task.get("subject_id").cloned(),
        };
        if let Some(subject) = subject {
            if truthy(&subject) {
                body.insert("subject_id".to_string(), subject);
            }
        }
        let schedule_id = task.get("schedule_id").map(sval).unwrap_or_default();
        let (status, payload) = self.raw_request(
            "PATCH",
            &format!("/user-schedule/{}", encode_component(&schedule_id)),
            &[],
            Some(&Value::Object(body)),
            true,
        )?;
        let data = self.data(status, &payload)?;
        Ok(if data.is_object() { data } else { json!({}) })
    }

    pub fn move_task(&self, task: &Value, due: NaiveDate) -> Result<Value, Error> {
        self.update_task(
            task,
            &TaskUpdate {
                due: Some(due),
                ..Default::default()
            },
        )
    }

    pub fn delete_task(&self, schedule_id: &str) -> Result<Value, Error> {
        let (status, payload) = self.raw_request(
            "DELETE",
            &format!("/user-schedule/{}", encode_component(schedule_id)),
            &[],
            None,
            true,
        )?;
        let data = self.data(status, &payload)?;
        Ok(if data.is_object() {
            data
        } else {
            json!({"ok": true})
        })
    }

    pub fn find_task(&self, needle: &str) -> Result<Vec<Value>, Error> {
        let needle = needle.trim().to_lowercase();
        let tasks = self.tasks()?;
        Ok(tasks
            .into_iter()
            .filter(|t| meta_title(t).to_lowercase().contains(&needle))
            .collect())
    }

    pub fn find_by_external_id(&self, external_id: &str) -> Result<Option<Value>, Error> {
        let tasks = self.tasks()?;
        Ok(tasks.into_iter().find(|t| {
            t.get("meta_data")
                .and_then(|m| m.get("external_id"))
                .filter(|v| truthy(v))
                .map(sval)
                .as_deref()
                == Some(external_id)
        }))
    }

    pub fn subjects(&self) -> Result<Vec<Subject>, Error> {
        let today = dates::today();
        let mut seen: Vec<Subject> = Vec::new();
        let mut ids: HashSet<String> = HashSet::new();
        for item in self.calendar(
            today - ChronoDuration::days(14),
            today + ChronoDuration::days(14),
        )? {
            let subject_id = item
                .get("subject_id")
                .filter(|v| truthy(v))
                .map(sval)
                .unwrap_or_default();
            let name = item
                .get("subject")
                .and_then(|s| s.get("name"))
                .filter(|v| truthy(v))
                .map(sval)
                .unwrap_or_default();
            if !subject_id.is_empty() && !name.is_empty() && ids.insert(subject_id.clone()) {
                seen.push(Subject {
                    id: subject_id,
                    name,
                });
            }
        }
        Ok(seen)
    }
}

fn read_line() -> String {
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    line
}

#[cfg(unix)]
fn read_secret() -> String {
    use std::os::unix::io::AsRawFd;
    let stdin = std::io::stdin();
    let fd = stdin.as_raw_fd();
    let mut term = unsafe { std::mem::zeroed::<libc::termios>() };
    if unsafe { libc::tcgetattr(fd, &mut term) } != 0 {
        return read_line();
    }
    let original = term;
    term.c_lflag &= !libc::ECHO;
    unsafe { libc::tcsetattr(fd, libc::TCSANOW, &term) };
    let line = read_line();
    unsafe { libc::tcsetattr(fd, libc::TCSANOW, &original) };
    println!();
    line
}

#[cfg(not(unix))]
fn read_secret() -> String {
    read_line()
}

pub fn resolve_credentials(
    email: Option<&str>,
    password: Option<&str>,
    prompt: bool,
) -> Result<Credentials, Error> {
    let cfg = load_credentials();
    let env_or = |key: &str| std::env::var(key).ok().filter(|v| !v.is_empty());
    let mail = email
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| env_or("MSL_EMAIL"))
        .or_else(|| cfg.get("email").cloned())
        .unwrap_or_default()
        .trim()
        .to_string();
    let mut pw = password
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| env_or("MSL_PASSWORD"))
        .or_else(|| cfg.get("password").cloned())
        .unwrap_or_default();
    let provider = env_or("MSL_PROVIDER")
        .or_else(|| cfg.get("provider").cloned().filter(|v| !v.is_empty()))
        .unwrap_or_else(|| "email".to_string());
    let mut mail = mail;
    if prompt && mail.is_empty() {
        print!("MyStudyLife email: ");
        let _ = std::io::stdout().flush();
        mail = read_line().trim().to_string();
    }
    if prompt && pw.is_empty() {
        print!("MyStudyLife password: ");
        let _ = std::io::stdout().flush();
        pw = read_secret().trim_end_matches(['\r', '\n']).to_string();
    }
    if mail.is_empty() || pw.is_empty() {
        return Err(Error::Login(format!(
            "no credentials: pass --email/--password, set MSL_EMAIL/MSL_PASSWORD, or write {} with email=/password= lines",
            path("config").display()
        )));
    }
    Ok(Credentials {
        email: mail,
        password: pw,
        provider,
    })
}
