use chrono::NaiveDate;
use msl_cli::client::{Error, Subject};
use msl_cli::sync::{
    self, Assignment, Candidate, CreateRequest, Plan, SyncClient, UpdateRequest, Week,
};
use serde_json::{json, Value};

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn week(items: Vec<Assignment>) -> Week {
    Week { assignments: items }
}

fn cand(course: &str, title: &str, due: Option<NaiveDate>) -> Candidate {
    Candidate::new(course, title, due)
}

#[test]
fn key_is_stable_and_distinct() {
    let a = sync::key_for("Geometry Honors", "4.3 SSS & SAS", Some(date(2026, 11, 17)));
    let b = sync::key_for(
        "geometry honors ",
        "4.3  sss & sas",
        Some(date(2026, 11, 17)),
    );
    let c = sync::key_for("Geometry Honors", "4.3 SSS & SAS", Some(date(2026, 11, 18)));
    assert_eq!(a, b, "whitespace and case must not change identity");
    assert_ne!(a, c, "a different due date is a different task");
    assert!(a.starts_with("classroom:"));
}

#[test]
fn candidates_from_week_builds_candidates() {
    let mut a = Assignment::new("4.3 SSS & SAS", Some(date(2026, 11, 17)));
    a.details = "pg.305".to_string();
    let cands = sync::candidates_from_week(&week(vec![a]), "Geometry Honors");
    assert_eq!(cands.len(), 1);
    assert_eq!(cands[0].course, "Geometry Honors");
    assert_eq!(cands[0].details, "pg.305");
    assert!(cands[0].key.starts_with("classroom:"));
}

#[test]
fn first_sync_creates_everything() {
    let cands = sync::candidates_from_week(
        &week(vec![
            Assignment::new("A", Some(date(2026, 11, 17))),
            Assignment::new("B", Some(date(2026, 11, 18))),
        ]),
        "Geo",
    );
    let plan = sync::build_plan(&cands, &[]);
    assert_eq!(plan.create.len(), 2);
    assert!(plan.update.is_empty());
    assert!(!plan.is_empty());
}

#[test]
fn second_sync_is_a_no_op() {
    let cands = sync::candidates_from_week(
        &week(vec![Assignment::new("A", Some(date(2026, 11, 17)))]),
        "Geo",
    );
    let existing = vec![json!({
        "schedule_id": "s1",
        "start_time": "2026-11-17T00:00:00.000",
        "meta_data": {"external_id": cands[0].key, "title": "A"},
    })];
    let plan = sync::build_plan(&cands, &existing);
    assert!(plan.create.is_empty() && plan.update.is_empty());
    assert_eq!(plan.unchanged.len(), 1);
    assert!(plan.is_empty());
}

#[test]
fn changed_date_updates_instead_of_duplicating() {
    let cands = sync::candidates_from_week(
        &week(vec![Assignment::new("A", Some(date(2026, 11, 20)))]),
        "Geo",
    );
    let existing = vec![json!({
        "schedule_id": "s1",
        "start_time": "2026-11-17T00:00:00.000",
        "meta_data": {"external_id": cands[0].key, "title": "A"},
    })];
    let plan = sync::build_plan(&cands, &existing);
    assert!(plan.create.is_empty(), "must not duplicate");
    assert_eq!(plan.update.len(), 1);
    let (_, task) = &plan.update[0];
    assert_eq!(task["schedule_id"], "s1");
}

#[test]
fn needs_review_entries_are_never_written() {
    let mut review = Assignment::new("Check for Learning", None);
    review.needs_review = true;
    review.reason = "no due date".to_string();
    let cands = sync::candidates_from_week(
        &week(vec![
            review,
            Assignment::new("Real", Some(date(2026, 11, 19))),
        ]),
        "Geo",
    );
    let plan = sync::build_plan(&cands, &[]);
    let created: Vec<&str> = plan.create.iter().map(|c| c.title.as_str()).collect();
    let skipped: Vec<&str> = plan.skipped.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(created, vec!["Real"]);
    assert_eq!(skipped, vec!["Check for Learning"]);
}

#[test]
fn undated_entries_are_skipped_even_if_not_flagged() {
    let cands = vec![cand("Geo", "No date", None)];
    let plan = sync::build_plan(&cands, &[]);
    assert!(!plan.skipped.is_empty() && plan.create.is_empty());
}

#[test]
fn unrelated_existing_tasks_are_ignored() {
    let cands = sync::candidates_from_week(
        &week(vec![Assignment::new("A", Some(date(2026, 11, 17)))]),
        "Geo",
    );
    let existing = vec![json!({
        "schedule_id": "other",
        "start_time": "2026-01-01T00:00:00.000",
        "meta_data": {"external_id": "personally-added", "title": "Mine"},
    })];
    let plan = sync::build_plan(&cands, &existing);
    assert_eq!(plan.create.len(), 1);
}

#[test]
fn tasks_without_external_id_are_ignored() {
    let cands = sync::candidates_from_week(
        &week(vec![Assignment::new("A", Some(date(2026, 11, 17)))]),
        "Geo",
    );
    let existing = vec![json!({
        "schedule_id": "s",
        "start_time": "2026-11-17T00:00:00.000",
        "meta_data": {"title": "A"},
    })];
    let plan = sync::build_plan(&cands, &existing);
    assert_eq!(
        plan.create.len(),
        1,
        "a lookalike task the user made is not ours to touch"
    );
}

#[derive(Debug, PartialEq)]
struct Created {
    title: String,
    due: Option<NaiveDate>,
    subject_id: Option<String>,
    description: String,
    external_id: String,
    source: String,
}

#[derive(Debug, PartialEq)]
struct Updated {
    schedule_id: String,
    due: Option<NaiveDate>,
    title: String,
    subject_id: Option<String>,
}

#[derive(Default)]
struct FakeClient {
    created: Vec<Created>,
    updated: Vec<Updated>,
    fail_titles: Vec<String>,
    subjects_calls: usize,
    fail_subjects: bool,
}

impl SyncClient for FakeClient {
    fn subjects(&mut self) -> Result<Vec<Subject>, Error> {
        self.subjects_calls += 1;
        if self.fail_subjects {
            return Err(Error::Msl("subjects unavailable".to_string()));
        }
        Ok(vec![Subject {
            id: "subj-geo".to_string(),
            name: "Geometry Honors".to_string(),
        }])
    }

    fn create_task(&mut self, title: &str, req: CreateRequest<'_>) -> Result<Value, Error> {
        if self.fail_titles.iter().any(|t| t == title) {
            return Err(Error::Msl("portal said no".to_string()));
        }
        self.created.push(Created {
            title: title.to_string(),
            due: req.due,
            subject_id: req.subject_id.clone(),
            description: req.description.to_string(),
            external_id: req.external_id.clone(),
            source: req.source.to_string(),
        });
        Ok(json!({"id": "occ-new", "schedule_id": "sched-new"}))
    }

    fn update_task(&mut self, task: &Value, req: UpdateRequest<'_>) -> Result<Value, Error> {
        self.updated.push(Updated {
            schedule_id: task["schedule_id"].as_str().unwrap_or("").to_string(),
            due: req.due,
            title: req.title.to_string(),
            subject_id: req.subject_id.clone(),
        });
        Ok(json!({}))
    }
}

#[test]
fn dry_run_writes_nothing() {
    let cands = sync::candidates_from_week(
        &week(vec![Assignment::new("A", Some(date(2026, 11, 17)))]),
        "Geo",
    );
    let plan = sync::build_plan(&cands, &[]);
    let mut client = FakeClient::default();
    let out = sync::apply_plan(&mut client, &plan, "classroom-cli", true).unwrap();
    assert!(client.created.is_empty() && client.updated.is_empty());
    assert_eq!(out["created"].as_array().unwrap().len(), 1);
    assert_eq!(out["dry_run"], true);
}

#[test]
fn apply_creates_with_external_id_and_subject() {
    let mut a = Assignment::new("A", Some(date(2026, 11, 17)));
    a.details = "d".to_string();
    let cands = sync::candidates_from_week(&week(vec![a]), "Geometry Honors");
    let plan = sync::build_plan(&cands, &[]);
    let mut client = FakeClient::default();
    let out = sync::apply_plan(&mut client, &plan, "classroom-cli", false).unwrap();
    assert_eq!(client.created.len(), 1);
    let created = &client.created[0];
    assert_eq!(created.title, "A");
    assert_eq!(created.due, Some(date(2026, 11, 17)));
    assert_eq!(created.external_id, cands[0].key);
    assert_eq!(created.subject_id.as_deref(), Some("subj-geo"));
    assert_eq!(created.description, "d");
    assert_eq!(created.source, "classroom-cli");
    assert!(!out["created"].as_array().unwrap().is_empty());
    assert_eq!(
        out["created"][0]["schedule_id"], "sched-new",
        "the created task's schedule_id is captured"
    );
}

#[test]
fn apply_updates_with_schedule_id() {
    let cands = sync::candidates_from_week(
        &week(vec![Assignment::new("A", Some(date(2026, 11, 20)))]),
        "Geo",
    );
    let existing = vec![json!({
        "schedule_id": "sched-9",
        "start_time": "2026-11-17T00:00:00.000",
        "meta_data": {"external_id": cands[0].key},
    })];
    let plan = sync::build_plan(&cands, &existing);
    let mut client = FakeClient::default();
    let out = sync::apply_plan(&mut client, &plan, "classroom-cli", false).unwrap();
    assert_eq!(client.updated.len(), 1);
    let updated = &client.updated[0];
    assert_eq!(updated.schedule_id, "sched-9");
    assert_eq!(updated.due, Some(date(2026, 11, 20)));
    assert_eq!(updated.title, "A");
    assert_eq!(updated.subject_id.as_deref(), Some("subj-geo"));
    assert_eq!(out["updated"][0]["was"], "2026-11-17");
}

#[test]
fn failures_are_reported_not_raised() {
    let cands = sync::candidates_from_week(
        &week(vec![
            Assignment::new("A", Some(date(2026, 11, 17))),
            Assignment::new("B", Some(date(2026, 11, 18))),
        ]),
        "Geo",
    );
    let plan = sync::build_plan(&cands, &[]);
    let mut client = FakeClient {
        fail_titles: vec!["A".to_string()],
        ..Default::default()
    };
    let out = sync::apply_plan(&mut client, &plan, "classroom-cli", false).unwrap();
    assert_eq!(out["failed"].as_array().unwrap().len(), 1);
    assert_eq!(out["failed"][0]["title"], "A");
    assert_eq!(
        out["created"].as_array().unwrap().len(),
        1,
        "one failure must not stop the rest"
    );
}

fn subjects() -> Vec<Subject> {
    vec![
        Subject {
            id: "s-geo".to_string(),
            name: "Geometry H".to_string(),
        },
        Subject {
            id: "s-env".to_string(),
            name: "Enviro Sci Ho".to_string(),
        },
        Subject {
            id: "s-wh".to_string(),
            name: "World History".to_string(),
        },
        Subject {
            id: "s-lunch".to_string(),
            name: "Lunch S 1".to_string(),
        },
    ]
}

#[test]
fn subject_exact() {
    assert_eq!(
        sync::match_subject("Geometry H", &subjects()).as_deref(),
        Some("s-geo")
    );
}

#[test]
fn subject_abbreviation() {
    assert_eq!(
        sync::match_subject("Environmental Science - 7", &subjects()).as_deref(),
        Some("s-env")
    );
    assert_eq!(
        sync::match_subject("Geometry Honors", &subjects()).as_deref(),
        Some("s-geo")
    );
}

#[test]
fn subject_unknown_is_none() {
    assert_eq!(sync::match_subject("Astronomy", &subjects()), None);
    assert_eq!(sync::match_subject("", &subjects()), None);
    assert_eq!(sync::match_subject("Geometry", &[]), None);
}

#[test]
fn subject_does_not_match_on_one_shared_word() {
    assert_eq!(sync::match_subject("English 9H 26-27", &subjects()), None);
}

#[test]
fn plan_serialization() {
    let cands = sync::candidates_from_week(
        &week(vec![Assignment::new("A", Some(date(2026, 11, 17)))]),
        "Geo",
    );
    let plan: Plan = sync::build_plan(&cands, &[]);
    let value = plan.to_json();
    assert_eq!(value["create"][0]["title"], "A");
    assert_eq!(value["create"][0]["due"], "2026-11-17");
    assert!(value["update"].as_array().unwrap().is_empty());
}

#[test]
fn duplicate_external_ids_keep_the_first_task() {
    let cands = sync::candidates_from_week(
        &week(vec![Assignment::new("A", Some(date(2026, 11, 17)))]),
        "Geo",
    );
    let existing = vec![
        json!({
            "schedule_id": "first",
            "start_time": "2026-11-10T00:00:00.000",
            "meta_data": {"external_id": cands[0].key, "title": "A"},
        }),
        json!({
            "schedule_id": "second",
            "start_time": "2026-11-17T00:00:00.000",
            "meta_data": {"external_id": cands[0].key, "title": "A"},
        }),
    ];
    let plan = sync::build_plan(&cands, &existing);
    assert_eq!(plan.update.len(), 1);
    assert_eq!(plan.update[0].1["schedule_id"], "first");
    assert!(plan.unchanged.is_empty());
}

#[test]
fn subjects_are_only_fetched_when_something_changes() {
    let mut client = FakeClient::default();
    let plan = Plan::default();
    let out = sync::apply_plan(&mut client, &plan, "classroom-cli", false).unwrap();
    assert_eq!(client.subjects_calls, 0);
    assert_eq!(out["dry_run"], false);
}

#[test]
fn subject_fetch_failure_is_surfaced() {
    let cands = sync::candidates_from_week(
        &week(vec![Assignment::new("A", Some(date(2026, 11, 17)))]),
        "Geo",
    );
    let plan = sync::build_plan(&cands, &[]);
    let mut client = FakeClient {
        fail_subjects: true,
        ..Default::default()
    };
    let err = sync::apply_plan(&mut client, &plan, "classroom-cli", false).unwrap_err();
    assert!(err.to_string().contains("subjects unavailable"));
    assert!(client.created.is_empty());
}

#[test]
fn start_time_in_other_formats_is_compared_by_date() {
    let cands = sync::candidates_from_week(
        &week(vec![Assignment::new("A", Some(date(2026, 11, 17)))]),
        "Geo",
    );
    for stamp in [
        "2026-11-17T00:00:00.000Z",
        "2026-11-17T00:00:00",
        "2026-11-17 00:00:00",
    ] {
        let existing = vec![json!({
            "schedule_id": "s1",
            "start_time": stamp,
            "meta_data": {"external_id": cands[0].key, "title": "A"},
        })];
        let plan = sync::build_plan(&cands, &existing);
        assert!(plan.update.is_empty(), "{stamp} should match 2026-11-17");
        assert_eq!(plan.unchanged.len(), 1);
    }
}

#[test]
fn missing_start_time_reports_unknown_previous_date() {
    let cands = sync::candidates_from_week(
        &week(vec![Assignment::new("A", Some(date(2026, 11, 17)))]),
        "Geo",
    );
    let existing = vec![json!({
        "schedule_id": "s1",
        "meta_data": {"external_id": cands[0].key, "title": "A"},
    })];
    let plan = sync::build_plan(&cands, &existing);
    assert_eq!(plan.update.len(), 1);
    let mut client = FakeClient::default();
    let out = sync::apply_plan(&mut client, &plan, "classroom-cli", false).unwrap();
    assert_eq!(out["updated"][0]["was"], "unknown");
}
