use loglens::filter::{Predicate, QueryFilter};
use loglens::json::escape_json;
use loglens::parser::{parse_line, Level, LogRecord};
use loglens::stats::StatsAccumulator;
use std::env;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Seek, SeekFrom};
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputFormat {
    Pretty,
    Compact,
    Json,
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        print_help();
        return ExitCode::from(2);
    }

    match args[0].as_str() {
        "-h" | "--help" | "help" => {
            print_help();
            ExitCode::SUCCESS
        }
        "-V" | "--version" | "version" => {
            println!("loglens {}", VERSION);
            ExitCode::SUCCESS
        }
        "query" => run_query(&args[1..]),
        "stats" => run_stats(&args[1..]),
        "tail" => run_tail(&args[1..]),
        other => {
            eprintln!("Unknown command '{}'. Run 'loglens --help' for usage.", other);
            ExitCode::from(2)
        }
    }
}

fn parse_level_flag(spec: &str, filter: &mut QueryFilter) -> Result<(), String> {
    if let Some(exact) = spec.strip_prefix('=') {
        let lvl = Level::parse(exact).ok_or_else(|| format!("Invalid log level '{}'", exact))?;
        filter.exact_level = Some(lvl);
    } else {
        let clean = spec.trim_end_matches('+');
        let lvl = Level::parse(clean).ok_or_else(|| format!("Invalid log level '{}'", spec))?;
        filter.min_level = Some(lvl);
    }
    Ok(())
}

fn run_query(args: &[String]) -> ExitCode {
    let mut filter = QueryFilter::default();
    let mut file_path: Option<String> = None;
    let mut limit: Option<usize> = None;
    let mut format = OutputFormat::Pretty;
    let mut no_color = env::var_os("NO_COLOR").is_some();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--level" | "-l" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("Missing value for --level");
                    return ExitCode::from(2);
                };
                if let Err(e) = parse_level_flag(v, &mut filter) {
                    eprintln!("{}", e);
                    return ExitCode::from(2);
                }
            }
            "--where" | "-w" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("Missing value for --where");
                    return ExitCode::from(2);
                };
                match Predicate::parse(v) {
                    Ok(p) => filter.predicates.push(p),
                    Err(e) => {
                        eprintln!("{}", e);
                        return ExitCode::from(2);
                    }
                }
            }
            "--contains" | "-c" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("Missing value for --contains");
                    return ExitCode::from(2);
                };
                filter.contains = Some(v.clone());
            }
            "--since" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("Missing value for --since");
                    return ExitCode::from(2);
                };
                filter.since = Some(v.clone());
            }
            "--until" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("Missing value for --until");
                    return ExitCode::from(2);
                };
                filter.until = Some(v.clone());
            }
            "--limit" | "-n" => {
                i += 1;
                let Some(v) = args.get(i).and_then(|s| s.parse::<usize>().ok()) else {
                    eprintln!("Invalid integer for --limit");
                    return ExitCode::from(2);
                };
                limit = Some(v);
            }
            "--format" | "-f" => {
                i += 1;
                match args.get(i).map(String::as_str) {
                    Some("pretty") => format = OutputFormat::Pretty,
                    Some("compact") => format = OutputFormat::Compact,
                    Some("json") => format = OutputFormat::Json,
                    _ => {
                        eprintln!("Invalid --format (expected: pretty, compact, json)");
                        return ExitCode::from(2);
                    }
                }
            }
            "--no-color" => no_color = true,
            "-" => file_path = None,
            flag if flag.starts_with('-') => {
                eprintln!("Unknown flag '{}' for 'query'", flag);
                return ExitCode::from(2);
            }
            path => file_path = Some(path.to_string()),
        }
        i += 1;
    }

    let reader: Box<dyn BufRead> = match file_path {
        Some(ref p) => match File::open(p) {
            Ok(f) => Box::new(BufReader::new(f)),
            Err(e) => {
                eprintln!("Failed to open '{}': {}", p, e);
                return ExitCode::from(2);
            }
        },
        None => Box::new(BufReader::new(io::stdin())),
    };

    let mut matched = 0usize;
    for (idx, line_res) in reader.lines().enumerate() {
        let line = match line_res {
            Ok(l) => l,
            Err(e) => {
                eprintln!("Read error: {}", e);
                return ExitCode::from(2);
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        let rec = parse_line(&line, idx + 1);
        if filter.matches(&rec) {
            println!("{}", format_record(&rec, format, !no_color));
            matched += 1;
            if let Some(max) = limit {
                if matched >= max {
                    break;
                }
            }
        }
    }

    ExitCode::SUCCESS
}

fn run_stats(args: &[String]) -> ExitCode {
    let mut filter = QueryFilter::default();
    let mut file_path: Option<String> = None;
    let mut group_by: Option<String> = None;
    let mut metric: Option<String> = None;
    let mut top_n: usize = 10;
    let mut json_out = false;
    let mut no_color = env::var_os("NO_COLOR").is_some();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--level" | "-l" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("Missing value for --level");
                    return ExitCode::from(2);
                };
                if let Err(e) = parse_level_flag(v, &mut filter) {
                    eprintln!("{}", e);
                    return ExitCode::from(2);
                }
            }
            "--where" | "-w" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("Missing value for --where");
                    return ExitCode::from(2);
                };
                match Predicate::parse(v) {
                    Ok(p) => filter.predicates.push(p),
                    Err(e) => {
                        eprintln!("{}", e);
                        return ExitCode::from(2);
                    }
                }
            }
            "--contains" | "-c" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("Missing value for --contains");
                    return ExitCode::from(2);
                };
                filter.contains = Some(v.clone());
            }
            "--since" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("Missing value for --since");
                    return ExitCode::from(2);
                };
                filter.since = Some(v.clone());
            }
            "--until" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("Missing value for --until");
                    return ExitCode::from(2);
                };
                filter.until = Some(v.clone());
            }
            "--group-by" | "-g" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("Missing value for --group-by");
                    return ExitCode::from(2);
                };
                group_by = Some(v.clone());
            }
            "--metric" | "-m" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("Missing value for --metric");
                    return ExitCode::from(2);
                };
                metric = Some(v.clone());
            }
            "--top" => {
                i += 1;
                let Some(v) = args.get(i).and_then(|s| s.parse::<usize>().ok()) else {
                    eprintln!("Invalid integer for --top");
                    return ExitCode::from(2);
                };
                top_n = v;
            }
            "--format" | "-f" => {
                i += 1;
                match args.get(i).map(String::as_str) {
                    Some("pretty") => json_out = false,
                    Some("json") => json_out = true,
                    _ => {
                        eprintln!("Invalid --format for stats (expected: pretty, json)");
                        return ExitCode::from(2);
                    }
                }
            }
            "--no-color" => no_color = true,
            "-" => file_path = None,
            flag if flag.starts_with('-') => {
                eprintln!("Unknown flag '{}' for 'stats'", flag);
                return ExitCode::from(2);
            }
            path => file_path = Some(path.to_string()),
        }
        i += 1;
    }

    let reader: Box<dyn BufRead> = match file_path {
        Some(ref p) => match File::open(p) {
            Ok(f) => Box::new(BufReader::new(f)),
            Err(e) => {
                eprintln!("Failed to open '{}': {}", p, e);
                return ExitCode::from(2);
            }
        },
        None => Box::new(BufReader::new(io::stdin())),
    };

    let mut acc = StatsAccumulator::new(group_by, metric);
    for (idx, line_res) in reader.lines().enumerate() {
        let line = match line_res {
            Ok(l) => l,
            Err(e) => {
                eprintln!("Read error: {}", e);
                return ExitCode::from(2);
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        acc.total_lines += 1;
        let rec = parse_line(&line, idx + 1);
        if filter.matches(&rec) {
            acc.observe(&rec);
        }
    }

    if json_out {
        print!("{}", acc.format_json(top_n));
    } else {
        print!("{}", acc.format_pretty(top_n, !no_color));
    }

    ExitCode::SUCCESS
}

fn run_tail(args: &[String]) -> ExitCode {
    let mut filter = QueryFilter::default();
    let mut file_path: Option<String> = None;
    let mut poll_ms: u64 = 250;
    let mut no_color = env::var_os("NO_COLOR").is_some();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--level" | "-l" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("Missing value for --level");
                    return ExitCode::from(2);
                };
                if let Err(e) = parse_level_flag(v, &mut filter) {
                    eprintln!("{}", e);
                    return ExitCode::from(2);
                }
            }
            "--where" | "-w" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("Missing value for --where");
                    return ExitCode::from(2);
                };
                match Predicate::parse(v) {
                    Ok(p) => filter.predicates.push(p),
                    Err(e) => {
                        eprintln!("{}", e);
                        return ExitCode::from(2);
                    }
                }
            }
            "--contains" | "-c" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("Missing value for --contains");
                    return ExitCode::from(2);
                };
                filter.contains = Some(v.clone());
            }
            "--since" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("Missing value for --since");
                    return ExitCode::from(2);
                };
                filter.since = Some(v.clone());
            }
            "--until" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    eprintln!("Missing value for --until");
                    return ExitCode::from(2);
                };
                filter.until = Some(v.clone());
            }
            "--poll-ms" => {
                i += 1;
                let Some(v) = args.get(i).and_then(|s| s.parse::<u64>().ok()) else {
                    eprintln!("Invalid integer for --poll-ms");
                    return ExitCode::from(2);
                };
                poll_ms = v.max(25);
            }
            "--no-color" => no_color = true,
            flag if flag.starts_with('-') => {
                eprintln!("Unknown flag '{}' for 'tail'", flag);
                return ExitCode::from(2);
            }
            path => file_path = Some(path.to_string()),
        }
        i += 1;
    }

    let Some(path) = file_path else {
        eprintln!("Usage: loglens tail <FILE> [OPTIONS]");
        return ExitCode::from(2);
    };

    let mut file = match File::open(&path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("Failed to open '{}': {}", path, e);
            return ExitCode::from(2);
        }
    };

    if let Err(e) = file.seek(SeekFrom::End(0)) {
        eprintln!("Failed to seek '{}': {}", path, e);
        return ExitCode::from(2);
    }

    let mut reader = BufReader::new(file);
    let mut line_no = 0usize;
    let mut buf = String::new();

    loop {
        buf.clear();
        match reader.read_line(&mut buf) {
            Ok(0) => {
                thread::sleep(Duration::from_millis(poll_ms));
            }
            Ok(_) => {
                line_no += 1;
                let trimmed = buf.trim_end_matches(&['\r', '\n'][..]);
                if trimmed.is_empty() {
                    continue;
                }
                let rec = parse_line(trimmed, line_no);
                if filter.matches(&rec) {
                    println!("{}", format_record(&rec, OutputFormat::Pretty, !no_color));
                }
            }
            Err(e) => {
                eprintln!("Read error: {}", e);
                return ExitCode::from(2);
            }
        }
    }
}

fn format_record(rec: &LogRecord, format: OutputFormat, color: bool) -> String {
    match format {
        OutputFormat::Compact => rec.raw.clone(),
        OutputFormat::Json => {
            let mut entries = Vec::new();
            if let Some(ref ts) = rec.timestamp {
                entries.push(format!("\"timestamp\":\"{}\"", escape_json(ts)));
            }
            if let Some(lvl) = rec.level {
                entries.push(format!("\"level\":\"{}\"", lvl.as_str()));
            }
            entries.push(format!("\"message\":\"{}\"", escape_json(&rec.message)));
            for (k, v) in &rec.fields {
                if matches!(
                    k.as_str(),
                    "timestamp" | "@timestamp" | "ts" | "time" | "level" | "lvl" | "severity" | "msg" | "message"
                ) {
                    continue;
                }
                entries.push(format!("\"{}\":{}", escape_json(k), v.to_json_string()));
            }
            format!("{{{}}}", entries.join(","))
        }
        OutputFormat::Pretty => {
            let mut out = String::new();
            if let Some(ref ts) = rec.timestamp {
                if color {
                    out.push_str(&format!("\x1b[90m{}\x1b[0m ", ts));
                } else {
                    out.push_str(&format!("{} ", ts));
                }
            }
            if let Some(lvl) = rec.level {
                if color {
                    out.push_str(&format!("{}{:<5}\x1b[0m ", lvl.ansi_color(), lvl.as_str()));
                } else {
                    out.push_str(&format!("{:<5} ", lvl.as_str()));
                }
            }
            out.push_str(&rec.message);

            let mut extras = Vec::new();
            for (k, v) in &rec.fields {
                if matches!(
                    k.as_str(),
                    "timestamp" | "@timestamp" | "ts" | "time" | "level" | "lvl" | "severity" | "msg" | "message"
                ) {
                    continue;
                }
                if color {
                    extras.push(format!("\x1b[36m{}\x1b[0m={}", k, v.to_compact_string()));
                } else {
                    extras.push(format!("{}={}", k, v.to_compact_string()));
                }
            }
            if !extras.is_empty() {
                out.push_str("  ");
                out.push_str(&extras.join(" "));
            }
            out
        }
    }
}

fn print_help() {
    println!(
        r#"loglens {} — Fast structured log analyzer for JSONL, logfmt, and plain logs.

USAGE:
  loglens <COMMAND> [OPTIONS] [FILE]

COMMANDS:
  query [FILE]           Filter and pretty-print logs (reads stdin if FILE is omitted)
    -l, --level <LVL>      Minimum level (trace|debug|info|warn|error|fatal), or =warn for exact
    -w, --where <EXPR>     Field filter (repeatable): field=val, field!=val, field>=500, field~text
    -c, --contains <TEXT>  Case-insensitive substring match on raw line
    -n, --limit <N>        Stop after N matching lines
    -f, --format <FMT>     Output format: pretty (default), compact, json
    --no-color             Disable ANSI color output

  stats [FILE]           Compute level breakdown, top errors, group-by counts, and percentiles
    -l, --level <LVL>      Filter by level before aggregating
    -w, --where <EXPR>     Filter by field predicate before aggregating
    -c, --contains <TEXT>  Filter by raw substring
    -g, --group-by <FIELD> Group and count top values for a field (supports dot-paths)
    -m, --metric <FIELD>   Compute min/avg/p50/p95/p99/max for a numeric field
    --top <N>              Max rows for top tables (default: 10)
    -f, --format <FMT>     Output format: pretty (default), json
    --no-color             Disable ANSI color output

  tail <FILE>            Live-follow a log file with filtering
    -l, --level <LVL>      Minimum or exact level filter
    -w, --where <EXPR>     Field filter (repeatable)
    -c, --contains <TEXT>  Substring filter
    --poll-ms <MS>         Poll interval in milliseconds (default: 250)
    --no-color             Disable ANSI color output"#,
        VERSION
    );
}
