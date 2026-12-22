use dx_adopt::StatusCheck;
use dx_exec_reports::skipped_targets::unsupported_on;
use dx_output::FamilyToolsEvent;
use dx_unsupported::{LANGUAGES, LIMITS, Subject, TOOLS, Tool};

fn unsupported(name: String, detail: String, platforms: &[&str]) -> StatusCheck {
    StatusCheck {
        detail,
        hint: format!("run it on {}", platforms.join(", ")),
        name,
        status: "ok".to_owned(),
    }
}

fn is_selected(tool: &Tool, selected: &[FamilyToolsEvent]) -> bool {
    selected.iter().any(|entry| {
        entry.family == tool.family && entry.tools.iter().any(|name| name == tool.name)
    })
}

fn subjects() -> impl Iterator<Item = &'static Subject> {
    let limits = LIMITS.iter().filter(|limit| !limit.platforms.is_empty());
    LANGUAGES.iter().chain(limits)
}

pub(crate) fn unsupported_checks(host: &str, selected: &[FamilyToolsEvent]) -> Vec<StatusCheck> {
    let rules = subjects().filter_map(|subject| {
        Some(unsupported(
            format!("unsupported.{}", subject.name),
            unsupported_on(subject.title, subject.reasons, host)?,
            subject.platforms,
        ))
    });
    let tools = TOOLS
        .iter()
        .filter(|tool| is_selected(tool, selected))
        .filter_map(|tool| {
            Some(unsupported(
                format!("unsupported.{}.{}", tool.family, tool.name),
                unsupported_on(tool.name, tool.reasons, host)?,
                tool.platforms,
            ))
        });
    rules.chain(tools).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_named<'found>(
        checks: &'found [StatusCheck],
        name: &str,
    ) -> Option<&'found StatusCheck> {
        checks.iter().find(|check| check.name == name)
    }

    #[test]
    fn every_language_and_rule_gap_says_why_only_on_its_host() {
        for subject in subjects() {
            let name = format!("unsupported.{}", subject.name);
            for &(host, reason) in subject.reasons {
                let checks = unsupported_checks(host, &[]);
                let found = check_named(&checks, &name).expect("gap");
                assert_eq!(found.status, "ok");
                assert!(found.detail.contains(host), "{}", found.detail);
                assert!(found.detail.ends_with(reason), "{}", found.detail);
                for platform in subject.platforms {
                    assert!(found.hint.contains(platform), "{}", found.hint);
                }
            }
            for host in subject.platforms {
                assert_eq!(check_named(&unsupported_checks(host, &[]), &name), None);
            }
        }
    }

    #[test]
    fn a_limit_that_is_not_about_the_host_is_not_listed() {
        for limit in LIMITS.iter().filter(|limit| limit.platforms.is_empty()) {
            let name = format!("unsupported.{}", limit.name);
            for &(host, _) in limit.reasons {
                assert_eq!(check_named(&unsupported_checks(host, &[]), &name), None);
            }
        }
    }

    #[test]
    fn a_tool_gap_shows_only_when_its_family_selects_the_tool() {
        for tool in TOOLS {
            let name = format!("unsupported.{}.{}", tool.family, tool.name);
            let selected = |family: &str| {
                [FamilyToolsEvent {
                    family: family.to_owned(),
                    capability: tool.capability.to_owned(),
                    tools: vec![tool.name.to_owned()],
                }]
            };
            for &(host, reason) in tool.reasons {
                let checks = unsupported_checks(host, &selected(tool.family));
                let found = check_named(&checks, &name).expect("gap");
                assert!(found.detail.ends_with(reason), "{}", found.detail);
                assert_eq!(
                    check_named(&unsupported_checks(host, &selected("other")), &name),
                    None
                );
            }
        }
    }

    #[test]
    fn dx_toml_can_select_every_tool_with_a_gap() {
        for tool in TOOLS {
            let text = format!(
                "[families.{}]\n{} = [\"{}\"]\n",
                tool.family, tool.capability, tool.name
            );
            let config = dx_config::config::parse(&text).expect("config");
            let selection = dx_config::effective(Some(&config)).expect("selection");
            let family = selection.families.get(tool.family).expect("family");
            let selected = match tool.capability {
                "lint" => &family.lint,
                "format" => &family.format,
                "typecheck" => &family.typecheck,
                _ => &family.audit,
            };
            assert_eq!(*selected, [tool.name]);
        }
    }
}
