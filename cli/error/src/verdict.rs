use crate::{EXIT_FAILURE, EXIT_SUCCESS};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[must_use]
pub enum Verdict {
    Passed,
    Empty(&'static str),
    Unchecked,
    Failed,
}

impl Verdict {
    #[inline]
    pub const fn of(checked: usize, failed: bool, empty: Option<&'static str>) -> Self {
        match (failed, checked, empty) {
            (true, _, _) => Self::Failed,
            (false, 0, Some(reason)) => Self::Empty(reason),
            (false, 0, None) => Self::Unchecked,
            (false, _, _) => Self::Passed,
        }
    }

    #[inline]
    #[must_use]
    pub const fn exit_code(self) -> i32 {
        match self {
            Self::Passed | Self::Empty(_) => EXIT_SUCCESS,
            Self::Unchecked | Self::Failed => EXIT_FAILURE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_that_checked_nothing_passes_only_with_a_reason() {
        for (checked, failed, empty, verdict, exit) in [
            (1, false, None, Verdict::Passed, 0),
            (1, false, Some("skipped"), Verdict::Passed, 0),
            (0, false, Some("skipped"), Verdict::Empty("skipped"), 0),
            (0, false, None, Verdict::Unchecked, 1),
            (0, true, Some("skipped"), Verdict::Failed, 1),
            (1, true, None, Verdict::Failed, 1),
        ] {
            let got = Verdict::of(checked, failed, empty);
            assert_eq!((got, got.exit_code()), (verdict, exit));
        }
    }
}
