# loglens

[![Release](https://img.shields.io/github/v/release/XRen78/loglens?style=flat-square&color=58a6ff)](https://github.com/XRen78/loglens/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-green?style=flat-square)](./LICENSE)
[![Rust](https://img.shields.io/badge/Rust-zero--deps-orange?style=flat-square&logo=rust)](https://www.rust-lang.org/)

**Zero-dependency Rust CLI** to query, analyze (`p50`/`p95`/`p99`), and live-tail structured logs (**JSONL / NDJSON**, **logfmt**, and plain text) directly from your terminal.

```text
$ loglens stats app.log --group-by service --metric http.duration_ms
Lines scanned: 12480  |  Matched: 12480  (json: 10912, logfmt: 1568, plain: 0)

Log Levels:
  INFO    11420 ( 91.5%)  ############################
  WARN      742 (  5.9%)  ##
  ERROR     318 (  2.5%)  #

Metric 'http.duration_ms' (n=10912):
  min=2.10  avg=48.35  p50=24.00  p95=185.40  p99=642.80  max=1890.00

Top 10 by 'service':
     5120  api-gateway
     4310  payments
     3050  billing
```

## Features

- **Zero external dependencies** — built-in JSON & logfmt parsers, compiles in seconds into a single static binary.
- **Auto-format detection** — seamlessly handles mixed JSONL, `logfmt` (`level=error msg="timeout" duration_ms=420`), and plain text logs.
- **Rich filtering (`query`)** — filter by minimum or exact `--level`, repeatable `--where` predicates (`=`, `!=`, `>`, `>=`, `<`, `<=`, `~`, `!~`) with nested dot-path support (`http.status>=500`), and `--contains`.
- **Instant analytics (`stats`)** — log level distribution with ASCII bar chart, top error messages, `--group-by <field>` frequency tables, and `--metric <field>` latency percentiles (`min`, `avg`, `p50`, `p95`, `p99`, `max`), in pretty or JSON format.
- **Live tailing (`tail`)** — follow growing log files in real time with the same structured filters.

## Installation

Download a prebuilt binary from [Releases](https://github.com/XRen78/loglens/releases), or build from source:

```bash
cargo install --git https://github.com/XRen78/loglens
```

## Examples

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

## Contributing

See [CONTRIBUTING.md](./CONTRIBUTING.md).

## License

MIT — see [LICENSE](./LICENSE).
