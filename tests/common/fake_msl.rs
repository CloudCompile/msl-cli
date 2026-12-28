use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde_json::{json, Value};

use super::data;

#[derive(Debug, Clone)]
pub struct RecordedRequest {
    pub method: String,
    pub raw_path: String,
    pub path: String,
    pub query: Vec<(String, String)>,
    pub body: Value,
    pub headers: BTreeMap<String, String>,
}

impl RecordedRequest {
    pub fn query_first(&self, key: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
}

pub struct State {
    pub requests: Vec<RecordedRequest>,
    pub tasks: Vec<Value>,
    pub refresh_calls: usize,
    pub valid_access: Vec<String>,
    pub repeat_task_occurrences: bool,
}

pub struct FakeMSL {
    pub state: Arc<Mutex<State>>,
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl FakeMSL {
    pub fn start() -> FakeMSL {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fake msl");
        let addr = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let state = Arc::new(Mutex::new(State {
            requests: Vec::new(),
            tasks: data::activities_tasks(),
            refresh_calls: 0,
            valid_access: vec![data::ACCESS.to_string()],
            repeat_task_occurrences: false,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let thread_state = Arc::clone(&state);
        let thread_stop = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            while !thread_stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let mut guard = thread_state.lock().unwrap();
                        if let Err(e) = serve(stream, &mut guard) {
                            eprintln!("fake msl request error: {e}");
                        }
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
        });
        FakeMSL {
            state,
            addr,
            stop,
            handle: Some(handle),
        }
    }

    pub fn base(&self) -> String {
        format!("http://{}", self.addr)
    }

    pub fn requests(&self) -> Vec<RecordedRequest> {
        self.state.lock().unwrap().requests.clone()
    }

    pub fn tasks(&self) -> Vec<Value> {
        self.state.lock().unwrap().tasks.clone()
    }

    pub fn task_count(&self) -> usize {
        self.state.lock().unwrap().tasks.len()
    }

    pub fn tasks_titles(&self) -> Vec<String> {
        self.state
            .lock()
            .unwrap()
            .tasks
            .iter()
            .map(|t| t["meta_data"]["title"].as_str().unwrap_or("").to_string())
            .collect()
    }

    pub fn task_by_id(&self, id: &str) -> Option<Value> {
        self.state
            .lock()
            .unwrap()
            .tasks
            .iter()
            .find(|t| t["id"].as_str() == Some(id))
            .cloned()
    }

    pub fn task_by_title(&self, title: &str) -> Option<Value> {
        self.state
            .lock()
            .unwrap()
            .tasks
            .iter()
            .find(|t| t["meta_data"]["title"].as_str() == Some(title))
            .cloned()
    }

    pub fn completed_by_id(&self, id: &str) -> Option<bool> {
        self.state
            .lock()
            .unwrap()
            .tasks
            .iter()
            .find(|t| t["id"].as_str() == Some(id))
            .and_then(|t| t["completed"].as_bool())
    }

    pub fn set_completed_by_id(&self, id: &str, completed: bool) {
        let mut state = self.state.lock().unwrap();
        for t in &mut state.tasks {
            if t["id"].as_str() == Some(id) {
                t["completed"] = json!(completed);
            }
        }
    }

    pub fn set_completed_by_title(&self, needle: &str, completed: bool) {
        let mut state = self.state.lock().unwrap();
        for t in &mut state.tasks {
            if t["meta_data"]["title"]
                .as_str()
                .unwrap_or("")
                .contains(needle)
            {
                t["completed"] = json!(completed);
            }
        }
    }

    pub fn clear_valid_access(&self) {
        self.state.lock().unwrap().valid_access.clear();
    }

    pub fn valid_access(&self) -> Vec<String> {
        self.state.lock().unwrap().valid_access.clone()
    }

    pub fn refresh_calls(&self) -> usize {
        self.state.lock().unwrap().refresh_calls
    }

    /// Make the calendar return every task occurrence twice, as the real API
    /// does when an occurrence spans more than one day.
    pub fn repeat_task_occurrences(&self) {
        self.state.lock().unwrap().repeat_task_occurrences = true;
    }
}

impl Drop for FakeMSL {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn serve(mut stream: TcpStream, state: &mut State) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let raw_path = parts.next().unwrap_or("").to_string();
    let mut headers = BTreeMap::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_lowercase(), v.trim().to_string());
        }
    }
    let length: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut body_bytes = vec![0u8; length];
    if length > 0 {
        reader.read_exact(&mut body_bytes)?;
    }
    let body: Value = if body_bytes.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&body_bytes).unwrap_or(json!({}))
    };
    let path = raw_path.split('?').next().unwrap_or("").to_string();
    let query = parse_query(raw_path.split_once('?').map(|(_, q)| q).unwrap_or(""));
    let (status, payload) = handle(state, &method, &raw_path, &path, &query, &body, &headers);
    let raw = serde_json::to_string(&payload).unwrap();
    let response = format!(
        "HTTP/1.1 {status} STATUS\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        raw.len(),
        raw
    );
    stream.write_all(response.as_bytes())?;
    stream.flush()?;
    Ok(())
}

fn decode(component: &str) -> String {
    let mut out = Vec::new();
    let bytes = component.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                if let Ok(byte) = u8::from_str_radix(&component[i + 1..i + 3], 16) {
                    out.push(byte);
                    i += 2;
                } else {
                    out.push(b'%');
                }
            }
            byte => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn parse_query(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|pair| {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            (decode(k), decode(v))
        })
        .collect()
}

fn ok(data: Value, status: u16) -> (u16, Value) {
    (
        status,
        json!({"success": true, "statusCode": status, "data": data}),
    )
}

fn err(message: &str, status: u16) -> (u16, Value) {
    (
        status,
        json!({"success": false, "statusCode": status, "message": message}),
    )
}

fn task_occurrence_rows(tasks: &[Value], repeat: bool) -> Vec<Value> {
    // When `repeat` is on (multi-day occurrence spans), the real API repeats
    // a task's occurrence once per covered day, which is what tasks() dedupes.
    let mut out = Vec::new();
    for t in tasks {
        let mut row = t.clone();
        row["entity_type"] = json!("TASK");
        if row.get("start_time").map(|v| v.is_null()).unwrap_or(true) {
            let due = row.get("due_date").cloned().unwrap_or(Value::Null);
            row["start_time"] = due;
        }
        if repeat {
            out.push(row.clone());
        }
        out.push(row);
    }
    out
}

fn handle(
    state: &mut State,
    method: &str,
    raw_path: &str,
    path: &str,
    query: &[(String, String)],
    body: &Value,
    headers: &BTreeMap<String, String>,
) -> (u16, Value) {
    state.requests.push(RecordedRequest {
        method: method.to_string(),
        raw_path: raw_path.to_string(),
        path: path.to_string(),
        query: query.to_vec(),
        body: body.clone(),
        headers: headers.clone(),
    });
    let q = |key: &str| -> String {
        query
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    if path == "/auth/login" && method == "POST" {
        let provider = body.get("provider").and_then(Value::as_str).unwrap_or("");
        if !data::PROVIDERS.contains(&provider) {
            let mut providers = data::PROVIDERS.to_vec();
            providers.sort_unstable();
            return err(
                &format!(
                    " provider must be one of the following values: {}",
                    providers.join(", ")
                ),
                400,
            );
        }
        if body.get("email").and_then(Value::as_str).unwrap_or("") != data::EMAIL
            || body.get("password").and_then(Value::as_str).unwrap_or("") != data::PASSWORD
        {
            return err("Invalid email or password", 401);
        }
        return ok(
            json!({
                "user": data::user(),
                "accessToken": data::ACCESS,
                "refreshToken": data::REFRESH,
            }),
            201,
        );
    }
    if path == "/auth/refresh-token" && method == "POST" {
        state.refresh_calls += 1;
        if body
            .get("refreshToken")
            .and_then(Value::as_str)
            .unwrap_or("")
            != data::REFRESH
        {
            return err("Invalid refresh token", 401);
        }
        let new = "access-token-2";
        if !state.valid_access.iter().any(|t| t == new) {
            state.valid_access.push(new.to_string());
        }
        return ok(json!({"accessToken": new}), 201);
    }
    let auth = headers.get("authorization").cloned().unwrap_or_default();
    let token_ok = auth
        .strip_prefix("Bearer ")
        .map(|t| state.valid_access.iter().any(|v| v == t))
        .unwrap_or(false);
    if !token_ok {
        return err("Token Verification Failed", 401);
    }
    if path == "/user-calendar/dashboard" && method == "GET" {
        return ok(data::dashboard(), 200);
    }
    if path == "/user-calendar/calendar" && method == "GET" {
        let start = q("start_date");
        let end = q("end_date");
        if start.is_empty() || end.is_empty() {
            return err(
                " start_date should not be empty,  end_date should not be empty",
                400,
            );
        }
        let mut out = data::calendar_between(&start, &end);
        let repeat = state.repeat_task_occurrences;
        out.extend(task_occurrence_rows(&state.tasks, repeat));
        return ok(Value::Array(out), 200);
    }
    if path == "/user-calendar/activities" && method == "GET" {
        let entity = q("entity_type").to_uppercase();
        if !["TASK", "EXAM", "HOLIDAY", "EXTRA"].contains(&entity.as_str()) {
            return err("Invalid Entity Tyoe", 400);
        }
        if entity == "TASK" {
            return ok(Value::Array(state.tasks.clone()), 200);
        }
        return ok(Value::Array(data::activities(&entity)), 200);
    }
    if path == "/user/profile" && method == "GET" {
        return ok(json!({"user": data::user()}), 200);
    }
    if path == "/user-schedule" && method == "POST" {
        let title = body
            .get("meta_data")
            .and_then(|m| m.get("title"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if title.is_empty() {
            return err("meta_data.title should not be empty", 400);
        }
        let created = data::create_task(body);
        state.tasks.push(created.clone());
        return ok(created, 201);
    }
    for prefix in [
        "/user-calendar/task-completed/",
        "/user-calendar/task-incompleted/",
    ] {
        if path.starts_with(prefix) && method == "GET" {
            let occ_id = &path[prefix.len()..];
            if !state
                .tasks
                .iter()
                .any(|t| t.get("id").and_then(Value::as_str) == Some(occ_id))
            {
                return err("Internal server error", 500);
            }
            let done = prefix.ends_with("task-completed/");
            for t in &mut state.tasks {
                if t.get("id").and_then(Value::as_str) == Some(occ_id) {
                    t["completed"] = json!(done);
                }
            }
            return ok(json!({"ok": true}), 200);
        }
    }
    if let Some(target) = path.strip_prefix("/user-schedule/") {
        if method == "DELETE" {
            if !state
                .tasks
                .iter()
                .any(|t| t.get("schedule_id").and_then(Value::as_str) == Some(target))
            {
                return err("Internal server error", 500);
            }
            state
                .tasks
                .retain(|t| t.get("schedule_id").and_then(Value::as_str) != Some(target));
            return ok(json!({"id": target}), 200);
        }
    }
    (
        404,
        json!({"message": format!("Cannot GET {path}"), "statusCode": 404}),
    )
}
