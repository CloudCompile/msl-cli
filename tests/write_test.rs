mod common;

use std::path::Path;

use chrono::{Duration, Local, NaiveDate};
use common::{data, fake_msl::FakeMSL, run_msl, Output};
use msl_cli::client::{Client, Credentials, Error, NewTask};
use serde_json::json;

fn today() -> NaiveDate {
    Local::now().date_naive()
}

fn logged_in(fake: &FakeMSL) -> Client {
    let mut client = Client::new(&fake.base());
    client
        .login(&Credentials::new(data::EMAIL, data::PASSWORD))
        .unwrap();
    client
}

fn cli(fake: &FakeMSL, dir: &Path, args: &[&str]) -> Output {
    let base = fake.base();
    let mut all: Vec<&str> = args.to_vec();
    all.extend(["--base", &base, "-e", data::EMAIL, "-p", data::PASSWORD]);
    run_msl(dir, &all, None)
}

fn titles(fake: &FakeMSL) -> Vec<String> {
    fake.tasks_titles()
}

#[test]
fn create_task_body() {
    let fake = FakeMSL::start();
    let c = logged_in(&fake);
    let due = today() + Duration::days(2);
    let request = NewTask {
        title: "Read chapter 4",
        due: Some(due),
        description: "pages 40-60",
        ..Default::default()
    };
    c.create_task(&request).unwrap();
    let requests = fake.requests();
    let req = requests
        .iter()
        .find(|r| r.path.ends_with("/user-schedule") && r.method == "POST")
        .unwrap();
    assert_eq!(req.body["entity_type"], "TASK");
    assert_eq!(req.body["type"], "ONCE");
    assert_eq!(req.body["is_reoccuring"], false);
    assert_eq!(
        req.body["meta_data"],
        json!({"title": "Read chapter 4", "type": "revision", "description": "pages 40-60"})
    );
    assert_eq!(
        req.body["due_date"],
        format!("{}T00:00:00.000", due.format("%Y-%m-%d"))
    );
    assert_eq!(req.body["task_has_time"], false);
    assert!(titles(&fake).contains(&"Read chapter 4".to_string()));
}

#[test]
fn create_timed_task() {
    let fake = FakeMSL::start();
    let c = logged_in(&fake);
    let start = today().and_hms_opt(15, 30, 0).unwrap();
    let request = NewTask {
        title: "Lab",
        start: Some(start),
        ..Default::default()
    };
    c.create_task(&request).unwrap();
    let requests = fake.requests();
    let req = requests
        .iter()
        .find(|r| r.path.ends_with("/user-schedule") && r.method == "POST")
        .unwrap();
    assert_eq!(req.body["task_has_time"], true);
    assert!(req.body["start_time"]
        .as_str()
        .unwrap()
        .ends_with("15:30:00.000"));
}

#[test]
fn complete_uses_occurrence_id() {
    let fake = FakeMSL::start();
    let c = logged_in(&fake);
    let task = c.find_task("Worksheet 3.2").unwrap().remove(0);
    let id = task["id"].as_str().unwrap().to_string();
    let schedule_id = task["schedule_id"].as_str().unwrap().to_string();
    assert_ne!(id, schedule_id);
    c.set_task_done(&id, true).unwrap();
    let requests = fake.requests();
    let path = requests
        .iter()
        .find(|r| r.raw_path.contains("task-completed"))
        .unwrap()
        .path
        .clone();
    assert!(path.ends_with(&id));
    assert_eq!(fake.completed_by_id(&id), Some(true));
}

#[test]
fn complete_with_schedule_id_fails() {
    let fake = FakeMSL::start();
    let c = logged_in(&fake);
    let task = c.find_task("Worksheet 3.2").unwrap().remove(0);
    let id = task["id"].as_str().unwrap().to_string();
    let schedule_id = task["schedule_id"].as_str().unwrap().to_string();
    assert!(matches!(
        c.set_task_done(&schedule_id, true),
        Err(Error::Msl(_))
    ));
    assert_eq!(fake.completed_by_id(&id), Some(false));
}

#[test]
fn delete_requires_schedule_id() {
    let fake = FakeMSL::start();
    let c = logged_in(&fake);
    let task = c.find_task("Worksheet 3.2").unwrap().remove(0);
    let id = task["id"].as_str().unwrap().to_string();
    let schedule_id = task["schedule_id"].as_str().unwrap().to_string();
    assert!(matches!(c.delete_task(&id), Err(Error::Msl(_))));
    assert!(titles(&fake).contains(&"Worksheet 3.2".to_string()));
    c.delete_task(&schedule_id).unwrap();
    assert!(!titles(&fake).contains(&"Worksheet 3.2".to_string()));
}

#[test]
fn reopen_marks_task_incomplete() {
    let fake = FakeMSL::start();
    let c = logged_in(&fake);
    let task = c.find_task("Old quiz corrections").unwrap().remove(0);
    let id = task["id"].as_str().unwrap().to_string();
    fake.set_completed_by_id(&id, true);
    c.set_task_done(&id, false).unwrap();
    assert_eq!(fake.completed_by_id(&id), Some(false));
}

#[test]
fn cli_add_then_lists() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let r = cli(
        &fake,
        dir.path(),
        &["add", "Vocab quiz", "--due", "tomorrow", "--note", "unit 5"],
    );
    assert_eq!(r.code, 0, "{}", r.combined());
    assert!(r.stdout.contains("added"));
    assert!(titles(&fake).contains(&"Vocab quiz".to_string()));
    let shown = cli(&fake, dir.path(), &["tasks"]);
    assert!(shown.stdout.contains("Vocab quiz"));
    assert!(shown.stdout.contains("unit 5"));
}

#[test]
fn cli_add_due_words() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    for word in ["today", "tomorrow"] {
        let r = cli(
            &fake,
            dir.path(),
            &["add", &format!("task {word}"), "--due", word, "--json"],
        );
        assert_eq!(r.code, 0, "{}", r.combined());
        assert!(r.stdout.trim().starts_with('{'));
    }
    assert_eq!(fake.task_count(), 6);
}

#[test]
fn cli_add_unknown_course_lists_choices() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let r = cli(
        &fake,
        dir.path(),
        &["add", "Thing", "--due", "today", "--course", "Astronomy"],
    );
    assert_eq!(r.code, 1);
    assert!(r.combined().contains("no subject matching"));
    assert!(
        r.combined().contains("Biology"),
        "shows the real subjects as choices"
    );
}

#[test]
fn cli_add_with_course() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let r = cli(
        &fake,
        dir.path(),
        &[
            "add",
            "Cell diagram",
            "--due",
            "today",
            "--course",
            "bio",
            "--json",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.combined());
    let created = fake.task_by_title("Cell diagram").unwrap();
    assert_eq!(created["subject_id"], "subj-bio");
}

#[test]
fn cli_add_bad_time() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let r = cli(
        &fake,
        dir.path(),
        &["add", "x", "--due", "today", "--at", "quarter to five"],
    );
    assert_eq!(r.code, 1);
    assert!(r.combined().contains("HH:MM"));
    let r = cli(
        &fake,
        dir.path(),
        &["add", "x", "--due", "today", "--at", "25:00"],
    );
    assert_eq!(r.code, 1);
}

#[test]
fn cli_add_with_valid_time() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let r = cli(
        &fake,
        dir.path(),
        &[
            "add",
            "Timed thing",
            "--due",
            "today",
            "--at",
            "16:45",
            "--json",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.combined());
    let requests = fake.requests();
    let req = requests
        .iter()
        .rev()
        .find(|x| x.method == "POST" && x.path.ends_with("/user-schedule"))
        .unwrap();
    assert_eq!(req.body["task_has_time"], true);
    assert!(req.body["start_time"]
        .as_str()
        .unwrap()
        .ends_with("16:45:00.000"));
}

#[test]
fn cli_add_time_without_date() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let r = cli(&fake, dir.path(), &["add", "x", "--at", "16:00"]);
    assert_eq!(r.code, 2, "{}", r.combined());
    assert!(r.combined().contains("--due"), "{}", r.combined());
    assert!(
        !fake.requests().iter().any(|q| q.method == "POST"),
        "nothing may reach the API"
    );
}

#[test]
fn cli_add_requires_due_date() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let r = cli(&fake, dir.path(), &["add", "no date here"]);
    assert_eq!(r.code, 2, "{}", r.combined());
    assert!(r.combined().contains("--due"), "{}", r.combined());
    assert!(fake.task_by_title("no date here").is_none());
}

#[test]
fn cli_done_and_undone() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let r = cli(&fake, dir.path(), &["done", "Essay draft"]);
    assert_eq!(r.code, 0, "{}", r.combined());
    assert_eq!(
        fake.task_by_title("Essay draft").unwrap()["completed"],
        true
    );
    let r = cli(&fake, dir.path(), &["undone", "Essay draft"]);
    assert_eq!(r.code, 0, "{}", r.combined());
    assert_eq!(
        fake.task_by_title("Essay draft").unwrap()["completed"],
        false
    );
}

#[test]
fn cli_done_ambiguous_needs_yes() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let r = cli(
        &fake,
        dir.path(),
        &["add", "Worksheet 3.2 extra", "--due", "today"],
    );
    assert_eq!(r.code, 0, "{}", r.combined());
    let r = cli(&fake, dir.path(), &["done", "Worksheet 3.2"]);
    assert_eq!(r.code, 1);
    assert!(r.combined().contains("2 tasks match"));
    let r = cli(&fake, dir.path(), &["done", "Worksheet 3.2", "--yes"]);
    assert_eq!(r.code, 0, "{}", r.combined());
}

#[test]
fn cli_done_unknown() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let r = cli(&fake, dir.path(), &["done", "nonexistent homework"]);
    assert_eq!(r.code, 1);
    assert!(r.combined().contains("no task matching"));
}

#[test]
fn cli_rm_needs_confirmation() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let base = fake.base();
    let args = [
        "rm",
        "Lab report",
        "--base",
        &base,
        "-e",
        data::EMAIL,
        "-p",
        data::PASSWORD,
    ];
    let r = run_msl(dir.path(), &args, Some("n\n"));
    assert_eq!(r.code, 1, "{}", r.combined());
    assert!(titles(&fake).contains(&"Lab report".to_string()));

    let r = run_msl(dir.path(), &args, Some("y\n"));
    assert_eq!(r.code, 0, "{}", r.combined());
    assert!(!titles(&fake).contains(&"Lab report".to_string()));
}

#[test]
fn cli_rm_completed_task() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    fake.set_completed_by_title("Old quiz", true);
    let r = cli(&fake, dir.path(), &["rm", "Old quiz", "--yes"]);
    assert_eq!(r.code, 0, "{}", r.combined());
    assert!(!titles(&fake).contains(&"Old quiz corrections".to_string()));
}

#[test]
fn write_commands_in_help() {
    let dir = tempfile::tempdir().unwrap();
    let r = run_msl(dir.path(), &["--help"], None);
    for cmd in ["add", "done", "undone", "rm"] {
        assert!(r.stdout.contains(cmd), "{}", r.stdout);
    }
}
