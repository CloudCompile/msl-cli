mod common;

use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, Timelike};
use common::data;
use msl_cli::parse;
use serde_json::{json, Value};

fn today() -> NaiveDate {
    Local::now().date_naive()
}

fn dt(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32, micro: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(y, mo, d)
        .unwrap()
        .and_hms_micro_opt(h, mi, s, micro)
        .unwrap()
}

#[test]
fn parse_dt_handles_msl_formats() {
    assert_eq!(
        parse::parse_dt(Some(&json!("2026-11-18T09:40:00.464"))),
        Some(dt(2026, 11, 18, 9, 40, 0, 464000))
    );
    assert_eq!(
        parse::parse_dt(Some(&json!("2026-11-18T09:40:00"))),
        Some(dt(2026, 11, 18, 9, 40, 0, 0))
    );
    assert_eq!(
        parse::parse_dt(Some(&json!("2026-11-18 09:40:00"))),
        Some(dt(2026, 11, 18, 9, 40, 0, 0))
    );
    assert_eq!(parse::parse_dt(Some(&json!(""))), None);
    assert_eq!(parse::parse_dt(None), None);
    assert_eq!(parse::parse_dt(Some(&json!("not a date"))), None);
}

#[test]
fn class_occurrence_fields() {
    let occurrences = data::day_occurrences(today());
    let occ = parse::parse_occurrence(&occurrences[0]);
    assert_eq!(occ.kind, "CLASS");
    assert_eq!(occ.title, "Algebra I");
    assert_eq!(occ.subject, "Mathematics");
    assert_eq!(occ.room, "101");
    assert_eq!(occ.time_label(), "8:50 AM – 9:35 AM");
    assert_eq!(occ.duration_minutes(), 45);
    assert_eq!(occ.date(), Some(today()));
}

#[test]
fn calendar_sorting_and_day_filter() {
    let items = parse::parse_calendar(&data::calendar_between(
        &today().format("%Y-%m-%d").to_string(),
        &(today() + Duration::days(7)).format("%Y-%m-%d").to_string(),
    ));
    let starts: Vec<NaiveDateTime> = items.iter().filter_map(|o| o.start).collect();
    let mut sorted = starts.clone();
    sorted.sort();
    assert_eq!(starts, sorted);
    let todays = parse::on_day(&items, today());
    let titles: Vec<&str> = todays.iter().map(|o| o.title.as_str()).collect();
    assert_eq!(&titles[..2], &["Algebra I", "Biology"]);
    assert!(todays.iter().all(|o| o.date() == Some(today())));
}

#[test]
fn extra_event_keeps_details() {
    let occurrences = parse::parse_calendar(&data::day_occurrences(today()));
    let extra = occurrences
        .iter()
        .find(|o| o.kind == "EXTRA")
        .expect("extra event");
    assert_eq!(extra.title, "Tennis");
    assert_eq!(extra.details, "At the rec center");
    assert_eq!(extra.time_label(), "5:30 PM – 7:00 PM");
}

#[test]
fn classes_filter() {
    let occ = parse::parse_calendar(&data::day_occurrences(today()));
    let class_list = parse::classes(&occ);
    let titles: Vec<&str> = class_list.iter().map(|o| o.title.as_str()).collect();
    assert_eq!(titles, vec!["Algebra I", "Biology", "Lunch", "English 10"]);
}

#[test]
fn task_flags() {
    let tasks = parse::parse_tasks(&data::activities_tasks());
    let by_name = |name: &str| tasks.iter().find(|t| t.title == name).expect(name);
    assert!(by_name("Worksheet 3.2").overdue());
    assert!(by_name("Lab report").due_today());
    assert!(!by_name("Essay draft").overdue());
    assert!(by_name("Old quiz corrections").completed);
    assert!(!by_name("Old quiz corrections").overdue());
    assert_eq!(by_name("Lab report").subtasks, vec!["Methods", "Results"]);
    assert_eq!(by_name("Lab report").subject, "Mathematics");
}

#[test]
fn task_sorting_and_open_filter() {
    let tasks = parse::parse_tasks(&data::activities_tasks());
    let dues: Vec<NaiveDateTime> = tasks.iter().filter_map(|t| t.due).collect();
    let mut sorted = dues.clone();
    sorted.sort();
    assert_eq!(dues, sorted);
    let open: Vec<String> = parse::open_tasks(&tasks)
        .into_iter()
        .map(|t| t.title)
        .collect();
    assert_eq!(open.len(), 3);
    for name in ["Worksheet 3.2", "Lab report", "Essay draft"] {
        assert!(open.contains(&name.to_string()));
    }
}

#[test]
fn group_by_day() {
    let groups = parse::group_by_day(&parse::parse_tasks(&data::activities_tasks()));
    let keys: Vec<&NaiveDate> = groups.keys().collect();
    assert!(keys.windows(2).all(|w| w[0] <= w[1]));
    let titles: Vec<&str> = groups[&today()].iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, vec!["Lab report"]);
}

#[test]
fn undated_task_sorts_last_and_has_no_label() {
    let raw =
        vec![json!({"id": "x", "meta_data": {"title": "No deadline"}, "entity_type": "TASK"})];
    let tasks = parse::parse_tasks(&raw);
    let task = &tasks[0];
    assert!(task.due.is_none());
    assert_eq!(task.due_label(), "no date");
    assert!(!task.overdue() && !task.due_today());
}

#[test]
fn exam_parsing() {
    let exam = parse::parse_tasks(&data::activities_exam())[0].clone();
    assert_eq!(exam.kind, "EXAM");
    assert_eq!(exam.title, "Midterm");
    assert_eq!(exam.subject, "Biology");
    assert_eq!(exam.due.unwrap().hour(), 9);
}

#[test]
fn dashboard_counts() {
    let summary = parse::parse_dashboard(&data::dashboard());
    assert_eq!(summary.counts.classes, 3);
    assert_eq!(summary.counts.exams, 1);
    assert_eq!(summary.counts.tasks, 2);
    assert_eq!(summary.counts.events, 0);
    assert!(!summary.is_holiday);
    assert_eq!(summary.classes.len(), 4);
}

#[test]
fn now_next() {
    let occurrences = parse::parse_calendar(&data::day_occurrences(today()));
    let now = today().and_hms_opt(8, 55, 0).unwrap();
    let (current, next) = parse::now_next(&occurrences, Some(now));
    assert_eq!(current.map(|c| c.title), Some("Algebra I".to_string()));
    assert_eq!(next.map(|c| c.title), Some("Biology".to_string()));

    let gap = now.with_hour(10).unwrap().with_minute(30).unwrap();
    let (current, next) = parse::now_next(&occurrences, Some(gap));
    assert!(current.is_none());
    assert_eq!(next.map(|c| c.title), Some("Lunch".to_string()));
}

#[test]
fn weekday_timetable() {
    let wd = today().weekday().num_days_from_monday() as i64;
    let delta = (7 - wd) % 7;
    let delta = if delta == 0 { 7 } else { delta };
    let day = today() + Duration::days(delta);
    let items = parse::parse_calendar(&data::day_occurrences(day));
    let titles: Vec<String> = parse::weekday_timetable(&items, day)
        .into_iter()
        .map(|o| o.title)
        .collect();
    assert_eq!(titles.first().map(String::as_str), Some("Algebra I"));
}

#[test]
fn title_fallbacks() {
    let classy = json!({"entity_type": "CLASS", "meta_data": {}, "subject": {"name": "Chemistry"}});
    let named = json!({"entity_type": "EXAM", "meta_data": {"name": "Final"}});
    let blank = json!({"entity_type": "TASK", "meta_data": {}});
    assert_eq!(parse::title_of(&classy), "Chemistry");
    assert_eq!(parse::title_of(&named), "Final");
    assert_eq!(parse::title_of(&blank), "");
}

#[test]
fn garbage_rows_are_skipped() {
    let items: Vec<Value> = vec![Value::Null, json!("nope"), json!({"entity_type": "CLASS"})];
    assert!(parse::parse_calendar(&items).is_empty());
    assert_eq!(
        parse::parse_tasks(&[json!({"id": "t"})])[0].title,
        "(untitled)"
    );
}

#[test]
fn parse_dt_keeps_utc_markers_working() {
    assert_eq!(
        parse::parse_dt(Some(&json!("2026-11-18T09:40:00Z"))),
        Some(dt(2026, 11, 18, 9, 40, 0, 0))
    );
    assert_eq!(
        parse::parse_dt(Some(&json!("2026-11-18T09:40:00.464Z"))),
        Some(dt(2026, 11, 18, 9, 40, 0, 464000))
    );
}

#[test]
fn number_truthiness_is_false_only_for_zero() {
    assert!(!parse::truthy(&json!(0)));
    assert!(!parse::truthy(&json!(0.0)));
    assert!(parse::truthy(&json!(1)));
    assert!(parse::truthy(&json!(1.5)));
    assert!(!parse::truthy(&json!("")));
    assert!(parse::truthy(&json!("x")));
}

#[test]
fn parse_day_accepts_dates_words_and_weekday_abbreviations() {
    use chrono::Datelike;
    let base = today();
    assert_eq!(msl_cli::dates::parse_day("today").unwrap(), base);
    assert_eq!(
        msl_cli::dates::parse_day("tomorrow").unwrap(),
        base + Duration::days(1)
    );
    assert_eq!(
        msl_cli::dates::parse_day("2026-12-01").unwrap(),
        NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()
    );
    let monday = msl_cli::dates::parse_day("mon").unwrap();
    assert_eq!(monday.weekday(), chrono::Weekday::Mon);
    assert!(monday > base);
    let full = msl_cli::dates::parse_day("Wednesday").unwrap();
    assert_eq!(full.weekday(), chrono::Weekday::Wed);
    assert!(msl_cli::dates::parse_day("money").is_err());
    assert!(msl_cli::dates::parse_day("soon").is_err());
}
