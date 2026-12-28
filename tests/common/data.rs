use chrono::{Duration, Local, NaiveDate};
use serde_json::{json, Value};

pub const EMAIL: &str = "student@example.com";
pub const PASSWORD: &str = "correct horse";
pub const ACCESS: &str = "access-token-1";
pub const REFRESH: &str = "refresh-token-1";
pub const PROVIDERS: &[&str] = &["google", "apple", "microsoft", "email", "facebook", "dev"];

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

pub fn subject_name(key: &str) -> Option<&'static str> {
    match key {
        "math" => Some("Mathematics"),
        "bio" => Some("Biology"),
        "eng" => Some("English"),
        _ => None,
    }
}

pub fn user() -> Value {
    json!({
        "id": "user-1",
        "email": EMAIL,
        "first_name": "Test",
        "last_name": "Student",
        "login_flow": true,
        "email_verified": true,
        "provider": "email",
        "is_subscribed": false,
        "using_password": true,
        "role": "USER",
    })
}

pub const PERIODS: [(i64, i64, &str, Option<&str>, &str); 4] = [
    (8 * 60 + 50, 9 * 60 + 35, "Algebra I", Some("math"), "101"),
    (9 * 60 + 40, 10 * 60 + 25, "Biology", Some("bio"), "Lab 2"),
    (11 * 60 + 15, 12 * 60, "Lunch", None, "Cafeteria"),
    (12 * 60 + 5, 12 * 60 + 50, "English 10", Some("eng"), "303"),
];

fn stamp(day: NaiveDate, minutes: i64) -> String {
    format!(
        "{}T{:02}:{:02}:00.000",
        day.format("%Y-%m-%d"),
        minutes / 60,
        minutes % 60
    )
}

#[allow(clippy::too_many_arguments)]
pub fn occurrence(
    day: NaiveDate,
    start_min: i64,
    end_min: i64,
    title: &str,
    subject: Option<&str>,
    room: &str,
    kind: &str,
    idx: usize,
) -> Value {
    let mut meta = serde_json::Map::new();
    meta.insert("title".into(), json!(title));
    if let Some(subject) = subject {
        meta.insert("module".into(), json!(subject_name(subject).unwrap()));
    }
    if !room.is_empty() {
        meta.insert("room".into(), json!(room));
    }
    json!({
        "id": format!("{}-{}-{}", kind.to_lowercase(), day.format("%Y-%m-%d"), idx),
        "schedule_id": format!("sched-{}-{}", kind.to_lowercase(), idx),
        "start_time": stamp(day, start_min),
        "end_time": stamp(day, end_min),
        "user_id": "user-1",
        "subject_id": subject.map(|s| format!("subj-{s}")),
        "academic": subject.is_some(),
        "entity_type": kind,
        "meta_data": Value::Object(meta),
        "completed": false,
        "subject": subject.map(|s| json!({"name": subject_name(s).unwrap()})),
        "userSubTasks": [],
        "userSchedule": {"days": ["MON", "TUE", "WED", "THU", "FRI"], "type": "WEEKLY"},
    })
}

pub fn day_occurrences(day: NaiveDate) -> Vec<Value> {
    let mut out = Vec::new();
    for (i, (start, end, title, subject, room)) in PERIODS.iter().enumerate() {
        out.push(occurrence(
            day, *start, *end, title, *subject, room, "CLASS", i,
        ));
    }
    out.push(json!({
        "id": format!("extra-{}", day.format("%Y-%m-%d")),
        "start_time": stamp(day, 17 * 60 + 30),
        "end_time": stamp(day, 19 * 60),
        "entity_type": "EXTRA",
        "meta_data": {"name": "Tennis", "details": "At the rec center", "eventType": "nonAcademic"},
        "subject": null,
        "userSubTasks": [],
    }));
    out
}

pub fn calendar_between(start: &str, end: &str) -> Vec<Value> {
    let first = NaiveDate::parse_from_str(start, "%Y-%m-%d").unwrap();
    let last = NaiveDate::parse_from_str(end, "%Y-%m-%d").unwrap();
    let mut out = Vec::new();
    let mut day = first;
    while day < last {
        out.extend(day_occurrences(day));
        day += Duration::days(1);
    }
    out
}

pub fn dashboard() -> Value {
    let today = today();
    let mut schedules = day_occurrences(today);
    schedules.remove(0);
    json!({
        "schedules": schedules,
        "classCount": 3,
        "examCount": 1,
        "taskCount": 2,
        "icalCount": 0,
        "isHoliday": false,
        "ical": [],
    })
}

pub fn task(
    idx: usize,
    title: &str,
    due: NaiveDate,
    completed: bool,
    subject: Option<&str>,
    subtasks: &[&str],
) -> Value {
    let mut meta = serde_json::Map::new();
    meta.insert("title".into(), json!(title));
    meta.insert("type".into(), json!("revision"));
    if idx == 2 {
        meta.insert("description".into(), json!("worth 20%"));
    }
    let due_stamp = format!("{}T00:00:00.000", due.format("%Y-%m-%d"));
    json!({
        "id": format!("task-{idx}"),
        "schedule_id": format!("sched-{idx}"),
        "due_date": due_stamp,
        "start_time": due_stamp,
        "end_time": null,
        "completed": completed,
        "entity_type": "TASK",
        "subject_id": subject.map(|s| format!("subj-{s}")),
        "meta_data": Value::Object(meta),
        "subject": subject.map(|s| json!({"name": subject_name(s).unwrap()})),
        "userSubTasks": subtasks.iter().map(|t| json!({"meta_data": {"title": t}})).collect::<Vec<_>>(),
    })
}

pub fn activities_tasks() -> Vec<Value> {
    let today = today();
    vec![
        task(
            1,
            "Worksheet 3.2",
            today - Duration::days(2),
            false,
            Some("math"),
            &[],
        ),
        task(
            2,
            "Lab report",
            today,
            false,
            Some("math"),
            &["Methods", "Results"],
        ),
        task(
            3,
            "Essay draft",
            today + Duration::days(3),
            false,
            Some("eng"),
            &[],
        ),
        task(
            4,
            "Old quiz corrections",
            today - Duration::days(9),
            true,
            Some("math"),
            &[],
        ),
    ]
}

pub fn exam(idx: usize, title: &str, start: &str, subject: &str) -> Value {
    json!({
        "id": format!("exam-{idx}"),
        "schedule_id": format!("exam-sched-{idx}"),
        "due_date": start,
        "start_time": start,
        "end_time": null,
        "completed": false,
        "entity_type": "EXAM",
        "subject_id": format!("subj-{subject}"),
        "meta_data": {"name": title, "title": title},
        "subject": {"name": subject_name(subject).unwrap()},
        "userSubTasks": [],
    })
}

pub fn activities_exam() -> Vec<Value> {
    let today = today();
    let start = format!(
        "{}T09:00:00.000",
        (today + Duration::days(5)).format("%Y-%m-%d")
    );
    vec![exam(1, "Midterm", &start, "bio")]
}

pub fn activities(entity: &str) -> Vec<Value> {
    match entity {
        "EXAM" => activities_exam(),
        _ => Vec::new(),
    }
}

pub fn create_task(body: &Value) -> Value {
    let title = body
        .get("meta_data")
        .and_then(|m| m.get("title"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let body_len = body.as_object().map(|o| o.len()).unwrap_or(0);
    let hash = {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        title.hash(&mut hasher);
        (hasher.finish() % 100_000) as usize
    };
    let n = body_len * 100_000 + hash;
    let due = body
        .get("due_date")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let subject = body.get("subject_id").and_then(Value::as_str);
    let subject_full = subject
        .and_then(|s| s.strip_prefix("subj-"))
        .and_then(subject_name);
    json!({
        "id": format!("occurrence-{n}"),
        "schedule_id": format!("schedule-{n}"),
        "due_date": due,
        "start_time": if due.is_empty() { Value::Null } else { json!(due) },
        "end_time": body.get("end_time").cloned().unwrap_or(Value::Null),
        "completed": false,
        "entity_type": "TASK",
        "subject_id": subject,
        "subject": subject_full.map(|name| json!({"name": name})),
        "meta_data": body.get("meta_data").cloned().unwrap_or(json!({})),
        "userSubTasks": [],
    })
}
