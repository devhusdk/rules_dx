use super::OutputError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// The output mode.
pub enum OutputMode {
    /// The diff case.
    Diff,
    /// The json case.
    Json,
    /// The text case.
    Text {
        /// Whether the output is quiet.
        quiet: bool,
    },
}

impl OutputMode {
    #[must_use]
    /// Implements name.
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Text { quiet: _quiet } => "text",
            Self::Diff => "diff",
            Self::Json => "json",
        }
    }

    /// Implements parse.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn parse(text: &str, quiet: bool) -> Result<Self, OutputError> {
        Ok(OutputModeName::parse(text)?.resolve(quiet))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
/// The output mode name.
pub enum OutputModeName {
    /// The json case.
    Json,
    /// The text case.
    Text,
}

impl OutputModeName {
    /// Implements parse.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn parse(text: &str) -> Result<Self, OutputError> {
        use clap::ValueEnum as _;
        Self::from_str(text, false)
            .ok()
            .ok_or_else(|| OutputError::UnknownOutputMode {
                value: text.to_owned(),
            })
    }

    #[must_use]
    /// Implements resolve.
    #[inline]
    pub const fn resolve(self, quiet: bool) -> OutputMode {
        match self {
            Self::Text => OutputMode::Text { quiet },
            Self::Json => OutputMode::Json,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// The stdout owner.
pub enum StdoutOwner {
    /// The dx text case.
    DxText,
    /// The ndjson case.
    Ndjson,
    /// The patch case.
    Patch,
    /// The report case.
    Report,
}

#[must_use]
/// Implements stdout owner.
#[inline]
pub const fn stdout_owner(mode: &OutputMode, stdout_report: bool) -> StdoutOwner {
    if stdout_report {
        return StdoutOwner::Report;
    }
    match *mode {
        OutputMode::Text { quiet: _quiet } => StdoutOwner::DxText,
        OutputMode::Diff => StdoutOwner::Patch,
        OutputMode::Json => StdoutOwner::Ndjson,
    }
}

#[must_use]
/// Implements dx text visible.
#[inline]
pub const fn dx_text_visible(mode: &OutputMode) -> bool {
    matches!(*mode, OutputMode::Text { quiet: false })
}

/// Implements check output conflict.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub const fn check_output_conflict(
    mode: &OutputMode,
    stdout_reports: usize,
) -> Result<(), OutputError> {
    if stdout_reports > 1 {
        return Err(OutputError::SecondStdoutReport);
    }
    if stdout_reports == 1 && !matches!(*mode, OutputMode::Text { quiet: _quiet }) {
        return Err(OutputError::ConflictingStdoutReport { mode: mode.name() });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OutputError;

    #[test]
    fn modes_parse_and_name() {
        assert_eq!(
            OutputMode::parse("text", false).expect("text"),
            OutputMode::Text { quiet: false }
        );
        assert_eq!(
            OutputMode::parse("text", true).expect("quiet"),
            OutputMode::Text { quiet: true }
        );
        let _error1 = OutputMode::parse("diff", false).expect_err("expected an error");
        assert_eq!(
            OutputMode::parse("json", true).expect("json"),
            OutputMode::Json
        );
        let _error2 = OutputMode::parse("xml", false).expect_err("expected an error");
    }

    #[test]
    fn output_mode_names_are_clap_value_enum() {
        use clap::ValueEnum as _;
        assert_eq!(
            OutputModeName::parse("text").expect("text"),
            OutputModeName::Text
        );
        let _error3 = OutputModeName::parse("diff").expect_err("expected an error");
        assert_eq!(
            OutputModeName::parse("json").expect("json"),
            OutputModeName::Json
        );
        let _error4 = OutputModeName::parse("TEXT").expect_err("expected an error");
        let _error5 = OutputModeName::parse("xml").expect_err("expected an error");
        let mut values: Vec<String> = OutputModeName::value_variants()
            .iter()
            .map(|variant| {
                variant
                    .to_possible_value()
                    .expect("named")
                    .get_name()
                    .to_owned()
            })
            .collect();
        values.sort_unstable();
        assert_eq!(values, ["json", "text"]);
        assert_eq!(
            OutputModeName::Text.resolve(true),
            OutputMode::Text { quiet: true }
        );
        assert_eq!(OutputModeName::Json.resolve(false), OutputMode::Json);
    }

    #[test]
    fn stdout_ownership_per_mode() {
        let text = OutputMode::Text { quiet: false };
        assert_eq!(stdout_owner(&text, false), StdoutOwner::DxText);
        assert_eq!(stdout_owner(&text, true), StdoutOwner::Report);
        assert_eq!(stdout_owner(&OutputMode::Diff, false), StdoutOwner::Patch);
        assert_eq!(stdout_owner(&OutputMode::Json, false), StdoutOwner::Ndjson);
        assert_eq!(stdout_owner(&OutputMode::Json, true), StdoutOwner::Report);
    }

    #[test]
    fn quiet_suppresses_text_only() {
        assert!(dx_text_visible(&OutputMode::Text { quiet: false }));
        assert!(!dx_text_visible(&OutputMode::Text { quiet: true }));
        assert!(!dx_text_visible(&OutputMode::Diff));
        assert!(!dx_text_visible(&OutputMode::Json));
    }

    #[test]
    fn stdout_report_conflicts() {
        let text = OutputMode::Text { quiet: false };
        check_output_conflict(&text, 0).expect("none ok");
        check_output_conflict(&text, 1).expect("one text report ok");
        assert_eq!(
            check_output_conflict(&text, 2).expect_err("second stdout report"),
            OutputError::SecondStdoutReport
        );
        assert_eq!(
            check_output_conflict(&OutputMode::Diff, 1).expect_err("diff conflict"),
            OutputError::ConflictingStdoutReport { mode: "diff" }
        );
        assert_eq!(
            check_output_conflict(&OutputMode::Json, 1).expect_err("json conflict"),
            OutputError::ConflictingStdoutReport { mode: "json" }
        );
    }

    #[test]
    fn mode_names_cover_all_modes() {
        assert_eq!(OutputMode::Text { quiet: false }.name(), "text");
        assert_eq!(OutputMode::Diff.name(), "diff");
        assert_eq!(OutputMode::Json.name(), "json");
    }
}
