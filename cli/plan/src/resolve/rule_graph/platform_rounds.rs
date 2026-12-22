use super::records::parse_platform_lists;
use crate::resolve::query::{query_file_option, write_query_file};
use crate::resolve::{QueryRunner, ResolveError, ResolvedScope, exclude};
use alloc::collections::{BTreeMap, BTreeSet};
use dx_platform_names::{OS_PLATFORMS, PLATFORM_OS};
use dx_process::{Scope, SettinglessVerb};
use std::path::Path;

const LABEL: &str = "platforms of the targets";

const FLAGS: [&str; 5] = [
    "--output=streamed_jsonproto",
    "--proto:output_rule_attrs=platforms",
    "--noproto:default_values",
    "--noproto:locations",
    "--noproto:instantiation_stack",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformRound {
    pub platform: String,
    pub resolved: ResolvedScope,
}

#[inline]
pub fn platform_rounds(
    resolved: &ResolvedScope,
    host: Option<&str>,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Vec<PlatformRound>, ResolveError> {
    let file = write_query_file(&listing_query(resolved), LABEL)?;
    let mut argv = dx_process::settingless_argv(SettinglessVerb::Query, startup_options);
    argv.extend(FLAGS.map(str::to_owned));
    argv.push(query_file_option(&file));
    let result = ResolveError::run(runner, &argv, workspace, LABEL)?;
    let mut rounds: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (target, listed) in parse_platform_lists(&result.stdout, LABEL)? {
        for platform in unbuilt(&listed, host) {
            let _fresh = rounds
                .entry(platform.to_owned())
                .or_default()
                .insert(target.clone());
        }
    }
    Ok(rounds
        .into_iter()
        .map(|(platform, listing)| {
            let targets: Vec<String> = listing.into_iter().collect();
            PlatformRound {
                platform,
                resolved: ResolvedScope {
                    scope: Scope::Count(targets.len()),
                    targets,
                    excluded: Vec::new(),
                    kept: Vec::new(),
                },
            }
        })
        .collect())
}

fn listing_query(resolved: &ResolvedScope) -> String {
    let (wildcards, named) = exclude::query_wildcards_and_named(resolved);
    let selected: Vec<String> = wildcards
        .map(|set| format!("(let s = {set} in $s except attr(tags, \"[\\[ ]manual[,\\]]\", $s))"))
        .into_iter()
        .chain(named)
        .collect();
    format!(
        "let t = {} in attr(platforms_move_to, \"//\", $t + labels(actual, $t))",
        selected.join(" + ")
    )
}

fn unbuilt<'a>(listed: &'a [String], host: Option<&str>) -> BTreeSet<&'a str> {
    let on_host = |entry: &str| {
        host.is_some_and(|name| entry == name || os_of(name).is_some_and(|os| os == entry))
    };
    let first = listed.first().map(|entry| full_name(entry, listed));
    let moved = first.filter(|_| !listed.iter().any(|entry| on_host(entry)));
    listed
        .iter()
        .filter(|entry| !on_host(entry))
        .map(|entry| full_name(entry, listed))
        .filter(|platform| moved != Some(*platform))
        .collect()
}

fn full_name<'a>(entry: &'a str, listed: &'a [String]) -> &'a str {
    let Some(&(os, default)) = OS_PLATFORMS.iter().find(|&&(os, _)| os == entry) else {
        return entry;
    };
    listed
        .iter()
        .map(String::as_str)
        .find(|name| os_of(name) == Some(os))
        .unwrap_or(default)
}

fn os_of(platform: &str) -> Option<&'static str> {
    PLATFORM_OS
        .iter()
        .find_map(|&(name, os)| (name == platform).then_some(os))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::FakeQuery;
    use dx_testing::cli::strings;

    fn scope(targets: &[&str]) -> ResolvedScope {
        ResolvedScope {
            scope: Scope::Repository,
            targets: strings(targets),
            excluded: Vec::new(),
            kept: Vec::new(),
        }
    }

    fn listing(target: &str, platforms: &[&str]) -> String {
        serde_json::json!({
            "type": "RULE",
            "rule": {
                "name": target,
                "ruleClass": "rust_binary",
                "attribute": [
                    {"name": "platforms", "type": "STRING_LIST", "stringListValue": platforms},
                ],
            },
        })
        .to_string()
    }

    fn rounds(host: Option<&str>, listings: &[String]) -> Vec<(String, Vec<String>)> {
        let query = FakeQuery::new(vec![FakeQuery::graph(listings)]);
        platform_rounds(&scope(&["//..."]), host, Path::new("/ws"), &query, &[])
            .expect("rounds")
            .into_iter()
            .map(|round| (round.platform, round.resolved.targets))
            .collect()
    }

    fn platforms(host: &str, listed: &[&str]) -> Vec<String> {
        rounds(Some(host), &[listing("//a:x", listed)])
            .into_iter()
            .map(|(platform, _)| platform)
            .collect()
    }

    #[test]
    fn every_platform_gets_the_targets_that_list_it() {
        let listings = [
            listing("//b:x", &["linux_x86_64", "android_arm64", "@@//:board"]),
            listing("//a:x", &["linux_x86_64", "android_arm64"]),
            listing("//a:host_only", &["linux_x86_64"]),
        ];
        assert_eq!(
            rounds(Some("linux_x86_64"), &listings),
            [
                ("@@//:board".to_owned(), strings(&["//b:x"])),
                ("android_arm64".to_owned(), strings(&["//a:x", "//b:x"])),
            ]
        );
    }

    #[test]
    fn the_platform_of_the_first_build_is_not_built_again() {
        assert_eq!(
            platforms("linux_arm64", &["linux", "windows"]),
            ["windows_x86_64"]
        );
        assert_eq!(
            platforms("macos_arm64", &["linux", "linux_arm64", "windows"]),
            ["windows_x86_64"]
        );
        assert_eq!(
            platforms("macos_arm64", &["@@//:board", "ios_arm64"]),
            ["ios_arm64"]
        );
        assert_eq!(
            rounds(None, &[listing("//a:x", &["linux", "windows_arm64"])]),
            [("windows_arm64".to_owned(), strings(&["//a:x"]))]
        );
    }

    #[test]
    fn an_os_entry_is_the_first_listed_platform_of_that_os() {
        let host = "linux_x86_64";
        assert_eq!(
            platforms(
                host,
                &["linux", "windows_arm64", "windows_x86_64", "windows"]
            ),
            ["windows_arm64", "windows_x86_64"]
        );
        assert_eq!(platforms(host, &["linux", "web"]), ["web_wasm32"]);
    }

    #[test]
    fn a_wildcard_leaves_out_manual_and_excluded_targets_and_a_label_keeps_them() {
        let query = FakeQuery::new(vec![FakeQuery::graph(&[])]);
        let resolved = ResolvedScope {
            excluded: strings(&["//third_party/..."]),
            ..scope(&["//...", "//app:manual"])
        };
        let found = platform_rounds(&resolved, None, Path::new("/ws"), &query, &[]);
        assert_eq!(found, Ok(Vec::new()));
        assert_eq!(
            query.expressions(),
            [concat!(
                r#"let t = (let s = (set("//...") except set("//third_party/...")) in "#,
                r#"$s except attr(tags, "[\[ ]manual[,\]]", $s)) + set("//app:manual") in "#,
                r#"attr(platforms_move_to, "//", $t + labels(actual, $t))"#,
            )]
        );
    }

    #[test]
    fn a_failed_query_is_an_error() {
        let query = FakeQuery::new(vec![FakeQuery::failed("ERROR: no such package")]);
        let found = platform_rounds(&scope(&["//..."]), None, Path::new("/ws"), &query, &[]);
        assert!(
            matches!(found, Err(ResolveError::QueryFailed { .. })),
            "{found:?}"
        );
    }
}
