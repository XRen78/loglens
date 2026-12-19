use crate::json::escape_json;
use crate::parser::{Level, LogFormat, LogRecord};
use std::collections::HashMap;

#[derive(Debug, Default)]
pub struct StatsAccumulator {
    pub total_lines: usize,
    pub matched_lines: usize,
    pub json_count: usize,
    pub logfmt_count: usize,
    pub plain_count: usize,
    pub level_counts: [usize; 7], // Trace..Fatal + Unknown(6)
    pub error_messages: HashMap<String, usize>,
    pub group_by_field: Option<String>,
    pub group_counts: HashMap<String, usize>,
    pub metric_field: Option<String>,
    pub metric_values: Vec<f64>,
}

#[derive(Debug, Clone)]
pub struct MetricSummary {
    pub count: usize,
    pub min: f64,
    pub avg: f64,
    pub p50: f64,
    pub p95: f64,
    pub p99: f64,
    pub max: f64,
}

impl StatsAccumulator {
    pub fn new(group_by: Option<String>, metric: Option<String>) -> Self {
        Self {
            group_by_field: group_by,
            metric_field: metric,
            ..Default::default()
        }
    }

    pub fn observe(&mut self, rec: &LogRecord) {
        self.matched_lines += 1;
        match rec.format {
            LogFormat::Json => self.json_count += 1,
            LogFormat::Logfmt => self.logfmt_count += 1,
            LogFormat::Plain => self.plain_count += 1,
        }

        let lvl_idx = match rec.level {
            Some(Level::Trace) => 0,
            Some(Level::Debug) => 1,
            Some(Level::Info) => 2,
            Some(Level::Warn) => 3,
            Some(Level::Error) => 4,
            Some(Level::Fatal) => 5,
            None => 6,
        };
        self.level_counts[lvl_idx] += 1;

        if matches!(rec.level, Some(Level::Error | Level::Fatal)) && !rec.message.is_empty() {
            *self.error_messages.entry(rec.message.clone()).or_insert(0) += 1;
        }

        if let Some(ref field) = self.group_by_field {
            if let Some(val) = rec.get_field_str(field) {
                *self.group_counts.entry(val).or_insert(0) += 1;
            }
        }

        if let Some(ref field) = self.metric_field {
            if let Some(num) = rec.get_field_f64(field) {
                if num.is_finite() {
                    self.metric_values.push(num);
                }
            }
        }
    }

    pub fn compute_metric(&mut self) -> Option<MetricSummary> {
        if self.metric_values.is_empty() {
            return None;
        }
        self.metric_values
            .sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let count = self.metric_values.len();
        let min = self.metric_values[0];
        let max = self.metric_values[count - 1];
        let sum: f64 = self.metric_values.iter().sum();
        let avg = sum / count as f64;
        Some(MetricSummary {
            count,
            min,
            avg,
            p50: percentile(&self.metric_values, 50.0),
            p95: percentile(&self.metric_values, 95.0),
            p99: percentile(&self.metric_values, 99.0),
            max,
        })
    }

    pub fn format_pretty(&mut self, top_n: usize, color: bool) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "Lines scanned: {}  |  Matched: {}  (json: {}, logfmt: {}, plain: {})\n\n",
            self.total_lines, self.matched_lines, self.json_count, self.logfmt_count, self.plain_count
        ));

        let labels = [
            ("TRACE", "\x1b[90m"),
            ("DEBUG", "\x1b[36m"),
            ("INFO ", "\x1b[32m"),
            ("WARN ", "\x1b[33m"),
            ("ERROR", "\x1b[31m"),
            ("FATAL", "\x1b[35;1m"),
            ("OTHER", "\x1b[37m"),
        ];

        let max_level = self.level_counts.iter().copied().max().unwrap_or(1).max(1);
        out.push_str("Log Levels:\n");
        for (idx, (label, ansi)) in labels.iter().enumerate() {
            let count = self.level_counts[idx];
            if count == 0 {
                continue;
            }
            let bar_len = ((count as f64 / max_level as f64) * 28.0).round() as usize;
            let bar = "#".repeat(bar_len.max(1));
            let pct = if self.matched_lines > 0 {
                (count as f64 / self.matched_lines as f64) * 100.0
            } else {
                0.0
            };
            if color {
                out.push_str(&format!(
                    "  {}{}\x1b[0m {:>7} ({:>5.1}%)  {}{}\x1b[0m\n",
                    ansi, label, count, pct, ansi, bar
                ));
            } else {
                out.push_str(&format!(
                    "  {} {:>7} ({:>5.1}%)  {}\n",
                    label, count, pct, bar
                ));
            }
        }

        if let Some(ref field) = self.metric_field.clone() {
            out.push('\n');
            if let Some(m) = self.compute_metric() {
                out.push_str(&format!("Metric '{}' (n={}):\n", field, m.count));
                out.push_str(&format!(
                    "  min={:.2}  avg={:.2}  p50={:.2}  p95={:.2}  p99={:.2}  max={:.2}\n",
                    m.min, m.avg, m.p50, m.p95, m.p99, m.max
                ));
            } else {
                out.push_str(&format!("Metric '{}': no numeric values found\n", field));
            }
        }

        if let Some(ref field) = self.group_by_field {
            out.push_str(&format!("\nTop {} by '{}':\n", top_n, field));
            for (val, count) in top_entries(&self.group_counts, top_n) {
                out.push_str(&format!("  {:>7}  {}\n", count, val));
            }
        }

        if !self.error_messages.is_empty() {
            out.push_str(&format!("\nTop {} Error Messages:\n", top_n));
            for (msg, count) in top_entries(&self.error_messages, top_n) {
                out.push_str(&format!("  {:>7}  {}\n", count, msg));
            }
        }

        out
    }

    pub fn format_json(&mut self, top_n: usize) -> String {
        let mut out = String::new();
        out.push_str("{\n");
        out.push_str(&format!("  \"total_lines\": {},\n", self.total_lines));
        out.push_str(&format!("  \"matched_lines\": {},\n", self.matched_lines));
        out.push_str(&format!(
            "  \"formats\": {{\"json\": {}, \"logfmt\": {}, \"plain\": {}}},\n",
            self.json_count, self.logfmt_count, self.plain_count
        ));
        out.push_str(&format!(
            "  \"levels\": {{\"trace\": {}, \"debug\": {}, \"info\": {}, \"warn\": {}, \"error\": {}, \"fatal\": {}, \"other\": {}}}",
            self.level_counts[0],
            self.level_counts[1],
            self.level_counts[2],
            self.level_counts[3],
            self.level_counts[4],
            self.level_counts[5],
            self.level_counts[6],
        ));

        if let Some(ref field) = self.metric_field.clone() {
            if let Some(m) = self.compute_metric() {
                out.push_str(&format!(
                    ",\n  \"metric\": {{\"field\": \"{}\", \"count\": {}, \"min\": {:.4}, \"avg\": {:.4}, \"p50\": {:.4}, \"p95\": {:.4}, \"p99\": {:.4}, \"max\": {:.4}}}",
                    escape_json(field),
                    m.count,
                    m.min,
                    m.avg,
                    m.p50,
                    m.p95,
                    m.p99,
                    m.max
                ));
            }
        }

        if let Some(ref field) = self.group_by_field {
            let items: Vec<String> = top_entries(&self.group_counts, top_n)
                .into_iter()
                .map(|(k, v)| format!("{{\"value\": \"{}\", \"count\": {}}}", escape_json(&k), v))
                .collect();
            out.push_str(&format!(
                ",\n  \"group_by\": {{\"field\": \"{}\", \"top\": [{}]}}",
                escape_json(field),
                items.join(", ")
            ));
        }

        let errs: Vec<String> = top_entries(&self.error_messages, top_n)
            .into_iter()
            .map(|(k, v)| format!("{{\"message\": \"{}\", \"count\": {}}}", escape_json(&k), v))
            .collect();
        out.push_str(&format!(",\n  \"top_errors\": [{}]\n}}\n", errs.join(", ")));
        out
    }
}

fn top_entries(map: &HashMap<String, usize>, limit: usize) -> Vec<(String, usize)> {
    let mut items: Vec<(String, usize)> = map.iter().map(|(k, &v)| (k.clone(), v)).collect();
    items.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    items.truncate(limit);
    items
}

pub fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    if sorted.len() == 1 {
        return sorted[0];
    }
    let rank = (p / 100.0) * (sorted.len() - 1) as f64;
    let lo = rank.floor() as usize;
    let hi = rank.ceil() as usize;
    let frac = rank - lo as f64;
    sorted[lo] * (1.0 - frac) + sorted[hi] * frac
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_percentiles_accurately() {
        let data = vec![10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0, 100.0];
        assert!((percentile(&data, 50.0) - 55.0).abs() < 1e-6);
        assert!((percentile(&data, 95.0) - 95.5).abs() < 1e-6);
        assert!((percentile(&data, 99.0) - 99.1).abs() < 1e-6);
    }
}
