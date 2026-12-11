#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub column: u64,
    pub line: u64,
    pub message: String,
    pub rule: &'static str,
}

#[must_use]
pub fn syntax(rule: &'static str, line: usize, col: usize, detail: &str) -> Problem {
    Problem {
        column: col as u64 + 1,
        line: line.max(1) as u64,
        message: format!("not valid YAML or JSON: {detail}"),
        rule,
    }
}
