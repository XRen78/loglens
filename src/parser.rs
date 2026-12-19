use crate::json::{parse_json, JsonValue};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    Trace = 0,
    Debug = 1,
    Info = 2,
    Warn = 3,
    Error = 4,
    Fatal = 5,
}

impl Level {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "trace" | "trc" | "10" => Some(Level::Trace),
            "debug" | "dbg" | "20" => Some(Level::Debug),
            "info" | "inf" | "information" | "30" => Some(Level::Info),
            "warn" | "warning" | "wrn" | "40" => Some(Level::Warn),
            "error" | "err" | "50" => Some(Level::Error),
            "fatal" | "crit" | "critical" | "panic" | "60" => Some(Level::Fatal),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Level::Trace => "TRACE",
            Level::Debug => "DEBUG",
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
            Level::Fatal => "FATAL",
        }
    }

    pub fn ansi_color(&self) -> &'static str {
        match self {
            Level::Trace => "\x1b[90m",
            Level::Debug => "\x1b[36m",
            Level::Info => "\x1b[32m",
            Level::Warn => "\x1b[33m",
            Level::Error => "\x1b[31m",
            Level::Fatal => "\x1b[35;1m",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    Json,
    Logfmt,
    Plain,
}

#[derive(Debug, Clone)]
pub struct LogRecord {
    pub line_no: usize,
    pub format: LogFormat,
    pub timestamp: Option<String>,
    pub level: Option<Level>,
    pub message: String,
    pub fields: BTreeMap<String, JsonValue>,
    pub raw: String,
}

impl LogRecord {
    pub fn get_field(&self, key: &str) -> Option<&JsonValue> {
        self.fields.get(key)
    }

    pub fn get_field_str(&self, key: &str) -> Option<String> {
        if key == "level" {
            return self.level.map(|l| l.as_str().to_string());
        }
        if key == "msg" || key == "message" {
            return Some(self.message.clone());
        }
        if key == "timestamp" || key == "ts" || key == "time" {
            if let Some(ref ts) = self.timestamp {
                return Some(ts.clone());
            }
        }
        self.fields.get(key).map(|v| v.to_compact_string())
    }

    pub fn get_field_f64(&self, key: &str) -> Option<f64> {
        self.fields.get(key).and_then(|v| v.as_f64())
    }
}

pub fn parse_line(line: &str, line_no: usize) -> LogRecord {
    let trimmed = line.trim();
    if trimmed.starts_with('{') && trimmed.ends_with('}') {
        if let Ok(JsonValue::Object(entries)) = parse_json(trimmed) {
            return from_json_object(entries, line, line_no);
        }
    }

    if let Some(pairs) = parse_logfmt(trimmed) {
        return from_logfmt(pairs, line, line_no);
    }

    from_plain(trimmed, line, line_no)
}

fn from_json_object(entries: Vec<(String, JsonValue)>, raw: &str, line_no: usize) -> LogRecord {
    let mut fields = BTreeMap::new();
    flatten_object("", &entries, &mut fields);

    let timestamp = extract_first_str(&fields, &["timestamp", "@timestamp", "ts", "time"]);
    let level = extract_first_str(&fields, &["level", "lvl", "severity"])
        .and_then(|s| Level::parse(&s));
    let message = extract_first_str(&fields, &["msg", "message", "error", "err"])
        .unwrap_or_default();

    LogRecord {
        line_no,
        format: LogFormat::Json,
        timestamp,
        level,
        message,
        fields,
        raw: raw.to_string(),
    }
}

fn flatten_object(prefix: &str, entries: &[(String, JsonValue)], out: &mut BTreeMap<String, JsonValue>) {
    for (k, v) in entries {
        let full_key = if prefix.is_empty() {
            k.clone()
        } else {
            format!("{}.{}", prefix, k)
        };
        match v {
            JsonValue::Object(nested) => flatten_object(&full_key, nested, out),
            other => {
                out.insert(full_key, other.clone());
            }
        }
    }
}

fn parse_logfmt(line: &str) -> Option<Vec<(String, String)>> {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut pairs = Vec::new();

    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }

        let key_start = i;
        while i < bytes.len() && bytes[i] != b'=' && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' || i == key_start {
            return None;
        }
        let key = &line[key_start..i];
        if !key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        {
            return None;
        }
        i += 1; // '='

        let val = if i < bytes.len() && bytes[i] == b'"' {
            i += 1;
            let mut s = String::new();
            let mut closed = false;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 1;
                    match bytes[i] {
                        b'"' => s.push('"'),
                        b'\\' => s.push('\\'),
                        b'n' => s.push('\n'),
                        b't' => s.push('\t'),
                        other => s.push(other as char),
                    }
                    i += 1;
                } else if bytes[i] == b'"' {
                    i += 1;
                    closed = true;
                    break;
                } else {
                    let ch = line[i..].chars().next().unwrap();
                    s.push(ch);
                    i += ch.len_utf8();
                }
            }
            if !closed {
                return None;
            }
            s
        } else {
            let val_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            line[val_start..i].to_string()
        };

        pairs.push((key.to_string(), val));
    }

    if pairs.len() >= 2 {
        Some(pairs)
    } else {
        None
    }
}

fn from_logfmt(pairs: Vec<(String, String)>, raw: &str, line_no: usize) -> LogRecord {
    let mut fields = BTreeMap::new();
    for (k, v) in pairs {
        let jv = if let Ok(n) = v.parse::<f64>() {
            JsonValue::Number(n)
        } else if v == "true" {
            JsonValue::Bool(true)
        } else if v == "false" {
            JsonValue::Bool(false)
        } else {
            JsonValue::String(v)
        };
        fields.insert(k, jv);
    }

    let timestamp = extract_first_str(&fields, &["timestamp", "ts", "time"]);
    let level = extract_first_str(&fields, &["level", "lvl", "severity"])
        .and_then(|s| Level::parse(&s));
    let message = extract_first_str(&fields, &["msg", "message", "error", "err"])
        .unwrap_or_default();

    LogRecord {
        line_no,
        format: LogFormat::Logfmt,
        timestamp,
        level,
        message,
        fields,
        raw: raw.to_string(),
    }
}

fn from_plain(trimmed: &str, raw: &str, line_no: usize) -> LogRecord {
    let upper = trimmed.to_ascii_uppercase();
    let level = if upper.contains("FATAL") || upper.contains("CRITICAL") || upper.contains("PANIC") {
        Some(Level::Fatal)
    } else if upper.contains("ERROR") || upper.contains("[ERR]") {
        Some(Level::Error)
    } else if upper.contains("WARN") {
        Some(Level::Warn)
    } else if upper.contains("INFO") {
        Some(Level::Info)
    } else if upper.contains("DEBUG") {
        Some(Level::Debug)
    } else if upper.contains("TRACE") {
        Some(Level::Trace)
    } else {
        None
    };

    LogRecord {
        line_no,
        format: LogFormat::Plain,
        timestamp: None,
        level,
        message: trimmed.to_string(),
        fields: BTreeMap::new(),
        raw: raw.to_string(),
    }
}

fn extract_first_str(fields: &BTreeMap<String, JsonValue>, keys: &[&str]) -> Option<String> {
    for &k in keys {
        if let Some(v) = fields.get(k) {
            return Some(v.to_compact_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_jsonl_and_flattens_nested_fields() {
        let rec = parse_line(
            r#"{"ts":"2026-12-19T12:00:00Z","level":"error","msg":"upstream failed","http":{"status":502,"duration_ms":340.5}}"#,
            1,
        );
        assert_eq!(rec.format, LogFormat::Json);
        assert_eq!(rec.level, Some(Level::Error));
        assert_eq!(rec.message, "upstream failed");
        assert_eq!(rec.get_field_f64("http.status"), Some(502.0));
        assert_eq!(rec.get_field_f64("http.duration_ms"), Some(340.5));
    }

    #[test]
    fn parses_logfmt_lines() {
        let rec = parse_line(
            r#"time=2026-12-19T12:01:00Z level=warn msg="slow query" duration_ms=812 service=billing"#,
            2,
        );
        assert_eq!(rec.format, LogFormat::Logfmt);
        assert_eq!(rec.level, Some(Level::Warn));
        assert_eq!(rec.message, "slow query");
        assert_eq!(rec.get_field_f64("duration_ms"), Some(812.0));
        assert_eq!(rec.get_field_str("service").as_deref(), Some("billing"));
    }
}
