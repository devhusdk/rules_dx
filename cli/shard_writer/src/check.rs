use dx_path::PathProblem;

#[must_use]
#[inline]
pub fn has_blank_or_control(value: &str) -> bool {
    value
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control())
}

#[must_use]
#[inline]
pub fn is_producer_label(producer: &str) -> bool {
    ["//", "@"].iter().any(|prefix| {
        producer
            .strip_prefix(prefix)
            .is_some_and(|rest| !rest.is_empty())
    }) && !has_blank_or_control(producer)
}

#[must_use]
#[inline]
pub fn path_problem(path: &str) -> Option<&'static str> {
    match dx_path::classify(path)? {
        PathProblem::Empty => Some("must be a non-empty workspace-relative path"),
        PathProblem::Absolute => Some("must not be absolute"),
        PathProblem::Backslash => Some("must not contain '\\'"),
        PathProblem::Dot | PathProblem::DotDot => Some("must not contain '.' or '..' segments"),
        PathProblem::ControlCharacter => Some("must not contain a control character"),
        PathProblem::EmptyComponent => None,
    }
}

#[must_use]
#[inline]
pub fn exec_path_problem(path: &str, shard_suffix: &str) -> Option<&'static str> {
    if path.is_empty() {
        None
    } else if path.to_lowercase().ends_with(shard_suffix) {
        Some("must not use the reserved shard suffix")
    } else {
        path_problem(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_producer_is_a_label_without_blanks_or_control_characters() {
        for producer in ["//gen:alpha", "@repo//gen:alpha", "@@repo+//:alpha"] {
            assert!(is_producer_label(producer), "{producer:?}");
        }
        for producer in [
            "",
            "gen:alpha",
            "//",
            "@",
            "//gen:al pha",
            "//gen:alpha\n",
            "//gen:alpha\r\n",
            "@\u{0}x",
        ] {
            assert!(!is_producer_label(producer), "{producer:?}");
        }
    }

    #[test]
    fn an_exec_path_may_be_empty_but_not_a_shard_in_any_case() {
        for path in ["", "out/a.rs", "a//b", "x.pb"] {
            assert_eq!(exec_path_problem(path, ".dxfake.pb"), None, "{path:?}");
        }
        for path in ["a.dxfake.pb", "a.DXFAKE.PB", "out/b.DxFake.Pb"] {
            assert_eq!(
                exec_path_problem(path, ".dxfake.pb"),
                Some("must not use the reserved shard suffix"),
                "{path:?}"
            );
        }
        assert_eq!(
            exec_path_problem("/out/a.rs", ".dxfake.pb"),
            Some("must not be absolute")
        );
    }
}
