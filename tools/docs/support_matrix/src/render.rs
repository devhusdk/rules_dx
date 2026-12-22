use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;

use crate::host_glibc::{Need, Version, version};
use crate::{Facts, Row, RowPlatforms};

pub(crate) const SUITE_TESTS: [&str; 6] = [
    "build_test",
    "pass_test",
    "fail_test",
    "coverage_test",
    "cross_test",
    "lock_test",
];

fn table(header: &[&str], rows: &[Vec<String>]) -> String {
    let mut out = format!("| {} |\n", header.join(" | "));
    writeln!(out, "|{}", " --- |".repeat(header.len())).unwrap_or_default();
    for row in rows {
        writeln!(out, "| {} |", row.join(" | ")).unwrap_or_default();
    }
    out
}

fn rows_in<'input>(facts: &'input Facts, section: &str) -> Vec<&'input Row> {
    facts
        .rows
        .iter()
        .filter(|row| row.section == section)
        .collect()
}

fn suite_cell(facts: &Facts, row: &Row, test: &str) -> String {
    let entries: Vec<_> = facts
        .conformance
        .entries
        .iter()
        .filter(|err| err.lang == row.name && err.capability == test)
        .collect();
    if entries.is_empty() {
        return "pending".to_owned();
    }
    let ids = |status: &str| -> Vec<String> {
        entries
            .iter()
            .filter(|err| err.status == status)
            .map(|err| format!("`{}`", err.platform))
            .collect()
    };
    let mut parts = Vec::new();
    let run = ids("run");
    if run.len() == entries.len() {
        let every = entries.iter().any(|err| err.platform == "*")
            || facts
                .platforms
                .iter()
                .all(|path| entries.iter().any(|err| err.platform == path.id));
        return if every {
            "all".to_owned()
        } else {
            run.join(", ")
        };
    }
    if !run.is_empty() {
        parts.push(run.join(", "));
    }
    let mut reasons: Vec<&str> = entries
        .iter()
        .filter(|err| err.status == "n/a")
        .map(|err| err.reason.as_str())
        .collect();
    reasons.dedup();
    for reason in reasons {
        parts.push(format!("n/a: {reason}"));
    }
    let pending = ids("pending");
    if !pending.is_empty() {
        parts.push(
            if run.is_empty() && entries.iter().all(|err| err.status != "n/a") {
                "pending".to_owned()
            } else {
                format!("pending on {}", pending.join(", "))
            },
        );
    }
    parts.join("; ")
}

pub(crate) fn not_supported_on(
    facts: &Facts,
    platforms: &BTreeMap<String, RowPlatforms>,
    row: &Row,
) -> Vec<(String, Vec<String>)> {
    let tested = platforms.get(&row.name).cloned().unwrap_or_default();
    let declared = facts.platform_not_applicable.get(&row.name);
    platforms_by_reason(facts, |id| {
        match declared.and_then(|reasons| reasons.get(id)) {
            Some(reason) => Some(reason.clone()),
            None if row.section == "languages" || tested.build.iter().any(|on| on == id) => None,
            None => Some("not tested yet".to_owned()),
        }
    })
}

fn platforms_by_reason<F>(facts: &Facts, reason_on: F) -> Vec<(String, Vec<String>)>
where
    F: Fn(&str) -> Option<String>,
{
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for platform in &facts.platforms {
        let Some(reason) = reason_on(&platform.id) else {
            continue;
        };
        match groups.iter_mut().find(|group| group.0 == reason) {
            Some(group) => group.1.push(platform.id.clone()),
            None => groups.push((reason, vec![platform.id.clone()])),
        }
    }
    groups
}

fn unsupported_cell(
    facts: &Facts,
    platforms: &BTreeMap<String, RowPlatforms>,
    row: &Row,
) -> String {
    reasons_cell(not_supported_on(facts, platforms, row))
}

fn reasons_cell(groups: Vec<(String, Vec<String>)>) -> String {
    if groups.is_empty() {
        "none".to_owned()
    } else {
        groups
            .into_iter()
            .map(|(reason, ids)| {
                let ids: Vec<String> = ids.iter().map(|id| format!("`{id}`")).collect();
                format!("{}: {reason}", ids.join(", "))
            })
            .collect::<Vec<_>>()
            .join("; ")
    }
}

fn build_table(
    facts: &Facts,
    platforms: &BTreeMap<String, RowPlatforms>,
    section: &str,
    heading: &str,
) -> String {
    let rows: Vec<Vec<String>> = rows_in(facts, section)
        .into_iter()
        .map(|row| {
            let cell = unsupported_cell(facts, platforms, row);
            vec![row.title.clone(), cell]
        })
        .collect();
    table(&[heading, "Not supported on"], &rows)
}

fn language_table(facts: &Facts, platforms: &BTreeMap<String, RowPlatforms>) -> String {
    let rows: Vec<Vec<String>> = rows_in(facts, "languages")
        .into_iter()
        .map(|row| {
            let dependencies = facts.dependencies.get(&row.name).cloned();
            let macro_cell = |macros: &BTreeMap<String, String>| {
                macros
                    .get(&row.name)
                    .map_or_else(|| "n/a".to_owned(), |name| format!("`{name}`"))
            };
            vec![
                row.title.clone(),
                unsupported_cell(facts, platforms, row),
                dependencies.unwrap_or_else(|| "none".to_owned()),
                macro_cell(&facts.bench),
                macro_cell(&facts.fuzz),
            ]
            .into_iter()
            .chain(SUITE_TESTS.iter().map(|test| suite_cell(facts, row, test)))
            .collect()
        })
        .collect();
    let header: Vec<&str> = [
        "Language",
        "Not supported on",
        "Dependencies",
        "Bench",
        "Fuzz",
    ]
    .into_iter()
    .chain(SUITE_TESTS)
    .collect();
    table(&header, &rows)
}

fn limited_rules_section(facts: &Facts) -> String {
    if facts.limited_rules.is_empty() {
        return String::new();
    }
    let rows: Vec<Vec<String>> = facts
        .limited_rules
        .iter()
        .map(|(title, reasons)| {
            let groups = platforms_by_reason(facts, |id| reasons.get(id).cloned());
            vec![title.clone(), reasons_cell(groups)]
        })
        .collect();
    format!(
        "\n### Rules with fewer platforms\n\n\
         These rules and features run on fewer platforms than their language.\n\n{}",
        table(&["Rule or feature", "Not supported on"], &rows)
    )
}

fn target_platform_table(facts: &Facts) -> String {
    let rows: Vec<Vec<String>> = facts
        .target_platforms
        .iter()
        .map(|(name, owner)| {
            let declared = facts.platform_not_applicable.get(owner);
            let groups = platforms_by_reason(facts, |id| {
                declared.and_then(|reasons| reasons.get(id)).cloned()
            });
            let hosts = facts.platforms.iter().map(|host| {
                let blocked = groups.iter().any(|group| group.1.contains(&host.id));
                let cell = if blocked { "no" } else { "yes" };
                cell.to_owned()
            });
            let mut cells = vec![format!("`{name}`"), format!("`{owner}`")];
            cells.extend(hosts);
            cells.push(reasons_cell(groups));
            cells
        })
        .collect();
    let hosts: Vec<String> = facts
        .platforms
        .iter()
        .map(|host| format!("`{}`", host.id))
        .collect();
    let header: Vec<&str> = ["Target platform", "Family"]
        .into_iter()
        .chain(hosts.iter().map(String::as_str))
        .chain(["Why not"])
        .collect();
    table(&header, &rows)
}

fn compiler_table(facts: &Facts, platforms: &BTreeMap<String, RowPlatforms>) -> String {
    let rows: Vec<Vec<String>> = rows_in(facts, "compilers")
        .into_iter()
        .map(|row| {
            let field = |value: &str| match value {
                "" => "no".to_owned(),
                other => other.to_owned(),
            };
            vec![
                row.title.clone(),
                field(&row.identity.driver),
                field(&row.identity.coverage),
                unsupported_cell(facts, platforms, row),
                blocked_cell(facts, row),
            ]
        })
        .collect();
    table(
        &[
            "Compiler",
            "Driver",
            "Coverage",
            "Not supported on",
            "Blocked on",
        ],
        &rows,
    )
}

fn blocked_cell(facts: &Facts, row: &Row) -> String {
    let Some(blockers) = facts.compiler_blockers.get(&row.name) else {
        return "none".to_owned();
    };
    let cells: Vec<String> = blockers
        .iter()
        .map(|(platform, reason)| format!("`{platform}`: {reason}"))
        .collect();
    cells.join("; ")
}

fn tools(facts: &Facts, families: &[String], capability: &str) -> Vec<String> {
    let mut out: Vec<String> = families
        .iter()
        .filter_map(|family| facts.quality.get(family))
        .filter_map(|caps| caps.get(capability))
        .flatten()
        .cloned()
        .collect();
    out.sort();
    out.dedup();
    out
}

fn not_applicable(facts: &Facts, families: &[String], capability: &str) -> bool {
    let Some(declared) = facts.not_applicable.get(capability) else {
        return false;
    };
    !families.is_empty()
        && tools(facts, families, capability).is_empty()
        && families.iter().all(|family| declared.contains_key(family))
}

fn quality_cell(facts: &Facts, row: &Row, capability: &str) -> String {
    let found = tools(facts, &row.families, capability);
    if found.is_empty() {
        if not_applicable(facts, &row.families, capability) {
            return "n/a".to_owned();
        }
        return "no".to_owned();
    }
    found
        .iter()
        .map(|tool| {
            let unsupported = facts.support.iter().any(|reader| {
                reader.tool == *tool
                    && reader.capability == capability
                    && row.families.contains(&reader.family)
                    && reader.platforms.is_empty()
            });
            let mut cell = format!("`{tool}`");
            if unsupported {
                cell.push_str(" unsupported");
            }
            let declared = row.families.iter().find_map(|family| {
                let by_tool = facts
                    .tool_not_applicable
                    .get(family)
                    .and_then(|by_capability| by_capability.get(capability))?;
                by_tool.get(tool)
            });
            if let Some(note) = declared {
                cell.push_str(&not_on(facts, note));
            }
            cell
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[must_use]
#[inline]
pub fn shows_quality(row: &Row) -> bool {
    match row.section.as_str() {
        "targets" => !row.families.is_empty(),
        "compilers" => false,
        _ => true,
    }
}

fn not_on(facts: &Facts, declared: &BTreeMap<String, String>) -> String {
    let notes: Vec<String> = facts
        .platforms
        .iter()
        .filter_map(|path| {
            declared
                .get(&path.id)
                .map(|reason| format!("`{}`: {reason}", path.id))
        })
        .collect();
    if notes.is_empty() {
        String::new()
    } else {
        format!(" (not on {})", notes.join("; "))
    }
}

fn doc_cell(facts: &Facts, row: &Row) -> String {
    match row.doc.as_deref() {
        None => "n/a".to_owned(),
        Some("") => "no".to_owned(),
        Some(tool) => format!("`{tool}`{}", not_on(facts, &row.doc_not_applicable)),
    }
}

fn dead_code_cell(row: &Row) -> String {
    match row.dead_code.as_ref() {
        None => "n/a".to_owned(),
        Some(tools) if tools.is_empty() => "no".to_owned(),
        Some(tools) => tools
            .iter()
            .map(|tool| {
                if tool == "none" {
                    tool.clone()
                } else {
                    format!("`{tool}`")
                }
            })
            .collect::<Vec<_>>()
            .join(", "),
    }
}

fn quality_table(facts: &Facts) -> String {
    let rows: Vec<Vec<String>> = facts
        .sections
        .iter()
        .flat_map(|section| rows_in(facts, section))
        .filter(|row| shows_quality(row))
        .map(|row| {
            vec![
                row.title.clone(),
                quality_cell(facts, row, "lint"),
                quality_cell(facts, row, "format"),
                quality_cell(facts, row, "typecheck"),
                doc_cell(facts, row),
                dead_code_cell(row),
            ]
        })
        .collect();
    table(
        &[
            "Name",
            "Lint",
            "Format",
            "Typecheck",
            "API docs",
            "Dead code",
        ],
        &rows,
    )
}

#[must_use]
#[inline]
pub fn render(facts: &Facts, platforms: &BTreeMap<String, RowPlatforms>, needs: &[Need]) -> String {
    let ids: Vec<String> = facts
        .platforms
        .iter()
        .map(|platform| format!("`{}`", platform.id))
        .collect();
    let mut out = String::new();
    out.push_str("# Support matrix\n\n");
    out.push_str(
        "This page shows you which platforms each language, target, and C/C++ compiler works on, \
         and which tools `dx lint`, `dx format`, and `dx typecheck` run for it.\n\n",
    );
    writeln!(
        out,
        "rules_dx supports these platforms: {}.{}\n",
        ids.join(", "),
        unsupported_hosts(facts)
    )
    .unwrap_or_default();
    out.push_str(&host_glibc(facts, needs));
    out.push_str("## How to read the tables\n\n");
    out.push_str(
        "- `none` in \"Not supported on\" means the row works on every platform above.\n\
         - `all` in a test column means the test runs on every platform above.\n\
         - `pending` means the test is planned but does not run yet.\n\
         - `n/a` means the column does not apply to that row; a reason follows when there is one.\n\n",
    );
    out.push_str("## Languages\n\n");
    out.push_str(
        "The `build_test` through `lock_test` columns are conformance tests: shared tests every language runs. \
         Each cell names the platforms the test runs on. \
         Bench and Fuzz name the rule you use for benchmarks and fuzz tests.\n\n",
    );
    out.push_str(&language_table(facts, platforms));
    out.push_str(&limited_rules_section(facts));
    out.push_str("\n## Targets\n\n");
    out.push_str(&build_table(facts, platforms, "targets", "Target"));
    out.push_str("\n## Target platforms\n\n");
    out.push_str(
        "Besides the platforms above, `platforms` on a rule and `dx build --platform` take these names. \
         \"Family\" names the rules_dx package that builds for it. \
         The columns after it say on which platforms you can run that build.\n\n",
    );
    out.push_str(&target_platform_table(facts));
    out.push_str("\n## Compilers\n\n");
    out.push_str(
        "Pick a compiler with `--@rules_dx//cc:compiler=<value>`, for example `--@rules_dx//cc:compiler=gcc`. \
         \"Blocked on\" names a platform the compiler is meant to support but is not yet proven on, with the reason.\n\n",
    );
    writeln!(
        out,
        "Linux programs you build with LLVM or GCC run on glibc {} or newer.\n",
        facts.glibc_floor
    )
    .unwrap_or_default();
    out.push_str(&compiler_table(facts, platforms));
    out.push_str("\n## Quality\n\n");
    out.push_str(
        "Each cell names the tool `dx lint`, `dx format`, or `dx typecheck` runs for that row, and the tool that builds its API docs. \
         A tool runs on every platform its row supports unless a note says otherwise. \
         \"Dead code\" names the tool and rule that report unused code, `no` when none runs yet, or `none` when the language has no such tool.\n\n",
    );
    out.push_str(&quality_table(facts));
    out.push_str(&not_applicable_section(facts));
    out.push_str(&api_compat_section(facts));
    out
}

fn unsupported_hosts(facts: &Facts) -> String {
    let mut out = String::new();
    for (host, reason) in &facts.unsupported_hosts {
        write!(out, " No language supports `{host}` (reason: {reason}).").unwrap_or_default();
    }
    out
}

fn newest_needs(needs: &[Need]) -> BTreeMap<(&str, &str), Version> {
    let mut newest = BTreeMap::new();
    for need in needs {
        let found: &mut Version = newest
            .entry((need.tool.as_str(), need.platform.as_str()))
            .or_default();
        *found = version(&need.glibc).max(core::mem::take(found));
    }
    newest
}

fn host_glibc(facts: &Facts, needs: &[Need]) -> String {
    let newest = newest_needs(needs);
    let floor = version(&facts.glibc_floor);
    let above: BTreeSet<&Version> = newest.values().filter(|glibc| **glibc > floor).collect();
    let title = |tool: &str| {
        facts
            .rows
            .iter()
            .find(|row| row.name == tool)
            .map_or_else(|| format!("`{tool}`"), |row| row.title.clone())
    };
    let linux: Vec<&str> = facts
        .platforms
        .iter()
        .filter(|platform| platform.os == "linux")
        .map(|platform| platform.id.as_str())
        .collect();
    let rows: Vec<Vec<String>> = above
        .into_iter()
        .rev()
        .map(|glibc| {
            let parts: Vec<String> = glibc.iter().map(u32::to_string).collect();
            let cells = linux.iter().map(|platform| {
                let tools: BTreeSet<String> = newest
                    .iter()
                    .filter(|((_, on), needed)| on == platform && *needed == glibc)
                    .map(|((tool, _), _)| title(tool))
                    .collect();
                if tools.is_empty() {
                    "none".to_owned()
                } else {
                    tools.into_iter().collect::<Vec<_>>().join(", ")
                }
            });
            core::iter::once(parts.join(".")).chain(cells).collect()
        })
        .collect();
    let ids: Vec<String> = linux.iter().map(|id| format!("`{id}`")).collect();
    let header: Vec<&str> = core::iter::once("glibc")
        .chain(ids.iter().map(String::as_str))
        .collect();
    format!(
        "On Linux, `dx` runs on glibc {} or newer. These tools need a newer one:\n\n{}\n",
        facts.glibc_floor,
        table(&header, &rows)
    )
}

fn api_compat_section(facts: &Facts) -> String {
    if facts.api_compat_tools.is_empty() {
        return String::new();
    }
    let rows: Vec<Vec<String>> = facts
        .api_compat_tools
        .iter()
        .map(|(rule, tool)| {
            let cell = if tool == "not available" {
                tool.clone()
            } else {
                format!("`{tool}`")
            };
            vec![format!("`{rule}`"), cell]
        })
        .collect();
    format!(
        "\n## API compatibility check\n\n\
         The tool each publishing rule runs for `api_compat`, or `not available` when no maintained free tool exists.\n\n{}",
        table(&["Rule", "Tool"], &rows)
    )
}

fn not_applicable_section(facts: &Facts) -> String {
    let mut out = String::new();
    for (capability, families) in &facts.not_applicable {
        if families.is_empty() {
            continue;
        }
        if out.is_empty() {
            out.push_str("\n### Not applicable\n\n");
        } else {
            out.push('\n');
        }
        writeln!(out, "Not applicable for `{capability}`:\n").unwrap_or_default();
        for (family, reason) in families {
            writeln!(out, "- `{family}`: {reason}").unwrap_or_default();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PlatformFact, SupportMatrixError, check_lang_platforms, parse_facts};

    const FACTS: &str = r#"{
      "platforms": [
        {"id": "linux_x86_64", "os": "linux", "cpu": "x86_64"},
        {"id": "macos_arm64", "os": "macos", "cpu": "arm64"}
      ],
      "sections": ["languages", "targets", "compilers", "formats"],
      "bench": {"go": "go_bench"},
      "glibc_floor": "2.17",
      "limited_rules": {"Go fuzzing": {"macos_arm64": "no fuzz driver"}},
      "conformance": {
        "platforms": {"go": ["linux_x86_64"]},
        "entries": [
          {"lang": "go", "capability": "build_test", "platform": "linux_x86_64", "status": "run", "reason": ""},
          {"lang": "go", "capability": "pass_test", "platform": "linux_x86_64", "status": "pending", "reason": "pending"},
          {"lang": "go", "capability": "lock_test", "platform": "linux_x86_64", "status": "n/a", "reason": "no lockfile"}
        ]
      },
      "rows": [
        {"name": "go", "title": "Go", "section": "languages", "families": ["go"],
         "dead_code": [], "doc": "godoc", "doc_not_applicable": {"macos_arm64": "no godoc build"},
         "workflows": []},
        {"name": "cc_llvm", "title": "LLVM", "section": "compilers", "families": [],
         "identity": {"driver": "gnu", "coverage": ""},
         "workflows": []},
        {"name": "yaml", "title": "YAML", "section": "formats", "families": ["yaml"],
         "workflows": []}
      ],
      "quality": {"go": {"lint": ["govet"], "format": ["gofumpt"], "typecheck": []},
                  "yaml": {"lint": ["yamllint"], "format": [], "typecheck": []}},
      "support": [{"family": "yaml", "capability": "lint", "tool": "yamllint", "platforms": ["linux_x86_64"]}],
      "tool_not_applicable": {"yaml": {"lint": {"yamllint": {"macos_arm64": "no build"}}}},
      "not_applicable": {"typecheck": {"yaml": "data format"}},
      "platform_not_applicable": {"go": {"macos_arm64": "no toolchain"}},
      "target_platforms": {"ios_arm64": "go", "web_wasm32": "core"},
      "unsupported_hosts": {"macos_x86_64": "unknown"},
      "not_languages": []
    }"#;

    #[test]
    fn separates_not_applicable_capability_blocks() {
        let mut facts = parse_facts(FACTS).expect("facts");
        let _unused1 = facts
            .not_applicable
            .entry("format".to_owned())
            .or_default()
            .insert("yaml".to_owned(), "data".to_owned());
        let out = not_applicable_section(&facts);
        assert!(
            out.contains("- `yaml`: data\n\nNot applicable for `typecheck`:"),
            "{out}"
        );
    }

    #[test]
    fn renders_stable_ascii_tables() {
        let facts = parse_facts(FACTS).expect("facts");
        let platforms = BTreeMap::from([(
            "go".to_owned(),
            RowPlatforms {
                build: vec!["linux_x86_64".to_owned()],
                consumer: Vec::new(),
            },
        )]);
        let page = render(&facts, &platforms, &[]);
        assert_eq!(page, render(&facts, &platforms, &[]));
        assert!(page.is_ascii());
        assert!(
            page.contains("| Go | `macos_arm64`: no toolchain | none | `go_bench` | n/a | `linux_x86_64` | pending | pending | pending | pending | n/a: no lockfile |\n"),
            "{page}"
        );
        assert!(
            page.contains("| Go | `govet` | `gofumpt` | no | `godoc` (not on `macos_arm64`: no godoc build) | no |\n"),
            "{page}"
        );
        assert!(
            page.contains(
                "| YAML | `yamllint` (not on `macos_arm64`: no build) | no | n/a | n/a | n/a |\n"
            ),
            "{page}"
        );
        assert!(
            page.contains("| Go fuzzing | `macos_arm64`: no fuzz driver |\n"),
            "{page}"
        );
        assert!(page.contains("`macos_x86_64` (reason: unknown)"), "{page}");
        assert!(page.contains("glibc 2.17 or newer"), "{page}");
        assert!(
            page.contains(
                "| `ios_arm64` | `go` | yes | no | `macos_arm64`: no toolchain |\n| `web_wasm32` | `core` | yes | yes | none |\n"
            ),
            "{page}"
        );
        assert!(!page.to_lowercase().contains("experimental"));
    }

    #[test]
    fn a_language_gap_without_a_reason_fails() {
        let mut facts = parse_facts(FACTS).expect("facts");
        let platforms = BTreeMap::new();
        check_lang_platforms(&facts, &platforms).expect("every gap has a reason");
        facts.platform_not_applicable.clear();
        let error = check_lang_platforms(&facts, &platforms).expect_err("a gap without a reason");
        assert!(
            matches!(&error, SupportMatrixError::LangPlatforms { row, .. } if row == "go"),
            "{error}"
        );
    }

    #[test]
    fn groups_the_tools_above_the_glibc_floor() {
        let mut facts = parse_facts(FACTS).expect("facts");
        facts.platforms.insert(
            0,
            PlatformFact {
                constraints: Vec::new(),
                cpu: "arm64".to_owned(),
                id: "linux_arm64".to_owned(),
                os: "linux".to_owned(),
            },
        );
        let needs = [
            ("go", "linux_arm64", "2.9"),
            ("go", "linux_arm64", "2.39"),
            ("go", "linux_x86_64", "2.35"),
            ("biome", "linux_arm64", "2.39"),
            ("gh", "linux_x86_64", "2.17"),
        ]
        .map(|(tool, platform, glibc)| Need {
            glibc: glibc.to_owned(),
            platform: platform.to_owned(),
            tool: tool.to_owned(),
        });
        assert_eq!(
            host_glibc(&facts, &needs),
            "On Linux, `dx` runs on glibc 2.17 or newer. These tools need a newer one:\n\n\
             | glibc | `linux_arm64` | `linux_x86_64` |\n\
             | --- | --- | --- |\n\
             | 2.39 | Go, `biome` | none |\n\
             | 2.35 | none | Go |\n\n"
        );
    }

    #[test]
    fn lists_the_api_compat_tool_per_rule() {
        let mut facts = parse_facts(FACTS).expect("facts");
        assert_eq!(api_compat_section(&facts), "");
        facts.api_compat_tools = BTreeMap::from([
            ("hex_deploy".to_owned(), "not available".to_owned()),
            (
                "nuget_deploy".to_owned(),
                "Microsoft.DotNet.ApiCompat".to_owned(),
            ),
        ]);
        let out = api_compat_section(&facts);
        assert!(
            out.contains("| `hex_deploy` | not available |\n| `nuget_deploy` | `Microsoft.DotNet.ApiCompat` |\n"),
            "{out}"
        );
    }

    #[test]
    fn lists_compilers_outside_quality() {
        let mut facts = parse_facts(FACTS).expect("facts");
        assert_eq!(blocked_cell(&facts, &facts.rows[1]), "none");
        let _unused2 = facts.compiler_blockers.insert(
            "cc_llvm".to_owned(),
            BTreeMap::from([("macos_arm64".to_owned(), "needs a runner".to_owned())]),
        );
        let page = render(&facts, &BTreeMap::new(), &[]);
        let (head, quality) = page.split_once("## Quality").expect("quality");
        assert!(head.contains("## Compilers\n"), "{page}");
        assert!(
            head.contains("| Compiler | Driver | Coverage | Not supported on | Blocked on |"),
            "{page}"
        );
        assert!(head.contains("| LLVM | gnu | no |"), "{page}");
        assert!(
            head.contains(" | `macos_arm64`: needs a runner |\n"),
            "{page}"
        );
        assert!(!quality.contains("LLVM"), "{page}");
    }
}
