mod common;

use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use chrono::{Duration, Local};
use common::{data, fake_msl::FakeMSL};
use msl_cli::client::{self, Client, Credentials, Error};
use serde_json::json;
use tempfile::TempDir;

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn config_dir() -> (TempDir, MutexGuard<'static, ()>) {
    let guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("MSL_CONFIG_DIR", dir.path());
    std::env::remove_var("MSL_CONFIG");
    std::env::remove_var("MSL_EMAIL");
    std::env::remove_var("MSL_PASSWORD");
    std::env::remove_var("MSL_PROVIDER");
    (dir, guard)
}

fn logged_in(fake: &FakeMSL) -> Client {
    let mut client = Client::new(&fake.base());
    client
        .login(&Credentials::new(data::EMAIL, data::PASSWORD))
        .unwrap();
    client
}

#[test]
fn login_sends_provider_email() {
    let (_dir, _guard) = config_dir();
    let fake = FakeMSL::start();
    let mut client = Client::new(&fake.base());
    let session = client
        .login(&Credentials::new(data::EMAIL, data::PASSWORD))
        .unwrap();
    assert_eq!(session.user.email, data::EMAIL);
    assert_eq!(session.access_token, data::ACCESS);
    assert_eq!(session.refresh_token, data::REFRESH);
    let requests = fake.requests();
    let login = requests
        .iter()
        .find(|r| r.raw_path.ends_with("/auth/login"))
        .unwrap();
    assert_eq!(login.body["provider"], "email");
    assert_eq!(login.body["email"], data::EMAIL);
    assert_eq!(login.body["password"], data::PASSWORD);
}

#[test]
fn empty_provider_defaults_to_email() {
    let (_dir, _guard) = config_dir();
    let fake = FakeMSL::start();
    let mut client = Client::new(&fake.base());
    let creds = Credentials {
        provider: String::new(),
        ..Credentials::new(data::EMAIL, data::PASSWORD)
    };
    client.login(&creds).unwrap();
    let requests = fake.requests();
    let login = requests
        .iter()
        .find(|r| r.raw_path.ends_with("/auth/login"))
        .unwrap();
    assert_eq!(login.body["provider"], "email");
}

#[test]
fn wrong_password_raises() {
    let (_dir, _guard) = config_dir();
    let fake = FakeMSL::start();
    let mut client = Client::new(&fake.base());
    let err = client
        .login(&Credentials::new(data::EMAIL, "nope"))
        .unwrap_err();
    match err {
        Error::Login(message) => assert!(message.contains("Invalid email or password")),
        other => panic!("expected login error, got {other:?}"),
    }
}

#[test]
fn calendar_end_date_is_inclusive() {
    let (_dir, _guard) = config_dir();
    let fake = FakeMSL::start();
    let client = logged_in(&fake);
    let today = Local::now().date_naive();
    let same_day = client.calendar(today, today).unwrap();
    let classes = same_day
        .iter()
        .filter(|x| x["entity_type"] == "CLASS")
        .count();
    assert_eq!(classes, 4, "3 classes + lunch");
    assert!(same_day.iter().any(|x| x["entity_type"] == "EXTRA"));
    let requests = fake.requests();
    let sent = requests
        .iter()
        .rev()
        .find(|r| r.path.contains("/user-calendar/calendar"))
        .unwrap();
    let expected = (today + Duration::days(1)).format("%Y-%m-%d").to_string();
    assert_eq!(sent.query_first("end_date"), Some(expected.as_str()));
}

#[test]
fn tasks_come_from_calendar_and_are_deduped() {
    let (_dir, _guard) = config_dir();
    let fake = FakeMSL::start();
    fake.repeat_task_occurrences();
    let client = logged_in(&fake);
    let tasks = client.tasks().unwrap();
    let ids: Vec<String> = tasks
        .iter()
        .map(|t| t["id"].as_str().unwrap_or("").to_string())
        .collect();
    let mut unique = ids.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(
        ids.len(),
        unique.len(),
        "duplicate occurrences must collapse"
    );
    assert_eq!(tasks.len(), 4);
}

#[test]
fn activities_requires_entity_type() {
    let (_dir, _guard) = config_dir();
    let fake = FakeMSL::start();
    let client = logged_in(&fake);
    let exams = client.exams().unwrap();
    assert_eq!(exams[0]["meta_data"]["name"], "Midterm");
    assert!(client.activities("HOLIDAY").unwrap().is_empty());
}

#[test]
fn bad_entity_type_surfaces_server_message() {
    let (_dir, _guard) = config_dir();
    let fake = FakeMSL::start();
    let client = logged_in(&fake);
    let err = client.activities("HOMEWORK").unwrap_err();
    match err {
        Error::Msl(message) => assert!(message.contains("Invalid Entity Tyoe")),
        other => panic!("expected msl error, got {other:?}"),
    }
}

#[test]
fn requests_require_token() {
    let (_dir, _guard) = config_dir();
    let fake = FakeMSL::start();
    let client = Client::new(&fake.base());
    assert!(matches!(client.dashboard(), Err(Error::Login(_))));
}

#[test]
fn expired_token_triggers_refresh() {
    let (_dir, _guard) = config_dir();
    let fake = FakeMSL::start();
    let mut client = logged_in(&fake);
    fake.clear_valid_access();
    client.session.as_mut().unwrap().access_token = "stale".to_string();
    assert!(matches!(client.dashboard(), Err(Error::AuthExpired(_))));
    let refresh_token = client.session.as_ref().unwrap().refresh_token.clone();
    client.refresh(&refresh_token).unwrap();
    assert_eq!(fake.refresh_calls(), 1);
    assert_eq!(
        client.session.as_ref().unwrap().access_token,
        "access-token-2"
    );
    assert_eq!(client.dashboard().unwrap()["classCount"], 3);
}

#[test]
fn ensure_session_uses_cache_without_password() {
    let (_dir, _guard) = config_dir();
    let fake = FakeMSL::start();
    let mut first = Client::new(&fake.base());
    first
        .login(&Credentials::new(data::EMAIL, data::PASSWORD))
        .unwrap();
    client::save_session(first.session.as_ref().unwrap()).unwrap();

    let mut second = Client::new(&fake.base());
    let session = second.ensure_session(None).unwrap();
    assert!(fake.valid_access().contains(&session.access_token));
    let logins = fake
        .requests()
        .iter()
        .skip(1)
        .filter(|r| r.raw_path.ends_with("/auth/login"))
        .count();
    assert_eq!(logins, 0);
}

#[test]
fn ensure_session_refreshes_expired_cache() {
    let (_dir, _guard) = config_dir();
    let fake = FakeMSL::start();
    let mut first = Client::new(&fake.base());
    first
        .login(&Credentials::new(data::EMAIL, data::PASSWORD))
        .unwrap();
    client::save_session(first.session.as_ref().unwrap()).unwrap();

    let mut second = Client::new(&fake.base());
    let session = second.ensure_session_with(None, |_| false).unwrap();
    assert_eq!(fake.refresh_calls(), 1);
    assert_eq!(session.user.email, data::EMAIL);
}

#[test]
fn ensure_session_falls_back_to_login() {
    let (dir, _guard) = config_dir();
    let fake = FakeMSL::start();
    let dead = json!({
        "user": {"email": data::EMAIL},
        "access_token": "dead",
        "refresh_token": "dead",
        "saved_at": 0,
    });
    std::fs::write(dir.path().join("session.json"), dead.to_string()).unwrap();
    let mut client = Client::new(&fake.base());
    let session = client
        .ensure_session_with(Some(&Credentials::new(data::EMAIL, data::PASSWORD)), |_| {
            false
        })
        .unwrap();
    assert_eq!(session.access_token, data::ACCESS);
}

#[test]
fn session_file_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, _guard) = config_dir();
    let fake = FakeMSL::start();
    let mut client = Client::new(&fake.base());
    client
        .login(&Credentials::new(data::EMAIL, data::PASSWORD))
        .unwrap();
    client::save_session(client.session.as_ref().unwrap()).unwrap();
    let path = dir.path().join("session.json");
    assert!(path.exists());
    let mode = path.metadata().unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("correct horse"));
    assert!(!text.contains(data::PASSWORD));
}

#[test]
fn clear_session_removes_file() {
    let (_dir, _guard) = config_dir();
    let fake = FakeMSL::start();
    let mut client = Client::new(&fake.base());
    client
        .login(&Credentials::new(data::EMAIL, data::PASSWORD))
        .unwrap();
    client::save_session(client.session.as_ref().unwrap()).unwrap();
    client::clear_session();
    assert!(client::load_session().is_none());
}

#[test]
fn token_alive_reads_exp() {
    fn jwt(exp: f64) -> String {
        let engine = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let head = engine.encode(b"{\"alg\":\"HS256\"}");
        let body = engine.encode(json!({"exp": exp}).to_string());
        format!("{head}.{body}.sig")
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs_f64();
    assert!(client::token_alive(&jwt(now + 3600.0)));
    assert!(!client::token_alive(&jwt(now - 10.0)));
    assert!(!client::token_alive("garbage"));
}

#[test]
fn resolve_credentials_precedence() {
    let (dir, _guard) = config_dir();
    let config_path = dir.path().join("config");
    std::fs::write(
        &config_path,
        "email=file@example.com\npassword=filepw\nprovider=email\n",
    )
    .unwrap();
    std::env::set_var("MSL_CONFIG", &config_path);
    let creds = client::resolve_credentials(None, None, false).unwrap();
    assert_eq!(creds.email, "file@example.com");
    assert_eq!(creds.password, "filepw");

    std::env::set_var("MSL_EMAIL", "env@example.com");
    assert_eq!(
        client::resolve_credentials(Some("flag@example.com"), None, false)
            .unwrap()
            .email,
        "flag@example.com"
    );
    assert_eq!(
        client::resolve_credentials(None, None, false)
            .unwrap()
            .email,
        "env@example.com"
    );
}

#[test]
fn resolve_credentials_missing() {
    let (dir, _guard) = config_dir();
    std::env::set_var("MSL_CONFIG", dir.path().join("missing"));
    let err = client::resolve_credentials(None, None, false).unwrap_err();
    match err {
        Error::Login(message) => assert!(message.contains("no credentials")),
        other => panic!("expected login error, got {other:?}"),
    }
}

#[test]
fn base_url_validation() {
    assert!(client::validate_base("https://be.mystudylife.com").is_ok());
    assert!(client::validate_base("https://example.com").is_ok());
    assert!(client::validate_base("http://127.0.0.1:8080").is_ok());
    assert!(client::validate_base("http://localhost:3000").is_ok());
    for bad in [
        "http://example.com",
        "file:///etc/passwd",
        "ftp://be.mystudylife.com",
        "be.mystudylife.com",
        "javascript:alert(1)",
        "https://user@evil.example.com",
        "",
    ] {
        assert!(
            client::validate_base(bad).is_err(),
            "{bad} should be rejected"
        );
    }
}

#[test]
fn untrusted_base_never_receives_the_session_token() {
    let (_dir, _guard) = config_dir();
    let mut client = Client::new("https://evil.example.com");
    client.session = Some(client::Session {
        user: client::User::default(),
        access_token: "secret-token".to_string(),
        refresh_token: String::new(),
        saved_at: 0.0,
    });
    let err = client.dashboard().unwrap_err();
    match err {
        Error::Login(message) => assert!(message.contains("untrusted"), "{message}"),
        other => panic!("expected login error, got {other:?}"),
    }
}

#[test]
fn corrupt_session_file_is_ignored() {
    let (dir, _guard) = config_dir();
    std::fs::write(dir.path().join("session.json"), "{ not json").unwrap();
    assert!(client::load_session().is_none());
}
