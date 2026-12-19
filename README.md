# loglens

**Zero-dependency Rust CLI** to query, analyze, and live-tail structured logs (**JSONL / NDJSON**, **logfmt**, and plain text) directly from your terminal.

## Features

- **Zero external dependencies** — built-in JSON & logfmt parsers, compiles in seconds into a single static binary.
- **Auto-format detection** — seamlessly handles mixed JSONL, `logfmt` (`level=error msg="timeout" duration_ms=420`), and plain text logs.
- **Rich filtering (`query`)** — filter by minimum or exact `--level`, repeatable `--where` predicates (`=`, `!=`, `>`, `>=`, `<`, `<=`, `~`, `!~`) with nested dot-path support (`http.status>=500`), and `--contains`.
- **Instant analytics (`stats`)** — log level distribution with ASCII bar chart, top error messages, `--group-by <field>` frequency tables, and `--metric <field>` latency percentiles (`min`, `avg`, `p50`, `p95`, `p99`, `max`), in pretty or JSON format.
- **Live tailing (`tail`)** — follow growing log files in real time with the same structured filters.

## Quickstart

### Build from source

```bash
cargo build --release
```

### Examples

```bash
# Filter errors and warnings where HTTP status >= 500
loglens query app.log --level warn --where http.status>=500

# Pipe from Docker / Kubernetes / journalctl
docker logs my-api 2>&1 | loglens query --where service=payments --where duration_ms>250

# Compute latency percentiles (p50/p95/p99) and group by service
loglens stats app.log --group-by service --metric http.duration_ms

# Export stats as JSON for scripts or dashboards
loglens stats app.log --metric http.duration_ms --format json

# Live-tail a log file, showing only errors
loglens tail /var/log/app.log --level error
```

## Running Tests

```bash
cargo test
```

## License

MIT — see [LICENSE](./LICENSE).
