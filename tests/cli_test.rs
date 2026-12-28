mod common;

use std::path::Path;

use chrono::{Datelike, Duration, Local};
use common::{data, fake_msl::FakeMSL, run_msl, Output};
use serde_json::Value;

fn cli(fake: &FakeMSL, dir: &Path, args: &[&str]) -> Output {
    let base = fake.base();
    let mut all: Vec<&str> = args.to_vec();
    all.extend(["--base", &base, "-e", data::EMAIL, "-p", data::PASSWORD]);
    run_msl(dir, &all, None)
}

fn today_date() -> chrono::NaiveDate {
    Local::now().date_naive()
}

#[test]
fn whoami() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let r = cli(&fake, dir.path(), &["whoami"]);
    assert_eq!(r.code, 0, "{}", r.combined());
    assert!(r.combined().contains("Test Student"));
    assert!(r.combined().contains(data::EMAIL));
    assert!(r.combined().contains("session.json"));
    assert!(r.combined().contains("classes"));
}

#[test]
fn whoami_caches_and_reuses_session() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    assert_eq!(cli(&fake, dir.path(), &["whoami"]).code, 0);
    let logins = |fake: &FakeMSL| {
        fake.requests()
            .iter()
            .filter(|r| r.raw_path.ends_with("/auth/login"))
            .count()
    };
    assert_eq!(logins(&fake), 1);
    let base = fake.base();
    let r = run_msl(dir.path(), &["whoami", "--base", &base], None);
    assert_eq!(r.code, 0, "{}", r.combined());
    assert_eq!(logins(&fake), 1, "second run reuses the cached session");
}

#[test]
fn login_failure_exits_2() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let base = fake.base();
    let r = run_msl(
        dir.path(),
        &["today", "--base", &base, "-e", data::EMAIL, "-p", "wrong"],
        None,
    );
    assert_eq!(r.code, 2);
    assert!(r.combined().contains("login failed"));
}

#[test]
fn today() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let r = cli(&fake, dir.path(), &["today"]);
    assert_eq!(r.code, 0, "{}", r.combined());
    let out = r.stdout;
    assert!(out.contains("today"));
    assert!(out.contains("Algebra I") && out.contains("Tennis"));
    assert!(out.contains("8:50 AM – 9:35 AM"));
    assert!(out.contains("Lab report"), "tasks due today are listed");
    assert!(out.contains("Worksheet 3.2"), "overdue tasks show up too");
}

#[test]
fn today_json() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let r = cli(&fake, dir.path(), &["today", "--json"]);
    assert_eq!(r.code, 0, "{}", r.combined());
    let data: Value = r.try_json().unwrap();
    assert_eq!(data["user"]["email"], data::EMAIL);
    let classes = data["classes"].as_array().unwrap();
    assert!(classes.iter().any(|c| c["title"] == "Algebra I"));
    let tasks = data["tasks"].as_array().unwrap();
    assert!(tasks.iter().any(|t| t["title"] == "Worksheet 3.2"));
}

#[test]
fn week() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let r = cli(&fake, dir.path(), &["week"]);
    assert_eq!(r.code, 0, "{}", r.combined());
    for day in ["Mon", "Tue", "Wed", "Thu", "Fri"] {
        assert!(r.stdout.contains(day), "missing {day} in {}", r.stdout);
    }
    assert!(r.stdout.contains("Tasks this week") || r.stdout.contains("Midterm"));
}

#[test]
fn week_start_and_next() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let today = today_date();
    let monday = today - Duration::days(today.weekday().num_days_from_monday() as i64);
    let r = cli(&fake, dir.path(), &["week", "--json"]);
    let data: Value = r.try_json().unwrap();
    assert_eq!(data["start"], monday.format("%Y-%m-%d").to_string());
    let later = cli(&fake, dir.path(), &["week", "--next", "--json"]);
    let later_data: Value = later.try_json().unwrap();
    assert_eq!(
        later_data["start"],
        (monday + Duration::days(7)).format("%Y-%m-%d").to_string()
    );
}

#[test]
fn week_bad_date() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let r = cli(&fake, dir.path(), &["week", "--start", "soon"]);
    assert_eq!(r.code, 1);
    assert!(r.combined().contains("YYYY-MM-DD"));
}

#[test]
fn timetable() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let r = cli(&fake, dir.path(), &["timetable"]);
    assert_eq!(r.code, 0, "{}", r.combined());
    assert!(r.stdout.contains("timetable"));
    assert!(r.stdout.contains("Biology"));
}

#[test]
fn timetable_day() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let mut day = today_date() + Duration::days(1);
    while day.weekday().num_days_from_monday() >= 5 {
        day += Duration::days(1);
    }
    let r = cli(
        &fake,
        dir.path(),
        &["timetable", "--day", &day.format("%Y-%m-%d").to_string()],
    );
    assert_eq!(r.code, 0, "{}", r.combined());
    assert!(r.stdout.contains(&day.format("%A").to_string()));
    assert!(r.stdout.contains("English 10"));
}

#[test]
fn tasks() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let r = cli(&fake, dir.path(), &["tasks"]);
    assert_eq!(r.code, 0, "{}", r.combined());
    assert!(r.stdout.contains("Worksheet 3.2"));
    assert!(r.stdout.contains("Essay draft"));
    assert!(
        !r.stdout.contains("Old quiz corrections"),
        "completed tasks are hidden by default"
    );
    assert!(r.stdout.contains("2 steps"));
}

#[test]
fn tasks_all() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let r = cli(&fake, dir.path(), &["tasks", "--all"]);
    assert_eq!(r.code, 0, "{}", r.combined());
    assert!(r.stdout.contains("Old quiz corrections"));
}

#[test]
fn tasks_overdue() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let r = cli(&fake, dir.path(), &["tasks", "--overdue", "--json"]);
    let data: Value = r.try_json().unwrap();
    let titles: Vec<&str> = data["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, vec!["Worksheet 3.2"]);
}

#[test]
fn exams() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    let r = cli(&fake, dir.path(), &["exams"]);
    assert_eq!(r.code, 0, "{}", r.combined());
    assert!(r.stdout.contains("Midterm") && r.stdout.contains("Biology"));
}

#[test]
fn logout() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeMSL::start();
    assert_eq!(cli(&fake, dir.path(), &["whoami"]).code, 0);
    assert!(dir.path().join("session.json").exists());
    let r = run_msl(dir.path(), &["logout"], None);
    assert_eq!(r.code, 0, "{}", r.combined());
    assert!(!dir.path().join("session.json").exists());
}

#[test]
fn help() {
    let dir = tempfile::tempdir().unwrap();
    let r = run_msl(dir.path(), &["--help"], None);
    assert_eq!(r.code, 0);
    for cmd in [
        "today",
        "week",
        "timetable",
        "tasks",
        "exams",
        "whoami",
        "logout",
    ] {
        assert!(r.stdout.contains(cmd), "help missing {cmd}: {}", r.stdout);
    }
}

#[test]
fn bad_base_is_rejected_before_any_request() {
    let dir = tempfile::tempdir().unwrap();
    let r = run_msl(
        dir.path(),
        &[
            "today",
            "--base",
            "http://example.com",
            "-e",
            data::EMAIL,
            "-p",
            data::PASSWORD,
        ],
        None,
    );
    assert_eq!(r.code, 2, "{}", r.combined());
    assert!(r.combined().contains("bad --base"), "{}", r.combined());
}
