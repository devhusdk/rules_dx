#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub column: u64,
    pub line: u64,
    pub message: String,
    pub rule: &'static str,
}

impl Problem {
    #[must_use]
    pub const fn on_file(rule: &'static str, message: String) -> Self {
        Self {
            column: 0,
            line: 0,
            message,
            rule,
        }
    }

    #[must_use]
    pub fn shown_in(&self, file: &str) -> String {
        if self.line == 0 {
            file.to_owned()
        } else {
            format!("{file}:{}:{}", self.line, self.column)
        }
    }
}

#[must_use]
pub fn syntax(rule: &'static str, line: usize, col: usize, detail: &str) -> Problem {
    Problem {
        column: col as u64 + 1,
        line: line as u64,
        message: format!("not valid YAML or JSON: {detail}"),
        rule,
    }
}
