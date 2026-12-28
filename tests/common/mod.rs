#![allow(dead_code)]

pub mod data;
pub mod fake_msl;

use std::ffi::OsStr;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

pub struct Output {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Output {
    pub fn combined(&self) -> String {
        format!("{}{}", self.stdout, self.stderr)
    }

    pub fn try_json(&self) -> Result<serde_json::Value, String> {
        serde_json::from_str(&self.stdout).map_err(|e| {
            format!(
                "stdout was not JSON ({e}); exit code {}, stdout: {}, stderr: {}",
                self.code, self.stdout, self.stderr
            )
        })
    }
}

pub fn run_msl(config_dir: &Path, args: &[&str], stdin: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_msl"));
    command
        .args(args.iter().map(OsStr::new))
        .env("MSL_CONFIG_DIR", config_dir)
        .env_remove("MSL_CONFIG")
        .env_remove("MSL_BASE")
        .env_remove("MSL_EMAIL")
        .env_remove("MSL_PASSWORD")
        .env_remove("MSL_PROVIDER")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if stdin.is_some() {
        command.stdin(Stdio::piped());
    } else {
        command.stdin(Stdio::null());
    }
    let mut child = command.spawn().expect("spawn msl");
    if let Some(input) = stdin {
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
    }
    let output = child.wait_with_output().expect("wait msl");
    Output {
        code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).to_string(),
        stderr: String::from_utf8_lossy(&output.stderr).to_string(),
    }
}
