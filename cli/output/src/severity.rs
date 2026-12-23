use super::OutputError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Info,
    Warning,
}

impl Severity {
    #[must_use]
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }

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
pub enum Threshold {
    Error,
    Info,
    Warning,
}

impl Threshold {
    #[must_use]
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }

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
#[inline]
pub const fn meets_threshold(severity: Severity, threshold: Threshold) -> bool {
    severity.rank() >= threshold.rank()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_threshold_takes_its_own_level_and_every_worse_one() {
        for (threshold, met) in [
            ("info", ["info", "warning", "error"].as_slice()),
            ("warning", &["warning", "error"]),
            ("error", &["error"]),
        ] {
            let level = Threshold::parse(threshold).expect(threshold);
            assert_eq!(level.name(), threshold);
            for text in ["info", "warning", "error"] {
                let severity = Severity::parse(text).expect(text);
                assert_eq!(severity.name(), text);
                assert_eq!(
                    meets_threshold(severity, level),
                    met.contains(&text),
                    "{text} against {threshold}"
                );
            }
        }
    }

    #[test]
    fn an_unknown_level_is_an_error_that_names_it() {
        for text in ["never", "WARNING", ""] {
            assert_eq!(
                Threshold::parse(text),
                Err(OutputError::BadThreshold {
                    value: text.to_owned()
                })
            );
            assert_eq!(
                Severity::parse(text),
                Err(OutputError::BadSeverity {
                    value: text.to_owned()
                })
            );
        }
    }
}
