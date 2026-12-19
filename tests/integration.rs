use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_loglens")
}

fn sample_logs() -> &'static str {
    r#"{"ts":"2026-12-19T10:00:00Z","level":"info","msg":"request ok","service":"api","http":{"status":200,"duration_ms":18}}
{"ts":"2026-12-19T10:00:01Z","level":"warn","msg":"slow query","service":"billing","http":{"status":200,"duration_ms":420}}
{"ts":"2026-12-19T10:00:02Z","level":"error","msg":"upstream timeout","service":"payments","http":{"status":504,"duration_ms":1200}}
{"ts":"2026-12-19T10:00:03Z","level":"error","msg":"upstream timeout","service":"payments","http":{"status":504,"duration_ms":1500}}
ts=2026-12-19T10:00:04Z level=info msg="cache hit" service=api duration_ms=4
"#
}

fn temp_file(name: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("loglens_test_{}_{}.log", name, std::process::id()));
    fs::write(&p, sample_logs()).unwrap();
    p
}

#[test]
fn query_filters_by_level_and_nested_where() {
    let file = temp_file("query");
    let out = Command::new(bin_path())
        .args([
            "query",
            file.to_str().unwrap(),
            "--level",
            "warn",
            "--where",
            "http.status>=500",
            "--no-color",
        ])
        .output()
        .unwrap();

    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains("upstream timeout"));
    assert!(lines[0].contains("service=payments"));

    let _ = fs::remove_file(&file);
}

#[test]
fn stats_computes_metrics_and_group_by_in_json() {
    let file = temp_file("stats");
    let out = Command::new(bin_path())
        .args([
            "stats",
            file.to_str().unwrap(),
            "--group-by",
            "service",
            "--metric",
            "http.duration_ms",
            "--format",
            "json",
        ])
        .output()
        .unwrap();

    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\"total_lines\": 5"));
    assert!(stdout.contains("\"json\": 4, \"logfmt\": 1"));
    assert!(stdout.contains("\"error\": 2"));
    assert!(stdout.contains("\"field\": \"http.duration_ms\", \"count\": 4"));
    assert!(stdout.contains("\"value\": \"payments\", \"count\": 2"));

    let _ = fs::remove_file(&file);
}

#[test]
fn query_supports_stdin_piping() {
    let mut child = Command::new(bin_path())
        .args(["query", "--where", "service=api", "--format", "json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();

    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(sample_logs().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(stdout.lines().count(), 2);
    assert!(stdout.contains("\"message\":\"cache hit\""));
}
