use chrono::{
    Datelike, Duration, FixedOffset, Local, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Utc,
};

fn parse_tz_offset(raw: &str) -> Option<FixedOffset> {
    let raw = raw.trim();
    if raw.eq_ignore_ascii_case("utc") || raw == "Z" {
        return FixedOffset::east_opt(0);
    }
    let (sign, rest) = match raw.chars().next() {
        Some('+') => (1, &raw[1..]),
        Some('-') => (-1, &raw[1..]),
        _ => return None,
    };
    let (hours, minutes) = rest.split_once(':').unwrap_or((rest, "0"));
    let hours: i32 = hours.parse().ok()?;
    let minutes: i32 = minutes.parse().ok()?;
    if hours > 23 || minutes > 59 {
        return None;
    }
    FixedOffset::east_opt(sign * (hours * 3600 + minutes * 60))
}

/// The timezone MSL wall-clock times are interpreted in: `MSL_TZ` when set
/// (`UTC`, `Z`, or a `+HH:MM` / `-HH:MM` offset), otherwise the machine's
/// local offset.
pub fn timezone() -> FixedOffset {
    if let Ok(raw) = std::env::var("MSL_TZ") {
        if let Some(offset) = parse_tz_offset(&raw) {
            return offset;
        }
    }
    *Local::now().offset()
}

/// Today's date in the configured timezone. MSL sends naive wall-clock
/// timestamps, so date comparisons stay in that timezone rather than
/// converting every timestamp through UTC.
pub fn today() -> NaiveDate {
    now().date()
}

/// The current wall-clock time in the configured timezone.
pub fn now() -> NaiveDateTime {
    Utc::now().with_timezone(&timezone()).naive_local()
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
