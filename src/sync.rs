use std::collections::{BTreeMap, HashSet};

use chrono::NaiveDate;
use serde_json::{json, Value};
use sha1::{Digest, Sha1};

use crate::client::{Error, Subject};
use crate::parse::{parse_dt, sval};

pub fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub fn key_for(course: &str, title: &str, due: Option<NaiveDate>) -> String {
    let due = due
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_default();
    let basis = [norm(course), norm(title), due].join("|");
    let digest = Sha1::digest(basis.as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("classroom:{}", &hex[..16])
}

#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub course: String,
    pub title: String,
    pub due: Option<NaiveDate>,
    pub details: String,
    pub key: String,
    pub needs_review: bool,
    pub reason: String,
}

impl Candidate {
    pub fn new(course: &str, title: &str, due: Option<NaiveDate>) -> Self {
        Candidate {
            course: course.to_string(),
            title: title.to_string(),
            due,
            details: String::new(),
            key: key_for(course, title, due),
            needs_review: false,
            reason: String::new(),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "course": self.course,
            "title": self.title,
            "due": self.due.map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default(),
            "details": self.details,
            "key": self.key,
            "needs_review": self.needs_review,
            "reason": self.reason,
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Assignment {
    pub title: String,
    pub due: Option<NaiveDate>,
    pub details: String,
    pub needs_review: bool,
    pub reason: String,
}

impl Assignment {
    pub fn new(title: &str, due: Option<NaiveDate>) -> Self {
        Assignment {
            title: title.to_string(),
            due,
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Week {
    pub assignments: Vec<Assignment>,
}

pub fn candidates_from_week(week: &Week, course: &str) -> Vec<Candidate> {
    week.assignments
        .iter()
        .map(|a| Candidate {
            course: course.to_string(),
            title: a.title.clone(),
            due: a.due,
            details: a.details.clone(),
            key: key_for(course, &a.title, a.due),
            needs_review: a.needs_review,
            reason: a.reason.clone(),
        })
        .collect()
}

#[derive(Debug, Default, Clone)]
pub struct Plan {
    pub create: Vec<Candidate>,
    pub update: Vec<(Candidate, Value)>,
    pub unchanged: Vec<Candidate>,
    pub skipped: Vec<Candidate>,
}

fn task_brief(task: &Value) -> Value {
    json!({
        "title": task.get("meta_data").and_then(|m| m.get("title")).map(sval).unwrap_or_default(),
        "start_time": task.get("start_time").map(sval).unwrap_or_default(),
        "schedule_id": task.get("schedule_id").map(sval).unwrap_or_default(),
    })
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.create.is_empty() && self.update.is_empty()
    }

    pub fn to_json(&self) -> Value {
        json!({
            "create": self.create.iter().map(Candidate::to_json).collect::<Vec<_>>(),
            "update": self.update.iter().map(|(c, t)| json!({"candidate": c.to_json(), "task": task_brief(t)})).collect::<Vec<_>>(),
            "unchanged": self.unchanged.iter().map(Candidate::to_json).collect::<Vec<_>>(),
            "skipped": self.skipped.iter().map(Candidate::to_json).collect::<Vec<_>>(),
        })
    }
}

fn start_date(task: &Value) -> Option<String> {
    parse_dt(task.get("start_time"))
        .or_else(|| parse_dt(task.get("due_date")))
        .map(|dt| dt.date().format("%Y-%m-%d").to_string())
}

pub fn build_plan(candidates: &[Candidate], existing: &[Value]) -> Plan {
    let mut by_key: BTreeMap<String, Value> = BTreeMap::new();
    for task in existing {
        let key = task
            .get("meta_data")
            .and_then(|m| m.get("external_id"))
            .map(sval)
            .unwrap_or_default();
        if !key.is_empty() {
            // keep the first task for a given external id; duplicates are left
            // untouched rather than silently overwriting the original
            by_key.entry(key).or_insert_with(|| task.clone());
        }
    }
    let mut plan = Plan::default();
    for c in candidates {
        if c.needs_review || c.due.is_none() {
            plan.skipped.push(c.clone());
            continue;
        }
        let Some(task) = by_key.get(&c.key) else {
            plan.create.push(c.clone());
            continue;
        };
        let due = c.due.unwrap().format("%Y-%m-%d").to_string();
        if start_date(task).as_deref() != Some(due.as_str()) {
            plan.update.push((c.clone(), task.clone()));
        } else {
            plan.unchanged.push(c.clone());
        }
    }
    plan
}

fn abbrev_match(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let (shorter, longer) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    shorter.len() >= 3 && longer.starts_with(shorter)
}

fn tokens_agree(x: &HashSet<&str>, y: &HashSet<&str>) -> usize {
    x.iter()
        .filter(|a| y.iter().any(|b| abbrev_match(a, b)))
        .count()
}

pub fn match_subject(course: &str, subjects: &[Subject]) -> Option<String> {
    if course.is_empty() || subjects.is_empty() {
        return None;
    }
    let want = norm(course);
    for s in subjects {
        if norm(&s.name) == want {
            return Some(s.id.clone());
        }
    }
    let want_tokens: HashSet<&str> = want.split_whitespace().collect();
    let mut best: Option<(f64, String)> = None;
    for s in subjects {
        let name = norm(&s.name);
        if name.is_empty() {
            continue;
        }
        let have: HashSet<&str> = name.split_whitespace().collect();
        if have.is_empty() {
            continue;
        }
        let agreed = tokens_agree(&want_tokens, &have) as f64;
        let denom = want_tokens.len().min(have.len()).max(1) as f64;
        let overlap = agreed / denom;
        let first = match (
            want.split_whitespace().next(),
            name.split_whitespace().next(),
        ) {
            (Some(a), Some(b)) => abbrev_match(a, b),
            _ => false,
        };
        let score = overlap + if first { 0.25 } else { 0.0 };
        if score >= 0.75 && best.as_ref().map(|(b, _)| score > *b).unwrap_or(true) {
            best = Some((score, s.id.clone()));
        }
    }
    best.map(|(_, id)| id)
}

#[derive(Debug, Clone)]
pub struct CreateRequest<'a> {
    pub due: Option<NaiveDate>,
    pub subject_id: Option<String>,
    pub description: &'a str,
    pub external_id: String,
    pub source: &'a str,
}

#[derive(Debug, Clone)]
pub struct UpdateRequest<'a> {
    pub due: Option<NaiveDate>,
    pub title: &'a str,
    pub subject_id: Option<String>,
}

pub trait SyncClient {
    fn subjects(&mut self) -> Result<Vec<Subject>, Error>;
    fn create_task(&mut self, title: &str, req: CreateRequest<'_>) -> Result<Value, Error>;
    fn update_task(&mut self, task: &Value, req: UpdateRequest<'_>) -> Result<Value, Error>;
}

fn with_extra(mut value: Value, key: &str, extra: Value) -> Value {
    if let Some(obj) = value.as_object_mut() {
        obj.insert(key.to_string(), extra);
    }
    value
}

pub fn apply_plan(
    client: &mut dyn SyncClient,
    plan: &Plan,
    source: &str,
    dry_run: bool,
) -> Result<Value, Error> {
    let mut created: Vec<Value> = Vec::new();
    let mut updated: Vec<Value> = Vec::new();
    let mut failed: Vec<Value> = Vec::new();
    let subjects = if dry_run || (plan.create.is_empty() && plan.update.is_empty()) {
        Vec::new()
    } else {
        client.subjects()?
    };

    for cand in &plan.create {
        if dry_run {
            created.push(cand.to_json());
            continue;
        }
        let subject_id = match_subject(&cand.course, &subjects);
        let req = CreateRequest {
            due: cand.due,
            subject_id,
            description: &cand.details,
            external_id: cand.key.clone(),
            source,
        };
        match client.create_task(&cand.title, req) {
            Ok(task) => {
                let mut value = cand.to_json();
                if let Some(schedule_id) =
                    task.get("schedule_id").map(sval).filter(|s| !s.is_empty())
                {
                    value = with_extra(value, "schedule_id", json!(schedule_id));
                }
                created.push(value);
            }
            Err(e) => failed.push(with_extra(cand.to_json(), "error", json!(e.to_string()))),
        }
    }

    for (cand, task) in &plan.update {
        let was = start_date(task).unwrap_or_else(|| "unknown".to_string());
        if dry_run {
            updated.push(with_extra(cand.to_json(), "was", json!(was)));
            continue;
        }
        let subject_id = match_subject(&cand.course, &subjects);
        let req = UpdateRequest {
            due: cand.due,
            title: &cand.title,
            subject_id,
        };
        match client.update_task(task, req) {
            Ok(_) => updated.push(with_extra(cand.to_json(), "was", json!(was))),
            Err(e) => failed.push(with_extra(cand.to_json(), "error", json!(e.to_string()))),
        }
    }

    Ok(json!({"created": created, "updated": updated, "failed": failed, "dry_run": dry_run}))
}
