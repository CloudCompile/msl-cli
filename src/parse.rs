use std::collections::BTreeMap;

use chrono::{NaiveDate, NaiveDateTime};
use serde_json::{json, Map, Value};

use crate::dates;

pub fn sval(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => match n.as_f64() {
            Some(f) => f != 0.0,
            None => n.as_i64().map(|i| i != 0).unwrap_or(n.as_u64().is_some()),
        },
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

pub fn parse_dt(value: Option<&Value>) -> Option<NaiveDateTime> {
    let s = value?.as_str()?.trim();
    if s.is_empty() {
        return None;
    }
    for fmt in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S"] {
        if let Ok(dt) = NaiveDateTime::parse_from_str(s, fmt) {
            return Some(dt);
        }
    }
    if let Ok(day) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return day.and_hms_opt(0, 0, 0);
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
        return Some(dt.naive_local());
    }
    if let Some(stripped) = s.strip_suffix('Z') {
        for fmt in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S"] {
            if let Ok(dt) = NaiveDateTime::parse_from_str(stripped, fmt) {
                return Some(dt);
            }
        }
    }
    NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%:z").ok()
}

fn meta_of(item: &Value) -> Option<&Map<String, Value>> {
    item.get("meta_data").and_then(Value::as_object)
}

pub fn title_of(item: &Value) -> String {
    if let Some(meta) = meta_of(item) {
        for key in ["title", "name", "module"] {
            if let Some(v) = meta.get(key) {
                if truthy(v) {
                    return sval(v).trim().to_string();
                }
            }
        }
    }
    if let Some(name) = item.get("subject").and_then(|s| s.get("name")) {
        if truthy(name) {
            return sval(name).trim().to_string();
        }
    }
    String::new()
}

pub fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase(),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Occurrence {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub start: Option<NaiveDateTime>,
    pub end: Option<NaiveDateTime>,
    pub subject: String,
    pub room: String,
    pub teacher: String,
    pub details: String,
    pub completed: bool,
}

impl Occurrence {
    pub fn date(&self) -> Option<NaiveDate> {
        self.start.map(|s| s.date())
    }

    pub fn time_label(&self) -> String {
        let Some(start) = self.start else {
            return String::new();
        };
        let start_label = dates::fmt_clock(start.time());
        match self.end {
            None => start_label,
            Some(end) => format!("{} – {}", start_label, dates::fmt_clock(end.time())),
        }
    }

    pub fn duration_minutes(&self) -> i64 {
        match (self.start, self.end) {
            (Some(start), Some(end)) => (end - start).num_minutes(),
            _ => 0,
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "kind": self.kind,
            "title": self.title,
            "start": self.start.map(dates::isoformat),
            "end": self.end.map(dates::isoformat),
            "subject": self.subject,
            "room": self.room,
            "teacher": self.teacher,
            "details": self.details,
            "completed": self.completed,
        })
    }
}

pub fn parse_occurrence(item: &Value) -> Occurrence {
    let meta = meta_of(item);
    let subject = item.get("subject").and_then(Value::as_object);
    let kind = item
        .get("entity_type")
        .map(sval)
        .unwrap_or_default()
        .to_uppercase();
    let raw_title = title_of(item);
    let title = if raw_title.is_empty() {
        capitalize(&kind)
    } else {
        raw_title
    };
    let mut details = String::new();
    if let Some(m) = meta {
        for key in ["details", "description"] {
            if let Some(v) = m.get(key) {
                if truthy(v) {
                    details = sval(v).trim().to_string();
                    break;
                }
            }
        }
    }
    let subject_name = subject
        .and_then(|s| s.get("name"))
        .filter(|v| truthy(v))
        .map(sval)
        .or_else(|| {
            meta.and_then(|m| m.get("module"))
                .filter(|v| truthy(v))
                .map(sval)
        })
        .unwrap_or_default();
    let attr = |key: &str| -> String {
        meta.and_then(|m| m.get(key))
            .filter(|v| truthy(v))
            .map(sval)
            .unwrap_or_default()
    };
    Occurrence {
        id: item.get("id").map(sval).unwrap_or_default(),
        kind,
        title,
        start: parse_dt(item.get("start_time")),
        end: parse_dt(item.get("end_time")),
        subject: subject_name,
        room: attr("room"),
        teacher: attr("teacher"),
        details,
        completed: item.get("completed").map(truthy).unwrap_or(false),
    }
}

pub fn parse_calendar(items: &[Value]) -> Vec<Occurrence> {
    let mut out: Vec<Occurrence> = items
        .iter()
        .filter(|i| i.is_object())
        .map(parse_occurrence)
        .filter(|o| o.start.is_some())
        .collect();
    out.sort_by(|a, b| (a.start, &a.title).cmp(&(b.start, &b.title)));
    out
}

pub fn classes(occurrences: &[Occurrence]) -> Vec<Occurrence> {
    occurrences
        .iter()
        .filter(|o| o.kind == "CLASS")
        .cloned()
        .collect()
}

pub fn on_day(occurrences: &[Occurrence], day: NaiveDate) -> Vec<Occurrence> {
    occurrences
        .iter()
        .filter(|o| o.date() == Some(day))
        .cloned()
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub schedule_id: String,
    pub due: Option<NaiveDateTime>,
    pub subject: String,
    pub completed: bool,
    pub details: String,
    pub subtasks: Vec<String>,
    pub kind: String,
    pub external_id: String,
    pub source: String,
}

impl Task {
    pub fn due_label(&self) -> String {
        match self.due {
            Some(due) => dates::due_label(due),
            None => "no date".to_string(),
        }
    }

    pub fn due_date(&self) -> Option<NaiveDate> {
        self.due.map(|d| d.date())
    }

    pub fn overdue(&self) -> bool {
        if self.completed {
            return false;
        }
        match self.due_date() {
            Some(day) => day < dates::today(),
            None => false,
        }
    }

    pub fn due_today(&self) -> bool {
        self.due_date() == Some(dates::today())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "schedule_id": self.schedule_id,
            "title": self.title,
            "due": self.due.map(dates::isoformat).unwrap_or_default(),
            "subject": self.subject,
            "completed": self.completed,
            "details": self.details,
            "subtasks": self.subtasks,
            "kind": self.kind,
            "external_id": self.external_id,
            "source": self.source,
        })
    }
}

fn subtask_titles(item: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let Some(subs) = item.get("userSubTasks").and_then(Value::as_array) else {
        return out;
    };
    for sub in subs {
        if !sub.is_object() {
            continue;
        }
        let title = sub
            .get("meta_data")
            .and_then(|m| m.get("title"))
            .filter(|v| truthy(v))
            .or_else(|| sub.get("title").filter(|v| truthy(v)));
        if let Some(t) = title {
            out.push(sval(t));
        }
    }
    out
}

pub fn parse_task(item: &Value) -> Task {
    let meta = meta_of(item);
    let subject = item.get("subject").and_then(Value::as_object);
    let due = parse_dt(item.get("due_date")).or_else(|| parse_dt(item.get("start_time")));
    let raw_title = title_of(item);
    let title = if raw_title.is_empty() {
        "(untitled)".to_string()
    } else {
        raw_title
    };
    let details = meta
        .and_then(|m| {
            m.get("description")
                .filter(|v| truthy(v))
                .or_else(|| m.get("details").filter(|v| truthy(v)))
        })
        .map(|v| sval(v).trim().to_string())
        .unwrap_or_default();
    let subject_name = subject
        .and_then(|s| s.get("name"))
        .filter(|v| truthy(v))
        .map(sval)
        .or_else(|| {
            meta.and_then(|m| m.get("module"))
                .filter(|v| truthy(v))
                .map(sval)
        })
        .unwrap_or_default();
    let kind = item
        .get("entity_type")
        .filter(|v| truthy(v))
        .map(sval)
        .unwrap_or_else(|| "TASK".to_string())
        .to_uppercase();
    let meta_field = |key: &str| -> String {
        meta.and_then(|m| m.get(key))
            .filter(|v| truthy(v))
            .map(sval)
            .unwrap_or_default()
    };
    Task {
        id: item.get("id").map(sval).unwrap_or_default(),
        title,
        schedule_id: item.get("schedule_id").map(sval).unwrap_or_default(),
        due,
        subject: subject_name,
        completed: item.get("completed").map(truthy).unwrap_or(false),
        details,
        subtasks: subtask_titles(item),
        kind,
        external_id: meta_field("external_id"),
        source: meta_field("source"),
    }
}

pub fn parse_tasks(items: &[Value]) -> Vec<Task> {
    let mut out: Vec<Task> = items
        .iter()
        .filter(|i| i.is_object())
        .map(parse_task)
        .collect();
    out.sort_by(|a, b| {
        (a.due.is_none(), a.due, a.title.to_lowercase()).cmp(&(
            b.due.is_none(),
            b.due,
            b.title.to_lowercase(),
        ))
    });
    out
}

pub fn open_tasks(tasks: &[Task]) -> Vec<Task> {
    tasks.iter().filter(|t| !t.completed).cloned().collect()
}

pub fn group_by_day(tasks: &[Task]) -> BTreeMap<NaiveDate, Vec<Task>> {
    let mut groups: BTreeMap<NaiveDate, Vec<Task>> = BTreeMap::new();
    for task in tasks {
        if let Some(due) = task.due {
            groups.entry(due.date()).or_default().push(task.clone());
        }
    }
    groups
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Counts {
    pub classes: i64,
    pub exams: i64,
    pub tasks: i64,
    pub events: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DaySummary {
    pub counts: Counts,
    pub is_holiday: bool,
    pub classes: Vec<Occurrence>,
}

fn as_int(value: Option<&Value>) -> i64 {
    match value {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
        Some(Value::Bool(b)) => i64::from(*b),
        _ => 0,
    }
}

pub fn parse_dashboard(data: &Value) -> DaySummary {
    let counts = Counts {
        classes: as_int(data.get("classCount")),
        exams: as_int(data.get("examCount")),
        tasks: as_int(data.get("taskCount")),
        events: as_int(data.get("icalCount")),
    };
    let mut classes = data
        .get("schedules")
        .and_then(Value::as_array)
        .map(|s| parse_calendar(s))
        .unwrap_or_default();
    classes.sort_by_key(|o| o.start);
    DaySummary {
        counts,
        is_holiday: data.get("isHoliday").map(truthy).unwrap_or(false),
        classes,
    }
}

pub fn weekday_timetable(occurrences: &[Occurrence], day: NaiveDate) -> Vec<Occurrence> {
    let mut out = on_day(occurrences, day);
    out.sort_by_key(|o| o.start);
    out
}

pub fn now_next(
    occurrences: &[Occurrence],
    now: Option<NaiveDateTime>,
) -> (Option<Occurrence>, Option<Occurrence>) {
    let now = now.unwrap_or_else(dates::now);
    let today: Vec<&Occurrence> = occurrences
        .iter()
        .filter(|o| o.date() == Some(now.date()) && o.start.is_some() && o.end.is_some())
        .collect();
    let current = today
        .iter()
        .find(|o| o.start.is_some_and(|s| s <= now) && o.end.is_some_and(|e| now <= e))
        .map(|o| (*o).clone());
    let upcoming = today
        .iter()
        .find(|o| o.start.is_some_and(|s| s > now))
        .map(|o| (*o).clone());
    (current, upcoming)
}
