use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, Timelike};

/// Today's date in the machine's local timezone. MSL sends naive local
/// timestamps, so all date comparisons stay in local wall-clock time rather
/// than converting through UTC.
pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

/// The current local wall-clock time, matching MSL's naive timestamps.
pub fn now() -> NaiveDateTime {
    Local::now().naive_local()
}

pub fn isoformat(dt: NaiveDateTime) -> String {
    let micros = dt.nanosecond() / 1_000;
    if micros == 0 {
        dt.format("%Y-%m-%dT%H:%M:%S").to_string()
    } else {
        format!("{}.{:06}", dt.format("%Y-%m-%dT%H:%M:%S"), micros)
    }
}

pub fn date_iso(day: NaiveDate) -> String {
    day.format("%Y-%m-%d").to_string()
}

pub fn fmt_clock(time: NaiveTime) -> String {
    let hour = time.hour();
    let hour12 = match hour % 12 {
        0 => 12,
        h => h,
    };
    format!(
        "{}:{:02} {}",
        hour12,
        time.minute(),
        if hour < 12 { "AM" } else { "PM" }
    )
}

pub fn due_label(dt: NaiveDateTime) -> String {
    dt.format("%a %b %-d").to_string()
}

pub fn day_label(day: NaiveDate) -> String {
    day.format("%a %b %-d").to_string()
}

pub fn stamp(dt: NaiveDateTime) -> String {
    format!("{}.000", dt.format("%Y-%m-%dT%H:%M:%S"))
}

pub fn week_start(day: NaiveDate) -> NaiveDate {
    day - Duration::days(day.weekday().num_days_from_monday() as i64)
}

pub fn parse_day(value: &str) -> Result<NaiveDate, String> {
    let value = value.trim().to_lowercase();
    let today = today();
    if value == "today" || value == "now" {
        return Ok(today);
    }
    if value == "tomorrow" {
        return Ok(today + Duration::days(1));
    }
    if let Ok(day) = NaiveDate::parse_from_str(&value, "%Y-%m-%d") {
        return Ok(day);
    }
    let names = [
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ];
    for (i, name) in names.iter().enumerate() {
        if value.len() >= 3 && name.starts_with(value.as_str()) {
            let delta = (i as i64 - today.weekday().num_days_from_monday() as i64).rem_euclid(7);
            let delta = if delta == 0 { 7 } else { delta };
            return Ok(today + Duration::days(delta));
        }
    }
    Err(format!(
        "'{value}' is not a date; use YYYY-MM-DD, today, or tomorrow"
    ))
}
