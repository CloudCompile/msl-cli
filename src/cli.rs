use std::io::{BufRead, Write};

use chrono::{Datelike, Duration, NaiveDate};
use clap::{Args, Parser, Subcommand};
use serde_json::{json, Value};

use crate::client::{self, Client, Error, NewTask, Subject, TaskUpdate, User};
use crate::dates;
use crate::parse::{self, Occurrence, Task};
use crate::render;

#[derive(Parser)]
#[command(
    name = "msl",
    version,
    about = "MyStudyLife timetable, tasks and exams in your terminal.",
    arg_required_else_help = true
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Args, Clone)]
struct Conn {
    #[arg(
        long,
        env = "MSL_BASE",
        default_value = client::BASE,
        help = "API base URL (default: https://be.mystudylife.com)"
    )]
    base: String,
    #[arg(
        long,
        short = 'e',
        env = "MSL_EMAIL",
        help = "Account email (or MSL_EMAIL)"
    )]
    email: Option<String>,
    #[arg(
        long,
        short = 'p',
        env = "MSL_PASSWORD",
        help = "Password (or MSL_PASSWORD)"
    )]
    password: Option<String>,
}

#[derive(Subcommand)]
enum Command {
    /// Today's classes plus anything due today.
    Today {
        #[command(flatten)]
        conn: Conn,
        #[arg(long, help = "Machine-readable output")]
        json: bool,
    },
    /// The week ahead: classes, events, tasks and exams by day.
    Week {
        #[command(flatten)]
        conn: Conn,
        #[arg(long, help = "Any date in the week (YYYY-MM-DD)")]
        start: Option<String>,
        #[arg(long = "next", help = "Show next week")]
        next: bool,
        #[arg(long)]
        json: bool,
    },
    /// Your recurring class timetable for a weekday.
    Timetable {
        #[command(flatten)]
        conn: Conn,
        #[arg(long, help = "Weekday to show (default: today)")]
        day: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Every task on your list, soonest first.
    Tasks {
        #[command(flatten)]
        conn: Conn,
        #[arg(long = "all", help = "Include completed tasks")]
        show_completed: bool,
        #[arg(long, help = "Only overdue tasks")]
        overdue: bool,
        #[arg(long)]
        json: bool,
    },
    /// Upcoming exams.
    Exams {
        #[command(flatten)]
        conn: Conn,
        #[arg(long)]
        json: bool,
    },
    /// Show which account the session belongs to (and where it is cached).
    Whoami {
        #[command(flatten)]
        conn: Conn,
    },
    /// Add a task to your list.
    Add {
        /// What the task is
        title: String,
        #[command(flatten)]
        conn: Conn,
        /// Due date: YYYY-MM-DD, today, tomorrow, or a weekday
        #[arg(long, short = 'd', required = true)]
        due: String,
        /// Due time, e.g. 15:30 (makes it a timed task)
        #[arg(long)]
        at: Option<String>,
        /// Subject name, e.g. 'Biology'
        #[arg(long, short = 'c')]
        course: Option<String>,
        /// Description/notes
        #[arg(long, short = 'n', default_value = "")]
        note: String,
        #[arg(long)]
        json: bool,
    },
    /// Mark a task complete.
    Done {
        /// Part of the task title
        #[arg(value_name = "MATCH")]
        match_: String,
        #[command(flatten)]
        conn: Conn,
        #[arg(long, short = 'y', help = "Don't ask if several tasks match")]
        yes: bool,
    },
    /// Reopen a completed task.
    Undone {
        /// Part of the task title
        #[arg(value_name = "MATCH")]
        match_: String,
        #[command(flatten)]
        conn: Conn,
        #[arg(long, short = 'y')]
        yes: bool,
    },
    /// Reschedule a task.
    Move {
        /// Part of the task title
        #[arg(value_name = "MATCH")]
        match_: String,
        /// New due date (YYYY-MM-DD, today, tomorrow, weekday)
        due: String,
        #[command(flatten)]
        conn: Conn,
    },
    /// Change a task's title, date or notes.
    Edit {
        /// Part of the task title
        #[arg(value_name = "MATCH")]
        match_: String,
        /// New title
        #[arg(long, short = 't')]
        title: Option<String>,
        /// New due date
        #[arg(long, short = 'd')]
        due: Option<String>,
        /// New description
        #[arg(long, short = 'n')]
        note: Option<String>,
        #[command(flatten)]
        conn: Conn,
    },
    /// Delete a task.
    Rm {
        /// Part of the task title
        #[arg(value_name = "MATCH")]
        match_: String,
        #[command(flatten)]
        conn: Conn,
        #[arg(long, short = 'y', help = "Don't ask for confirmation")]
        yes: bool,
    },
    /// Forget the cached session tokens.
    Logout,
}

pub fn run() -> i32 {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Today { conn, json } => cmd_today(&conn, json),
        Command::Week {
            conn,
            start,
            next,
            json,
        } => cmd_week(&conn, start.as_deref(), next, json),
        Command::Timetable { conn, day, json } => cmd_timetable(&conn, day.as_deref(), json),
        Command::Tasks {
            conn,
            show_completed,
            overdue,
            json,
        } => cmd_tasks(&conn, show_completed, overdue, json),
        Command::Exams { conn, json } => cmd_exams(&conn, json),
        Command::Whoami { conn } => cmd_whoami(&conn),
        Command::Add {
            title,
            conn,
            due,
            at,
            course,
            note,
            json,
        } => cmd_add(
            &conn,
            &title,
            &due,
            at.as_deref(),
            course.as_deref(),
            &note,
            json,
        ),
        Command::Done { match_, conn, yes } => cmd_set_done(&conn, &match_, true, yes),
        Command::Undone { match_, conn, yes } => cmd_set_done(&conn, &match_, false, yes),
        Command::Move { match_, due, conn } => cmd_move(&conn, &match_, &due),
        Command::Edit {
            match_,
            title,
            due,
            note,
            conn,
        } => cmd_edit(
            &conn,
            &match_,
            title.as_deref(),
            due.as_deref(),
            note.as_deref(),
        ),
        Command::Rm { match_, conn, yes } => cmd_rm(&conn, &match_, yes),
        Command::Logout => {
            client::clear_session();
            println!("session cleared");
            Ok(())
        }
    };
    match result {
        Ok(()) => 0,
        Err(code) => code,
    }
}

fn msl_exit(error: Error) -> i32 {
    match error {
        Error::Login(message) => {
            eprintln!("login failed: {message}");
            2
        }
        Error::AuthExpired(message) | Error::Msl(message) => {
            eprintln!("mystudylife error: {message}");
            1
        }
    }
}

fn connect(conn: &Conn) -> Result<(Client, User), i32> {
    let mut client = match Client::try_new(&conn.base) {
        Ok(client) => client,
        Err(error) => {
            eprintln!("bad --base {}: {error}", conn.base);
            return Err(2);
        }
    };
    let cached = client::load_session();
    let has_cached_tokens = matches!(
        &cached,
        Some(session) if !session.access_token.is_empty() || !session.refresh_token.is_empty()
    );
    let creds = if has_cached_tokens {
        None
    } else {
        match client::resolve_credentials(conn.email.as_deref(), conn.password.as_deref(), true) {
            Ok(creds) => Some(creds),
            Err(error) => return Err(msl_exit(error)),
        }
    };
    match client.ensure_session(creds.as_ref()) {
        Ok(session) => Ok((client, session.user)),
        Err(error) => Err(msl_exit(error)),
    }
}

fn print_lines(lines: &[String]) {
    for line in lines {
        println!("{line}");
    }
}

fn fetch_day(
    client: &Client,
    day: NaiveDate,
) -> Result<(parse::DaySummary, Vec<Occurrence>), Error> {
    let summary = parse::parse_dashboard(&client.dashboard()?);
    let calendar = parse::parse_calendar(&client.calendar(day, day)?);
    let items = parse::on_day(&calendar, day);
    Ok((summary, items))
}

fn cmd_today(conn: &Conn, json_out: bool) -> Result<(), i32> {
    let (client, user) = connect(conn)?;
    let today = dates::today();
    let (summary, today_items) = fetch_day(&client, today).map_err(msl_exit)?;
    let tasks: Vec<Task> =
        parse::open_tasks(&parse::parse_tasks(&client.tasks().map_err(msl_exit)?))
            .into_iter()
            .filter(|t| t.due.map(|d| d.date() <= today).unwrap_or(false))
            .collect();
    if json_out {
        let value = json!({
            "user": user,
            "date": dates::date_iso(today),
            "is_holiday": summary.is_holiday,
            "classes": today_items.iter().map(Occurrence::to_json).collect::<Vec<_>>(),
            "tasks": tasks.iter().map(Task::to_json).collect::<Vec<_>>(),
            "counts": summary.counts,
        });
        println!("{}", render::to_json(&value));
        return Ok(());
    }
    print_lines(&render::render_today(
        &user,
        &today_items,
        &tasks,
        summary.is_holiday,
    ));
    Ok(())
}

fn cmd_week(conn: &Conn, start: Option<&str>, next: bool, json_out: bool) -> Result<(), i32> {
    let mut day = dates::today();
    if let Some(start) = start {
        match NaiveDate::parse_from_str(start, "%Y-%m-%d") {
            Ok(parsed) => day = parsed,
            Err(_) => {
                eprintln!("bad --start '{start}'; use YYYY-MM-DD");
                return Err(1);
            }
        }
    }
    if next {
        day += Duration::days(7);
    }
    let first = dates::week_start(day);
    let last = first + Duration::days(6);
    let (client, user) = connect(conn)?;
    let items = parse::parse_calendar(&client.calendar(first, last).map_err(msl_exit)?);
    let tasks: Vec<Task> =
        parse::open_tasks(&parse::parse_tasks(&client.tasks().map_err(msl_exit)?))
            .into_iter()
            .filter(|t| {
                t.due
                    .map(|d| d.date() >= first && d.date() <= last)
                    .unwrap_or(false)
            })
            .collect();
    let exams: Vec<Task> = parse::parse_tasks(&client.exams().map_err(msl_exit)?)
        .into_iter()
        .filter(|e| {
            e.due
                .map(|d| d.date() >= first && d.date() <= last)
                .unwrap_or(false)
        })
        .collect();
    if json_out {
        let value = json!({
            "user": user,
            "start": dates::date_iso(first),
            "end": dates::date_iso(last),
            "events": items.iter().map(Occurrence::to_json).collect::<Vec<_>>(),
            "tasks": tasks.iter().map(Task::to_json).collect::<Vec<_>>(),
            "exams": exams.iter().map(Task::to_json).collect::<Vec<_>>(),
        });
        println!("{}", render::to_json(&value));
        return Ok(());
    }
    let mut lines = render::render_week(&user, &items, first);
    if !tasks.is_empty() {
        lines.push(String::new());
        lines.extend(render::task_block(&tasks, "Tasks this week", "none"));
    }
    if !exams.is_empty() {
        lines.push(String::new());
        lines.extend(render::render_exams(None, &exams));
    }
    print_lines(&lines);
    Ok(())
}

fn cmd_timetable(conn: &Conn, day: Option<&str>, json_out: bool) -> Result<(), i32> {
    let mut when = dates::today();
    if let Some(day) = day {
        match NaiveDate::parse_from_str(day, "%Y-%m-%d") {
            Ok(parsed) => when = parsed,
            Err(_) => {
                eprintln!("bad --day '{day}'; use YYYY-MM-DD");
                return Err(1);
            }
        }
    }
    let (client, user) = connect(conn)?;
    let first = dates::week_start(when);
    let items = parse::parse_calendar(
        &client
            .calendar(first, first + Duration::days(6))
            .map_err(msl_exit)?,
    );
    let target = first + Duration::days(when.weekday().num_days_from_monday() as i64);
    let day_items = parse::on_day(&items, target);
    if json_out {
        let value = json!({
            "user": user,
            "date": dates::date_iso(when),
            "classes": day_items.iter().map(Occurrence::to_json).collect::<Vec<_>>(),
        });
        println!("{}", render::to_json(&value));
        return Ok(());
    }
    print_lines(&render::render_timetable(&user, &day_items, when));
    Ok(())
}

fn cmd_tasks(conn: &Conn, show_completed: bool, overdue: bool, json_out: bool) -> Result<(), i32> {
    let (client, user) = connect(conn)?;
    let mut items = parse::parse_tasks(&client.tasks().map_err(msl_exit)?);
    if overdue {
        items.retain(|t| t.overdue());
    }
    if json_out {
        let listed = if show_completed {
            items.clone()
        } else {
            parse::open_tasks(&items)
        };
        let value = json!({
            "user": user,
            "tasks": listed.iter().map(Task::to_json).collect::<Vec<_>>(),
        });
        println!("{}", render::to_json(&value));
        return Ok(());
    }
    print_lines(&render::render_tasks(
        &user,
        &items,
        "tasks",
        show_completed,
    ));
    Ok(())
}

fn cmd_exams(conn: &Conn, json_out: bool) -> Result<(), i32> {
    let (client, user) = connect(conn)?;
    let items = parse::parse_tasks(&client.exams().map_err(msl_exit)?);
    if json_out {
        let value = json!({
            "user": user,
            "exams": items.iter().map(Task::to_json).collect::<Vec<_>>(),
        });
        println!("{}", render::to_json(&value));
        return Ok(());
    }
    print_lines(&render::render_exams(Some(&user), &items));
    Ok(())
}

fn cmd_whoami(conn: &Conn) -> Result<(), i32> {
    let (client, user) = connect(conn)?;
    let today = dates::today();
    println!("{}", render::header(Some(&user), "signed in"));
    println!("session: {}", client::path("session.json").display());
    let (_, items) = fetch_day(&client, today).map_err(msl_exit)?;
    let dash = parse::parse_dashboard(&client.dashboard().map_err(msl_exit)?);
    println!(
        "today: {} classes · {} tasks · {} exams",
        items.len(),
        dash.counts.tasks,
        dash.counts.exams
    );
    Ok(())
}

fn parse_at(day: NaiveDate, at: &str) -> Option<chrono::NaiveDateTime> {
    let (hour, minute) = at.trim().split_once(':')?;
    let hour: u32 = hour.trim().parse().ok()?;
    let minute: u32 = minute.trim().parse().ok()?;
    if hour >= 24 || minute >= 60 {
        return None;
    }
    day.and_hms_opt(hour, minute, 0)
}

fn cmd_add(
    conn: &Conn,
    title: &str,
    due: &str,
    at: Option<&str>,
    course: Option<&str>,
    note: &str,
    json_out: bool,
) -> Result<(), i32> {
    let (client, user) = connect(conn)?;
    let when = match dates::parse_day(due) {
        Ok(day) => day,
        Err(message) => {
            eprintln!("{message}");
            return Err(2);
        }
    };
    let start = match at {
        Some(at) => match parse_at(when, at) {
            Some(start) => Some(start),
            None => {
                eprintln!("bad --at '{at}'; use 24h HH:MM, e.g. 15:30");
                return Err(1);
            }
        },
        None => None,
    };
    let subject_id = match course {
        Some(course) => {
            let subjects = client.subjects().map_err(msl_exit)?;
            let needle = course.to_lowercase();
            let matches: Vec<&Subject> = subjects
                .iter()
                .filter(|s| s.name.to_lowercase().contains(&needle))
                .collect();
            if matches.is_empty() {
                let names = if subjects.is_empty() {
                    "none found".to_string()
                } else {
                    subjects
                        .iter()
                        .map(|s| s.name.clone())
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                eprintln!("no subject matching '{course}' ({names})");
                return Err(1);
            }
            let chosen = match subjects
                .iter()
                .find(|s| s.name.eq_ignore_ascii_case(course))
            {
                Some(exact) => exact,
                None => {
                    if matches.len() > 1 {
                        let names = matches
                            .iter()
                            .map(|s| s.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ");
                        eprintln!(
                            "multiple subjects match '{course}': {names}; using {}",
                            matches[0].name
                        );
                    }
                    matches[0]
                }
            };
            Some(chosen.id.clone())
        }
        None => None,
    };
    let request = NewTask {
        title,
        due: Some(when),
        subject_id: subject_id.as_deref(),
        description: note,
        start,
        ..Default::default()
    };
    let created = client.create_task(&request).map_err(msl_exit)?;
    let found: Vec<Value> = client
        .find_task(title)
        .map_err(msl_exit)?
        .into_iter()
        .filter(|t| !parse::truthy(t.get("completed").unwrap_or(&Value::Null)))
        .collect();
    let listed = found.last().cloned();
    if json_out {
        let task_value: Value = match &listed {
            Some(raw) => parse::parse_task(raw).to_json(),
            None => Value::Null,
        };
        let value = json!({"user": user, "created": created, "task": task_value});
        println!("{}", render::to_json(&value));
        return Ok(());
    }
    println!("added {}", title.trim());
    if let Some(raw) = &listed {
        let task = parse::parse_task(raw);
        let subject_label = if task.subject.is_empty() {
            "no course"
        } else {
            task.subject.as_str()
        };
        println!("  {}  ·  {}", task.due_label(), subject_label);
    }
    Ok(())
}

fn meta_title(task: &Value) -> String {
    task.get("meta_data")
        .and_then(|m| m.get("title"))
        .map(parse::sval)
        .unwrap_or_default()
}

fn one_task(
    client: &Client,
    match_: &str,
    yes: bool,
    want_completed: Option<bool>,
    any_state: bool,
) -> Result<Task, i32> {
    let raw = client.tasks().map_err(msl_exit)?;
    let needle = match_.trim().to_lowercase();
    let mut hits: Vec<&Value> = raw
        .iter()
        .filter(|t| meta_title(t).to_lowercase().contains(&needle))
        .collect();
    if !any_state {
        let want = want_completed.unwrap_or(false);
        hits.retain(|t| parse::truthy(t.get("completed").unwrap_or(&Value::Null)) == want);
    }
    if hits.is_empty() {
        eprintln!("no task matching '{match_}'");
        return Err(1);
    }
    if hits.len() > 1 && !yes {
        eprintln!("{} tasks match '{match_}':", hits.len());
        for h in &hits {
            eprintln!("  · {}", meta_title(h));
        }
        eprintln!("be more specific, or pass --yes to take the newest");
        return Err(1);
    }
    Ok(parse::parse_task(hits.last().unwrap()))
}

fn cmd_set_done(conn: &Conn, match_: &str, value: bool, yes: bool) -> Result<(), i32> {
    let (client, _user) = connect(conn)?;
    let task = one_task(&client, match_, yes, Some(!value), false)?;
    client.set_task_done(&task.id, value).map_err(msl_exit)?;
    let verb = if value { "done" } else { "reopened" };
    println!("{verb} {}", task.title);
    Ok(())
}

fn cmd_move(conn: &Conn, match_: &str, due: &str) -> Result<(), i32> {
    let (client, _user) = connect(conn)?;
    let when = match dates::parse_day(due) {
        Ok(day) => day,
        Err(message) => {
            eprintln!("{message}");
            return Err(2);
        }
    };
    let task = one_task(&client, match_, true, None, true)?;
    let raw = client
        .tasks()
        .map_err(msl_exit)?
        .into_iter()
        .find(|t| t.get("id").map(parse::sval).unwrap_or_default() == task.id);
    let Some(raw) = raw else {
        eprintln!("no task matching '{}'", task.title);
        return Err(1);
    };
    client.move_task(&raw, when).map_err(msl_exit)?;
    println!("moved {} → {}", task.title, when.format("%a %b %-d"));
    Ok(())
}

fn cmd_edit(
    conn: &Conn,
    match_: &str,
    title: Option<&str>,
    due: Option<&str>,
    note: Option<&str>,
) -> Result<(), i32> {
    if title.is_none() && due.is_none() && note.is_none() {
        eprintln!("nothing to change (use --title/--due/--note)");
        return Err(1);
    }
    let (client, _user) = connect(conn)?;
    let task = one_task(&client, match_, true, None, true)?;
    let raw = client
        .tasks()
        .map_err(msl_exit)?
        .into_iter()
        .find(|t| t.get("id").map(parse::sval).unwrap_or_default() == task.id);
    let Some(raw) = raw else {
        eprintln!("no task matching '{}'", task.title);
        return Err(1);
    };
    let due_date = match due {
        Some(value) => match dates::parse_day(value) {
            Ok(day) => Some(day),
            Err(message) => {
                eprintln!("{message}");
                return Err(2);
            }
        },
        None => None,
    };
    let update = TaskUpdate {
        title,
        due: due_date,
        description: note,
        subject_id: None,
    };
    client.update_task(&raw, &update).map_err(msl_exit)?;
    println!("updated {}", title.unwrap_or(&task.title));
    Ok(())
}

fn confirm(question: &str) -> bool {
    print!("{question} [y/N]: ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    if std::io::stdin().lock().read_line(&mut line).is_err() {
        return false;
    }
    let answer = line.trim().to_lowercase();
    answer == "y" || answer == "yes"
}

fn cmd_rm(conn: &Conn, match_: &str, yes: bool) -> Result<(), i32> {
    let (client, _user) = connect(conn)?;
    let task = one_task(&client, match_, yes, None, true)?;
    if !yes && !confirm(&format!("Delete “{}”?", task.title)) {
        println!("cancelled");
        return Err(1);
    }
    if task.schedule_id.is_empty() {
        eprintln!("this task has no schedule id; refusing to guess");
        return Err(1);
    }
    client.delete_task(&task.schedule_id).map_err(msl_exit)?;
    println!("deleted {}", task.title);
    Ok(())
}
