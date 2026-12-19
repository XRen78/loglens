use crate::parser::{Level, LogRecord};

#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Eq,
    Ne,
    Gt,
    Ge,
    Lt,
    Le,
    Contains,
    NotContains,
}

#[derive(Debug, Clone)]
pub struct Predicate {
    pub field: String,
    pub op: Op,
    pub value: String,
    pub num_value: Option<f64>,
}

impl Predicate {
    pub fn parse(expr: &str) -> Result<Self, String> {
        let operators = [
            (">=", Op::Ge),
            ("<=", Op::Le),
            ("!=", Op::Ne),
            ("!~", Op::NotContains),
            (">", Op::Gt),
            ("<", Op::Lt),
            ("~", Op::Contains),
            ("=", Op::Eq),
        ];

        for (sym, op) in operators {
            if let Some((lhs, rhs)) = expr.split_once(sym) {
                let field = lhs.trim();
                let value = rhs.trim().trim_matches('"').trim_matches('\'');
                if field.is_empty() {
                    return Err(format!("Empty field name in predicate '{}'", expr));
                }
                return Ok(Predicate {
                    field: field.to_string(),
                    op,
                    value: value.to_string(),
                    num_value: value.parse::<f64>().ok(),
                });
            }
        }
        Err(format!(
            "Invalid --where predicate '{}'. Expected format: field=value, field>=100, field~text",
            expr
        ))
    }

    pub fn matches(&self, rec: &LogRecord) -> bool {
        let Some(actual_str) = rec.get_field_str(&self.field) else {
            return matches!(self.op, Op::Ne | Op::NotContains);
        };

        let actual_num = rec
            .get_field_f64(&self.field)
            .or_else(|| actual_str.parse::<f64>().ok());

        match self.op {
            Op::Eq => {
                if let (Some(a), Some(b)) = (actual_num, self.num_value) {
                    (a - b).abs() < f64::EPSILON
                } else {
                    actual_str.eq_ignore_ascii_case(&self.value)
                }
            }
            Op::Ne => {
                if let (Some(a), Some(b)) = (actual_num, self.num_value) {
                    (a - b).abs() >= f64::EPSILON
                } else {
                    !actual_str.eq_ignore_ascii_case(&self.value)
                }
            }
            Op::Gt => match (actual_num, self.num_value) {
                (Some(a), Some(b)) => a > b,
                _ => actual_str > self.value,
            },
            Op::Ge => match (actual_num, self.num_value) {
                (Some(a), Some(b)) => a >= b,
                _ => actual_str >= self.value,
            },
            Op::Lt => match (actual_num, self.num_value) {
                (Some(a), Some(b)) => a < b,
                _ => actual_str < self.value,
            },
            Op::Le => match (actual_num, self.num_value) {
                (Some(a), Some(b)) => a <= b,
                _ => actual_str <= self.value,
            },
            Op::Contains => actual_str
                .to_ascii_lowercase()
                .contains(&self.value.to_ascii_lowercase()),
            Op::NotContains => !actual_str
                .to_ascii_lowercase()
                .contains(&self.value.to_ascii_lowercase()),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct QueryFilter {
    pub min_level: Option<Level>,
    pub exact_level: Option<Level>,
    pub predicates: Vec<Predicate>,
    pub contains: Option<String>,
    pub since: Option<String>,
    pub until: Option<String>,
}

impl QueryFilter {
    pub fn matches(&self, rec: &LogRecord) -> bool {
        if let Some(exact) = self.exact_level {
            if rec.level != Some(exact) {
                return false;
            }
        }
        if let Some(min) = self.min_level {
            match rec.level {
                Some(l) if l >= min => {}
                _ => return false,
            }
        }
        if let Some(ref since) = self.since {
            match rec.timestamp {
                Some(ref ts) if ts.as_str() >= since.as_str() => {}
                _ => return false,
            }
        }
        if let Some(ref until) = self.until {
            match rec.timestamp {
                Some(ref ts) if ts.as_str() <= until.as_str() => {}
                _ => return false,
            }
        }
        if let Some(ref needle) = self.contains {
            if !rec
                .raw
                .to_ascii_lowercase()
                .contains(&needle.to_ascii_lowercase())
            {
                return false;
            }
        }
        self.predicates.iter().all(|p| p.matches(rec))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_line;

    #[test]
    fn evaluates_numeric_and_string_predicates() {
        let rec = parse_line(
            r#"{"level":"error","service":"payments","http":{"status":503,"latency_ms":420.5},"msg":"gateway timeout"}"#,
            1,
        );
        let mut filter = QueryFilter {
            min_level: Some(Level::Warn),
            ..Default::default()
        };
        filter.predicates.push(Predicate::parse("http.status>=500").unwrap());
        filter.predicates.push(Predicate::parse("service=payments").unwrap());
        filter.predicates.push(Predicate::parse("msg~timeout").unwrap());
        assert!(filter.matches(&rec));

        filter.predicates.push(Predicate::parse("http.latency_ms>1000").unwrap());
        assert!(!filter.matches(&rec));
    }
}
