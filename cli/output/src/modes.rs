use super::OutputError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputMode {
    Diff,
    Json,
    Text { quiet: bool },
}

impl OutputMode {
    #[must_use]
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Text { quiet: _quiet } => "text",
            Self::Diff => "diff",
            Self::Json => "json",
        }
    }

    #[inline]
    pub fn parse(text: &str, quiet: bool) -> Result<Self, OutputError> {
        Ok(OutputModeName::parse(text)?.resolve(quiet))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum OutputModeName {
    Json,
    Text,
}

impl OutputModeName {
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
    #[inline]
    pub const fn resolve(self, quiet: bool) -> OutputMode {
        match self {
            Self::Text => OutputMode::Text { quiet },
            Self::Json => OutputMode::Json,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StdoutOwner {
    DxText,
    Ndjson,
    Patch,
    Report,
}

#[must_use]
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
#[inline]
pub const fn dx_text_visible(mode: &OutputMode) -> bool {
    matches!(*mode, OutputMode::Text { quiet: false })
}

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

    #[test]
    fn the_output_value_is_text_or_json_and_only_text_can_be_quiet() {
        for (text, quiet, want) in [
            ("text", false, OutputMode::Text { quiet: false }),
            ("text", true, OutputMode::Text { quiet: true }),
            ("json", false, OutputMode::Json),
            ("json", true, OutputMode::Json),
        ] {
            let mode = OutputMode::parse(text, quiet);
            assert_eq!(mode, Ok(want), "{text} quiet {quiet}");
            assert_eq!(want.name(), text);
        }
        for text in ["diff", "TEXT", "xml", ""] {
            assert_eq!(
                OutputMode::parse(text, false),
                Err(OutputError::UnknownOutputMode {
                    value: text.to_owned()
                })
            );
        }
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
}
