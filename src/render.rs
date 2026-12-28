use chrono::{Duration, NaiveDate};
use serde_json::Value;

use crate::client::User;
use crate::dates;
use crate::parse::{self, Occurrence, Task};

fn render_table(headers: &[&str], rows: &[Vec<String>]) -> Vec<String> {
    let ncols = headers.len();
    let widths: Vec<usize> = (0..ncols)
        .map(|i| {
            rows.iter()
                .filter_map(|r| r.get(i))
                .map(|c| c.chars().count())
                .chain(std::iter::once(headers[i].chars().count()))
                .max()
                .unwrap_or(0)
        })
        .collect();
    let format_row = |cells: Vec<String>| -> String {
        let mut line = String::new();
        for (i, width) in widths.iter().enumerate() {
            let cell = cells.get(i).cloned().unwrap_or_default();
            let pad = width.saturating_sub(cell.chars().count());
            line.push_str(&cell);
            line.push_str(&" ".repeat(pad));
            if i + 1 < ncols {
                line.push_str("  ");
            }
        }
        line.trim_end().to_string()
    };
    let mut lines = Vec::new();
    lines.push(format_row(headers.iter().map(|s| s.to_string()).collect()));
    for row in rows {
        lines.push(format_row(row.clone()));
    }
    lines
}

pub fn header(user: Option<&User>, subtitle: &str) -> String {
    let mut out = String::new();
    if let Some(user) = user {
        let name = user.name();
        if !name.is_empty() {
            out.push_str(&name);
        }
        if !user.email.is_empty() && name != user.email {
            out.push_str(&format!("  ·  {}", user.email));
        }
        if user.is_subscribed {
            out.push_str("  ·  MSL+");
        }
    }
    if !subtitle.is_empty() {
        out.push_str(&format!("  ·  {subtitle}"));
    }
    out
}

pub fn day_heading(day: NaiveDate) -> String {
    let today = dates::today();
    let delta = (day - today).num_days();
    let label = dates::day_label(day);
    match delta {
        0 => format!("{label}  (today)"),
        1 => format!("{label}  (tomorrow)"),
        -1 => format!("{label}  (yesterday)"),
        _ => label,
    }
}

pub fn events_table(items: &[Occurrence], show_date: bool, now_marker: bool) -> Vec<String> {
    let now = dates::now();
    let mut marked = false;
    let mut rows = Vec::new();
    for o in items {
        let is_now = now_marker
            && !marked
            && matches!((o.start, o.end), (Some(s), Some(e)) if s <= now && now <= e);
        if is_now {
            marked = true;
        }
        let marker = if is_now { "▸" } else { "" };
        let when = if !show_date {
            o.time_label()
        } else {
            match o.start {
                Some(s) => s.format("%a %-m/%-d %-I:%M %p").to_string(),
                None => "—".to_string(),
            }
        };
        let mut what = String::new();
        if matches!(o.kind.as_str(), "TASK" | "EXAM" | "HOLIDAY") {
            what.push_str(&parse::capitalize(&o.kind));
            what.push(' ');
        }
        what.push_str(&o.title);
        if !o.details.is_empty() {
            what.push_str(&format!("  {}", o.details));
        }
        let where_bits: Vec<&str> = [o.room.as_str(), o.teacher.as_str()]
            .into_iter()
            .filter(|b| !b.is_empty())
            .collect();
        rows.push(vec![marker.to_string(), when, what, where_bits.join(" · ")]);
    }
    let when_header = if show_date { "When" } else { "Time" };
    render_table(&["", when_header, "What", "Where"], &rows)
}

pub fn task_block(tasks: &[Task], title: &str, empty: &str) -> Vec<String> {
    let mut lines = vec![title.to_string()];
    if tasks.is_empty() {
        lines.push(empty.to_string());
        return lines;
    }
    let mut rows = Vec::new();
    for task in tasks {
        let mark = if task.overdue() {
            "✗"
        } else if task.completed {
            "✓"
        } else {
            ""
        };
        let label = if task.due.is_some() {
            task.due_label()
        } else {
            "—".to_string()
        };
        rows.push(vec![
            mark.to_string(),
            label,
            task.title.clone(),
            task.subject.clone(),
        ]);
    }
    lines.extend(render_table(&["", "Due", "Task", "Course"], &rows));
    lines
}

pub fn render_today(
    user: &User,
    items: &[Occurrence],
    tasks: &[Task],
    holiday: bool,
) -> Vec<String> {
    let today = dates::today();
    let mut lines = vec![header(Some(user), &day_heading(today)), String::new()];
    if holiday {
        lines.push("Holiday — no classes scheduled".to_string());
        lines.push(String::new());
    } else if items.is_empty() {
        lines.push("nothing scheduled today".to_string());
        lines.push(String::new());
    } else {
        lines.extend(events_table(items, false, true));
        lines.push(String::new());
    }
    lines.extend(task_block(tasks, "Tasks due today", "no tasks due today"));
    lines
}

pub fn render_week(user: &User, items: &[Occurrence], start: NaiveDate) -> Vec<String> {
    let today = dates::today();
    let mut lines = vec![header(
        Some(user),
        &format!("week of {}", start.format("%b %-d")),
    )];
    for i in 0..7 {
        let day = start + Duration::days(i);
        let day_items: Vec<Occurrence> = items
            .iter()
            .filter(|o| o.date() == Some(day))
            .cloned()
            .collect();
        lines.push(String::new());
        lines.push(day_heading(day));
        if day_items.is_empty() {
            lines.push("  nothing".to_string());
        } else {
            lines.extend(events_table(&day_items, false, day == today));
        }
    }
    lines
}

pub fn render_timetable(user: &User, items: &[Occurrence], day: NaiveDate) -> Vec<String> {
    let mut lines = vec![header(
        Some(user),
        &format!("timetable · {}", day.format("%A")),
    )];
    lines.push(String::new());
    if items.is_empty() {
        lines.push("no classes on this weekday".to_string());
        return lines;
    }
    lines.extend(events_table(items, false, false));
    lines
}

pub fn render_tasks(user: &User, tasks: &[Task], title: &str, show_completed: bool) -> Vec<String> {
    let mut lines = vec![header(Some(user), title), String::new()];
    let shown: Vec<&Task> = tasks
        .iter()
        .filter(|t| show_completed || !t.completed)
        .collect();
    if shown.is_empty() {
        lines.push("nothing here".to_string());
        return lines;
    }
    let mut rows = Vec::new();
    for task in shown {
        let mark = if task.overdue() {
            "✗"
        } else if task.completed {
            "✓"
        } else {
            ""
        };
        let mut notes = Vec::new();
        if !task.subtasks.is_empty() {
            notes.push(format!("{} steps", task.subtasks.len()));
        }
        if !task.details.is_empty() {
            notes.push(task.details.clone());
        }
        rows.push(vec![
            mark.to_string(),
            task.due_label(),
            task.title.clone(),
            task.subject.clone(),
            notes.join(" · "),
        ]);
    }
    lines.extend(render_table(&["", "Due", "Task", "Course", "Notes"], &rows));
    lines
}

pub fn render_exams(user: Option<&User>, exams: &[Task]) -> Vec<String> {
    let mut lines = vec![header(user, "exams"), String::new()];
    if exams.is_empty() {
        lines.push("no exams scheduled".to_string());
        return lines;
    }
    let mut rows = Vec::new();
    for exam in exams {
        let when = match exam.due {
            Some(due) => due.format("%a %b %-d %-I:%M %p").to_string(),
            None => "—".to_string(),
        };
        rows.push(vec![when, exam.title.clone(), exam.subject.clone()]);
    }
    lines.extend(render_table(&["When", "Exam", "Course"], &rows));
    lines
}

pub fn to_json(value: &Value) -> String {
    match serde_json::to_string_pretty(value) {
        Ok(text) => text,
        Err(e) => {
            eprintln!("warning: could not serialize JSON output: {e}");
            "{}".to_string()
        }
    }
}
