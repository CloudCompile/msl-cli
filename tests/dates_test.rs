use chrono::{Datelike, Duration, Local, NaiveDate, Utc};

#[test]
fn timezone_defaults_to_local_and_follows_msl_tz() {
    std::env::remove_var("MSL_TZ");
    let local = *Local::now().offset();
    assert_eq!(msl_cli::dates::timezone(), local);
    assert_eq!(msl_cli::dates::today(), Local::now().date_naive());

    std::env::set_var("MSL_TZ", "+14:00");
    let tz = msl_cli::dates::timezone();
    assert_eq!(tz.local_minus_utc(), 14 * 3600);
    let expected = Utc::now().with_timezone(&tz).date_naive();
    let today = msl_cli::dates::today();
    assert!(
        today == expected || today == expected + Duration::days(1),
        "today {today} should follow the configured timezone (expected {expected})"
    );
    assert_eq!(msl_cli::dates::now().date(), today);
    assert_eq!(msl_cli::dates::parse_day("today").unwrap(), today);
    assert_eq!(
        msl_cli::dates::parse_day("tomorrow").unwrap(),
        today + Duration::days(1)
    );
    let monday = msl_cli::dates::parse_day("mon").unwrap();
    assert_eq!(monday.weekday(), chrono::Weekday::Mon);
    assert!(monday > today);
    assert_eq!(
        msl_cli::dates::parse_day("2026-12-01").unwrap(),
        NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()
    );

    std::env::set_var("MSL_TZ", "UTC");
    assert_eq!(msl_cli::dates::timezone().local_minus_utc(), 0);

    std::env::set_var("MSL_TZ", "-05:30");
    assert_eq!(
        msl_cli::dates::timezone().local_minus_utc(),
        -(5 * 3600 + 30 * 60)
    );

    std::env::set_var("MSL_TZ", "not-a-zone");
    assert_eq!(msl_cli::dates::timezone(), *Local::now().offset());
    std::env::remove_var("MSL_TZ");
}
