use crate::ToolSeverity;
pub use crate::severity_gen::TOOL_SEVERITIES;

#[derive(Debug, Clone, Copy)]
pub struct ToolSeverityMap {
    pub categories: &'static [(&'static str, ToolSeverity)],
    pub default: Option<ToolSeverity>,
    pub floor: Option<ToolSeverity>,
}

pub const DEFAULT_FLOOR: ToolSeverity = ToolSeverity::Warning;

fn rank(level: ToolSeverity) -> u8 {
    match level {
        ToolSeverity::Info => 0,
        ToolSeverity::Warning => 1,
        ToolSeverity::Error => 2,
    }
}

fn floored(parsed: ToolSeverity, floor: ToolSeverity) -> ToolSeverity {
    if rank(floor) > rank(parsed) {
        floor
    } else {
        parsed
    }
}

#[must_use]
pub fn resolve(
    table: &[(&str, ToolSeverityMap)],
    tool_id: &str,
    rule_id: &str,
    parsed: ToolSeverity,
) -> ToolSeverity {
    let Some(found) = table.iter().find(|pair| pair.0 == tool_id) else {
        return floored(parsed, DEFAULT_FLOOR);
    };
    let map = &found.1;
    map.categories
        .iter()
        .filter(|pair| rule_id.starts_with(pair.0))
        .max_by_key(|pair| pair.0.len())
        .map(|pair| pair.1)
        .or(map.default)
        .unwrap_or_else(|| floored(parsed, map.floor.unwrap_or(DEFAULT_FLOOR)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUFF: ToolSeverityMap = ToolSeverityMap {
        categories: &[
            ("E", ToolSeverity::Error),
            ("E5", ToolSeverity::Warning),
            ("D", ToolSeverity::Info),
        ],
        default: None,
        floor: None,
    };

    const FLOORED: ToolSeverityMap = ToolSeverityMap {
        categories: &[("hint", ToolSeverity::Info)],
        default: None,
        floor: Some(ToolSeverity::Warning),
    };

    #[test]
    fn a_tool_without_a_floor_raises_info_to_the_default_floor() {
        let unfloored = [("ruff", RUFF)];
        for (table, tool) in [
            (&[][..], "ruff"),
            (TOOL_SEVERITIES, "no-such-tool"),
            (&unfloored[..], "ruff"),
        ] {
            for (parsed, expected) in [
                (ToolSeverity::Info, DEFAULT_FLOOR),
                (ToolSeverity::Warning, ToolSeverity::Warning),
                (ToolSeverity::Error, ToolSeverity::Error),
            ] {
                assert_eq!(
                    resolve(table, tool, "F401", parsed),
                    expected,
                    "{tool} parsed {parsed:?}"
                );
            }
        }
    }

    #[test]
    fn an_info_floor_keeps_parsed_info() {
        let table = [(
            "t",
            ToolSeverityMap {
                categories: &[],
                default: None,
                floor: Some(ToolSeverity::Info),
            },
        )];
        assert_eq!(
            resolve(&table, "t", "r1", ToolSeverity::Info),
            ToolSeverity::Info
        );
    }

    #[test]
    fn example_mapping_sets_error() {
        let table = [("ruff", RUFF)];
        assert_eq!(
            resolve(&table, "ruff", "E101", ToolSeverity::Warning),
            ToolSeverity::Error
        );
    }

    #[test]
    fn longest_prefix_wins() {
        let table = [("ruff", RUFF)];
        assert_eq!(
            resolve(&table, "ruff", "E501", ToolSeverity::Error),
            ToolSeverity::Warning
        );
    }

    #[test]
    fn no_match_keeps_parser_severity_and_other_tools_are_untouched() {
        let table = [("ruff", RUFF)];
        assert_eq!(
            resolve(&table, "ruff", "F401", ToolSeverity::Error),
            ToolSeverity::Error
        );
        assert_eq!(
            resolve(&table, "flake8", "E101", ToolSeverity::Warning),
            ToolSeverity::Warning
        );
    }

    #[test]
    fn staticcheck_sa_is_an_error_and_style_a_warning() {
        let level = |rule| resolve(TOOL_SEVERITIES, "staticcheck", rule, ToolSeverity::Info);
        assert_eq!(level("SA4006"), ToolSeverity::Error);
        assert_eq!(level("S1000"), ToolSeverity::Warning);
        assert_eq!(level("ST1005"), ToolSeverity::Warning);
        assert_eq!(level("U1000"), ToolSeverity::Warning);
        assert_eq!(
            resolve(
                TOOL_SEVERITIES,
                "staticcheck",
                "QF1001",
                ToolSeverity::Error
            ),
            ToolSeverity::Info
        );
    }

    #[test]
    fn buildifier_lint_warnings_are_errors() {
        assert_eq!(
            resolve(
                TOOL_SEVERITIES,
                "buildifier",
                "unused-variable",
                ToolSeverity::Warning
            ),
            ToolSeverity::Error
        );
    }

    #[test]
    fn fortitude_correctness_obsolescent_and_portability_are_errors() {
        let level = |rule| resolve(TOOL_SEVERITIES, "fortitude", rule, ToolSeverity::Info);
        assert_eq!(level("C001"), ToolSeverity::Error);
        assert_eq!(level("OB011"), ToolSeverity::Error);
        assert_eq!(level("PORT021"), ToolSeverity::Error);
        assert_eq!(level("S061"), ToolSeverity::Warning);
        assert_eq!(level("MOD051"), ToolSeverity::Warning);
    }

    #[test]
    fn default_applies_when_no_prefix_matches() {
        let table = [(
            "t",
            ToolSeverityMap {
                categories: &[("a", ToolSeverity::Error)],
                default: Some(ToolSeverity::Info),
                floor: None,
            },
        )];
        assert_eq!(
            resolve(&table, "t", "b1", ToolSeverity::Error),
            ToolSeverity::Info
        );
        assert_eq!(
            resolve(&table, "t", "a1", ToolSeverity::Info),
            ToolSeverity::Error
        );
    }

    #[test]
    fn floor_raises_info_but_keeps_higher_levels() {
        let table = [("t", FLOORED)];
        assert_eq!(
            resolve(&table, "t", "r1", ToolSeverity::Info),
            ToolSeverity::Warning
        );
        assert_eq!(
            resolve(&table, "t", "r1", ToolSeverity::Error),
            ToolSeverity::Error
        );
    }

    #[test]
    fn mapped_category_wins_over_the_floor() {
        let table = [("t", FLOORED)];
        assert_eq!(
            resolve(&table, "t", "hint-x", ToolSeverity::Warning),
            ToolSeverity::Info
        );
    }
}
