use super::OutputError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// The severity.
pub enum Severity {
    /// The error case.
    Error,
    /// The info case.
    Info,
    /// The warning case.
    Warning,
}

impl Severity {
    #[must_use]
    /// Implements name.
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }

    /// Implements parse.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn parse(text: &str) -> Result<Self, OutputError> {
        match text {
            "info" => Ok(Self::Info),
            "warning" => Ok(Self::Warning),
            "error" => Ok(Self::Error),
            _ => Err(OutputError::BadSeverity {
                value: text.to_owned(),
            }),
        }
    }

    #[must_use]
    /// Implements rank.
    #[inline]
    pub const fn rank(self) -> u32 {
        match self {
            Self::Info => 0,
            Self::Warning => 1,
            Self::Error => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
/// The threshold.
pub enum Threshold {
    /// The error case.
    Error,
    /// The info case.
    Info,
    /// The warning case.
    Warning,
}

impl Threshold {
    #[must_use]
    /// Implements name.
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }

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
            .ok_or_else(|| OutputError::BadThreshold {
                value: text.to_owned(),
            })
    }

    #[must_use]
    /// Implements rank.
    #[inline]
    pub const fn rank(self) -> u32 {
        match self {
            Self::Info => 0,
            Self::Warning => 1,
            Self::Error => 2,
        }
    }
}

#[must_use]
/// Implements meets threshold.
#[inline]
pub const fn meets_threshold(severity: Severity, threshold: Threshold) -> bool {
    severity.rank() >= threshold.rank()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OutputError;

    #[test]
    fn threshold_comparison_matches_evaluator_order() {
        assert!(meets_threshold(Severity::Warning, Threshold::Warning));
        assert!(meets_threshold(Severity::Error, Threshold::Warning));
        assert!(!meets_threshold(Severity::Info, Threshold::Warning));
        assert!(meets_threshold(Severity::Info, Threshold::Info));
        assert!(!meets_threshold(Severity::Warning, Threshold::Error));
        assert_eq!(
            Threshold::parse("warning").expect("warning"),
            Threshold::Warning
        );
        let _error1 = Threshold::parse("never").expect_err("expected an error");
        assert_eq!(Severity::parse("error").expect("error"), Severity::Error);
    }

    #[test]
    fn threshold_names_are_clap_value_enum() {
        use clap::ValueEnum as _;
        assert_eq!(Threshold::parse("info").expect("info"), Threshold::Info);
        assert_eq!(Threshold::parse("error").expect("error"), Threshold::Error);
        let _error2 = Threshold::parse("WARNING").expect_err("expected an error");
        let mut values: Vec<String> = Threshold::value_variants()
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
        assert_eq!(values, ["error", "info", "warning"]);
    }

    #[test]
    fn severity_names_and_bad_parse() {
        assert_eq!(Severity::Info.name(), "info");
        assert_eq!(Severity::Warning.name(), "warning");
        assert_eq!(Severity::Error.name(), "error");
        assert_eq!(
            Severity::parse("bogus").expect_err("bad severity"),
            OutputError::BadSeverity {
                value: "bogus".to_owned()
            }
        );
    }

    #[test]
    fn threshold_names_cover_all_levels() {
        assert_eq!(Threshold::Info.name(), "info");
        assert_eq!(Threshold::Warning.name(), "warning");
        assert_eq!(Threshold::Error.name(), "error");
    }
}
