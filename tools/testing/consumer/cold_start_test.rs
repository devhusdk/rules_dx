#![expect(clippy::panic, reason = "test helper: a failed case fails the test")]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use dx_nested::record::Fetches;
use dx_nested::{Case, cache};
use dx_testing::serde_json::Value;
use prebuilt_guard::{guard_aspects, wrapper_build, wrapper_bzl};

use crate::cold_start_profile::{self, Command};
use crate::prebuilt_guard_test::host_stub_pins;

const FOREIGN: &[(&str, &[&str])] = &[
    (
        "java",
        &[
            "ocaml",
            "opam",
            "cuda",
            "scala",
            "kotlin",
            "android",
            "rules_dotnet",
            "rules_julia",
            "rules_ruby",
            "perl",
            "zig",
            "rules_powershell",
        ],
    ),
    (
        "go",
        &[
            "ocaml",
            "opam",
            "cuda",
            "android",
            "remotejdk",
            "maven",
            "kotlin",
            "scala",
            "rules_rust++rust+rust_linux",
            "rules_rust++rust+rust_darwin",
            "rules_rust++rust+rust_windows",
            "rules_rust++rust+rustfmt_",
            "perl",
            "zig",
            "nodejs_linux",
            "nodejs_darwin",
            "nodejs_windows",
            "rules_dotnet",
            "rules_julia",
            "rules_ruby",
            "rules_powershell",
        ],
    ),
    (
        "rust",
        &[
            "ocaml",
            "opam",
            "cuda",
            "android",
            "remotejdk",
            "maven",
            "kotlin",
            "scala",
            "go_sdk+rules_dx__download",
            "perl",
            "zig",
            "nodejs_linux",
            "nodejs_darwin",
            "nodejs_windows",
            "rules_dotnet",
            "rules_julia",
            "rules_ruby",
            "rules_powershell",
        ],
    ),
];

const CHECK_ANALYSIS: &[&str] = &["java"];

const BYTE_MARGIN_PERCENT: u64 = 5;

const UPSTREAM_REGISTERED: &[&str] = &["rules_android+", "rules_kotlin+"];

fn listed(text: &str) -> BTreeSet<String> {
    text.lines()
        .map(|line| line.split('#').next().unwrap_or_default().trim())
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

fn fetched(external: &std::path::Path) -> BTreeSet<String> {
    std::fs::read_dir(external)
        .unwrap_or_else(|error| panic!("read {}: {error}", external.display()))
        .map(|entry| entry.unwrap_or_else(|error| panic!("{}: {error}", external.display())))
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| !name.starts_with('@') && !name.ends_with('@'))
        .collect()
}

fn problems(
    measured: &BTreeSet<String>,
    want: &BTreeSet<String>,
    foreign: &[&str],
    upstream: &[&str],
    fetches: &Fetches,
) -> Vec<String> {
    let mut problems = Vec::new();
    for name in measured {
        if fetches.download_free(name) || upstream.contains(&name.as_str()) {
            continue;
        }
        if let Some(fragment) = foreign.iter().find(|fragment| name.contains(**fragment)) {
            let how = if fetches.ran.contains(name) {
                "that downloads"
            } else {
                "whose rule did not run (came from a cache)"
            };
            problems.push(format!("fetched {name}, a {fragment} repository {how}"));
        }
    }
    problems.extend(
        measured
            .difference(want)
            .map(|name| format!("new fetch: {name}")),
    );
    problems.extend(
        want.difference(measured)
            .map(|name| format!("no longer fetched, remove it from the list: {name}")),
    );
    problems.extend(
        upstream
            .iter()
            .filter(|name| !measured.contains(**name))
            .map(|name| {
                format!(
                    "no longer fetched; drop it from UPSTREAM_REGISTERED and close #14346: {name}"
                )
            }),
    );
    problems
}

fn archive_sizes(repository_cache: &Path, fetches: &Fetches) -> (Vec<(u64, String)>, Vec<String>) {
    let mut sizes = Vec::new();
    let mut problems: Vec<String> = fetches
        .unchecked
        .iter()
        .map(|url| format!("downloads {url} without a checksum, so its bytes are not counted"))
        .chain(fetches.unreadable.iter().map(|owner| {
            format!(
                "{owner} logged a download entry that cannot be read, so its bytes are not counted"
            )
        }))
        .collect();
    for (digest, owner) in &fetches.archives {
        let entry = cache::entry(repository_cache, digest);
        match std::fs::metadata(&entry) {
            Ok(metadata) => sizes.push((metadata.len(), format!("{owner} {digest}"))),
            Err(error) => problems.push(format!(
                "{owner} downloaded {digest}, but {} is unreadable: {error}",
                entry.display()
            )),
        }
    }
    sizes.sort_by(|left, right| right.cmp(left));
    (sizes, problems)
}

fn byte_budget() -> Result<Value, String> {
    let var = "DX_COLD_START_BYTE_BUDGET";
    let key = std::env::var(var).map_err(|error| format!("{var}: {error}"))?;
    let path = dx_testing::rlocation(key.trim()).map_err(|error| format!("{key}: {error}"))?;
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("read {}: {error}", path.display()))?;
    dx_testing::serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
}

fn byte_problems(stem: &str, bytes: u64, budget: &Value) -> Vec<String> {
    let Some(limit) = budget.get(stem).and_then(Value::as_u64) else {
        return vec![format!(
            "{stem} has no byte budget, set it to {bytes} in core/modules/cold_start_byte_budget.json"
        )];
    };
    let margin = limit.saturating_mul(BYTE_MARGIN_PERCENT) / 100;
    if bytes > limit.saturating_add(margin) {
        vec![format!(
            "downloads {bytes} bytes, above the budget {limit} plus {BYTE_MARGIN_PERCENT}%, raise the budget to {bytes} in core/modules/cold_start_byte_budget.json if the growth is intended"
        )]
    } else if bytes < limit - margin {
        vec![format!(
            "downloads {bytes} bytes, more than {BYTE_MARGIN_PERCENT}% below the budget {limit}, lower the budget to {bytes}"
        )]
    } else {
        Vec::new()
    }
}

fn run_ok(case: &Case, args: &[&str], fetches: &mut Fetches) -> dx_testing::Run {
    let run = case.bazel_logged(args, fetches);
    assert!(
        run.status.success(),
        "bazel {}: {}",
        args.join(" "),
        run.combined()
    );
    run
}

fn test_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
}

/// Runs the commands of one cold start with empty caches and keeps their repository rules and timings.
struct ColdStart<'a> {
    case: &'a Case,
    stem: String,
    repository_cache: PathBuf,
    fetches: Fetches,
    commands: Vec<Command>,
}

impl<'a> ColdStart<'a> {
    fn new(case: &'a Case, stem: &str) -> Self {
        let tmp = test_dir("TEST_TMPDIR").unwrap_or_else(std::env::temp_dir);
        Self {
            case,
            stem: stem.to_owned(),
            repository_cache: tmp.join(format!("{stem}-repository-cache")),
            fetches: Fetches::default(),
            commands: Vec::new(),
        }
    }

    fn profile_dir(&self) -> PathBuf {
        test_dir("TEST_UNDECLARED_OUTPUTS_DIR")
            .or_else(|| test_dir("TEST_TMPDIR"))
            .unwrap_or_else(std::env::temp_dir)
            .join("cold_start")
    }

    fn run(&mut self, phase: &'static str, verb: &str, flags: &[&str]) -> dx_testing::Run {
        let dir = self.profile_dir();
        if let Err(error) = std::fs::create_dir_all(&dir) {
            panic!("create {}: {error}", dir.display());
        }
        let profile = dir.join(format!(
            "{}-{}-{phase}.profile.json",
            self.stem,
            self.commands.len()
        ));
        let repository_cache = format!("--repository_cache={}", self.repository_cache.display());
        let profile_flag = format!("--profile={}", profile.display());
        let mut args = vec![
            verb,
            "--color=no",
            "--curses=no",
            "--repo_contents_cache=",
            repository_cache.as_str(),
            profile_flag.as_str(),
            "--experimental_profile_include_target_label",
        ];
        if verb != "query" {
            args.push("--disk_cache=");
        }
        args.extend_from_slice(flags);
        let started = Instant::now();
        let run = run_ok(self.case, &args, &mut self.fetches);
        let wall_micros = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        let profile = std::fs::read_to_string(&profile)
            .map_err(|error| format!("read {}: {error}", profile.display()))
            .and_then(|text| cold_start_profile::read(&text));
        self.commands.push(Command {
            phase,
            wall_micros,
            profile,
        });
        run
    }

    fn report_timings(&self) {
        let (text, value) = cold_start_profile::report(&self.stem, &self.commands);
        eprint!("{text}");
        let path = self.profile_dir().join(format!("{}.json", self.stem));
        if let Err(error) = dx_testing::write_json(&path, &value) {
            eprintln!("{} cold start timings not written: {error}", self.stem);
        }
    }
}

fn analyze_check_aspects(cold: &mut ColdStart) {
    let targets = cold.run(
        "analysis",
        "query",
        &[
            "--output=label",
            "kind(rule, //...) except attr(tags, \"\\bmanual\\b\", //...)",
        ],
    );
    let targets: Vec<&str> = targets
        .stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    assert!(!targets.is_empty(), "bazel query found no consumer rule");
    let case = cold.case;
    let (check, _docs) = guard_aspects(&dx_adopt::quality_marks(case.root()));
    let wrapper = case.root().join("dx_prebuilt_guard");
    dx_testing::write_text(
        &wrapper.join("defs.bzl"),
        &wrapper_bzl("@rules_dx", &check, &[]),
    );
    dx_testing::write_text(&wrapper.join("BUILD.bazel"), &wrapper_build(&targets));
    cold.run(
        "analysis",
        "cquery",
        &[
            "--nocheck_visibility",
            "--nocheck_bzl_visibility",
            "--output=label",
            "deps(//dx_prebuilt_guard:check)",
        ],
    );
}

fn cold_start_lists() -> Vec<String> {
    dx_testing::env_text("DX_COLD_START_LISTS")
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

fn cold_start_list(stem: &str) -> BTreeSet<String> {
    let suffix = format!("/{stem}.txt");
    let list = cold_start_lists()
        .into_iter()
        .find(|path| path.ends_with(&suffix))
        .unwrap_or_else(|| panic!("DX_COLD_START_LISTS has no {stem}.txt"));
    listed(&dx_testing::read_text(
        &dx_testing::rlocation(&list).unwrap_or_else(|error| panic!("{list}: {error}")),
    ))
}

const BUILD_FOREIGN: &[(&str, &[&str])] = &[("java", &["remotejdk25", "python_3_"])];

fn build_foreign_fragments(lang: &str) -> Vec<&'static str> {
    let build = BUILD_FOREIGN
        .iter()
        .find(|(name, _)| *name == lang)
        .map_or(&[][..], |(_, fragments)| fragments);
    foreign_fragments(lang)
        .iter()
        .chain(build)
        .copied()
        .collect()
}

fn foreign_fragments(lang: &str) -> &'static [&'static str] {
    FOREIGN
        .iter()
        .find(|(name, _)| *name == lang)
        .map_or(&[][..], |(_, fragments)| fragments)
}

fn cold_case(name: &str, lang: &str) -> Case {
    let extra = if CHECK_ANALYSIS.contains(&lang) {
        host_stub_pins()
    } else {
        String::new()
    };
    Case::language_consumer(name, lang, &extra).unwrap_or_else(|error| panic!("{error}"))
}

fn assert_fetches_only(cold: &ColdStart, foreign: &[&str]) {
    cold.report_timings();
    let (case, stem, fetches) = (cold.case, cold.stem.as_str(), &cold.fetches);
    let want = cold_start_list(stem);
    let info = case.bazel(&["info", "output_base"]);
    assert!(info.status.success(), "bazel info: {}", info.combined());
    let measured = fetched(&PathBuf::from(info.stdout.trim()).join("external"));
    let mut problems = problems(&measured, &want, foreign, UPSTREAM_REGISTERED, fetches);
    let (sizes, unmeasured) = archive_sizes(&cold.repository_cache, fetches);
    let bytes: u64 = sizes.iter().map(|(size, _)| size).sum();
    eprintln!(
        "{stem} cold start downloads {bytes} bytes in {} archives",
        sizes.len()
    );
    problems.extend(unmeasured);
    match byte_budget() {
        Ok(budget) => problems.extend(byte_problems(stem, bytes, &budget)),
        Err(error) => problems.push(error),
    }
    let list: Vec<&str> = measured.iter().map(String::as_str).collect();
    let archives: Vec<String> = sizes
        .iter()
        .map(|(size, archive)| format!("{size} {archive}"))
        .collect();
    assert!(
        problems.is_empty(),
        "{stem} cold start:\n{}\nmeasured list ({}):\n{}\ndownloads ({bytes} bytes):\n{}",
        problems.join("\n"),
        list.len(),
        list.join("\n"),
        archives.join("\n")
    );
}

pub fn fetches_only_its_cold_start_list(lang: &str) {
    let case = cold_case(&format!("{lang}_cold_start"), lang);
    let mut cold = ColdStart::new(&case, lang);
    cold.run("analysis", "build", &["--nobuild", "//..."]);
    cold.run("build", "build", &["//..."]);
    cold.run("test", "test", &["//..."]);
    assert_fetches_only(&cold, &build_foreign_fragments(lang));
}

pub fn check_analysis_fetches_only_its_cold_start_list(lang: &str) {
    let case = cold_case(&format!("{lang}_check_cold_start"), lang);
    let mut cold = ColdStart::new(&case, &format!("{lang}_check"));
    analyze_check_aspects(&mut cold);
    assert_fetches_only(&cold, foreign_fragments(lang));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cold_start_list_has_foreign_fragments() {
        let stems: BTreeSet<String> = cold_start_lists()
            .iter()
            .map(|path| {
                std::path::Path::new(path)
                    .file_stem()
                    .unwrap_or_else(|| panic!("{path} has no file name"))
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        let langs: BTreeSet<String> = FOREIGN
            .iter()
            .map(|(lang, _)| (*lang).to_owned())
            .chain(CHECK_ANALYSIS.iter().map(|lang| format!("{lang}_check")))
            .collect();
        assert_eq!(stems, langs);
    }

    #[test]
    fn growth_shrinkage_and_downloading_foreign_repos_are_reported() {
        let want = listed("# comment\na\nb  # why\nrules_dx++ocaml+dx_ocaml_toolchains\n\n");
        let measured: BTreeSet<String> = [
            "a",
            "c",
            "rules_dx++ocaml+dx_ocaml_toolchains",
            "rules_dx++ocaml+dx_opam_repository",
            "rules_ocaml+",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        let fetches = Fetches {
            ran: [
                "rules_dx++ocaml+dx_ocaml_toolchains",
                "rules_dx++ocaml+dx_opam_repository",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            downloaded: ["rules_dx++ocaml+dx_opam_repository"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
            ..Fetches::default()
        };
        assert_eq!(
            problems(&measured, &want, &["ocaml", "opam"], &[], &fetches),
            [
                "fetched rules_dx++ocaml+dx_opam_repository, a ocaml repository that downloads",
                "fetched rules_ocaml+, a ocaml repository whose rule did not run (came from a cache)",
                "new fetch: c",
                "new fetch: rules_dx++ocaml+dx_opam_repository",
                "new fetch: rules_ocaml+",
                "no longer fetched, remove it from the list: b",
            ]
        );
    }

    #[test]
    fn each_language_flags_the_other_toolchain_downloads_but_not_its_hubs() {
        let downloads = |lang: &str, repo: &str| {
            let measured: BTreeSet<String> = [repo.to_owned()].into_iter().collect();
            let fetches = Fetches {
                ran: measured.clone(),
                downloaded: measured.clone(),
                ..Fetches::default()
            };
            !problems(&measured, &measured, foreign_fragments(lang), &[], &fetches).is_empty()
        };
        for (lang, repo) in [
            (
                "go",
                "rules_rust++rust+rust_linux_x86_64__x86_64-unknown-linux-gnu__stable_tools",
            ),
            (
                "go",
                "rules_rust++rust+rustfmt_1.99.1__x86_64-unknown-linux-gnu_tools",
            ),
            ("go", "rules_nodejs++node+nodejs_linux_amd64"),
            ("rust", "rules_go++go_sdk+rules_dx__download_0_linux_amd64"),
            ("rust", "rules_nodejs++node+nodejs_linux_amd64"),
        ] {
            assert!(downloads(lang, repo), "{lang} must flag {repo}");
        }
        for (lang, repo) in [
            ("go", "rules_rust++rust+rust_toolchains"),
            ("go", "rules_nodejs++node+nodejs_toolchains"),
            ("rust", "rules_nodejs++node+nodejs_toolchains"),
        ] {
            assert!(
                !downloads(lang, repo),
                "{lang} must not flag the hub {repo}"
            );
        }
    }

    #[test]
    fn java_flags_a_second_jdk_and_python_interpreters_but_not_its_own_jdk() {
        let flagged = |repo: &str| {
            let measured: BTreeSet<String> = [repo.to_owned()].into_iter().collect();
            let fetches = Fetches {
                ran: measured.clone(),
                downloaded: measured.clone(),
                ..Fetches::default()
            };
            !problems(
                &measured,
                &measured,
                &build_foreign_fragments("java"),
                &[],
                &fetches,
            )
            .is_empty()
        };
        for repo in [
            "rules_java++toolchains+remotejdk25_linux",
            "rules_py++python_interpreters+python_3_12_x86_64_unknown_linux_gnu",
            "rules_python++python+python_3_14_x86_64-unknown-linux-gnu",
        ] {
            assert!(flagged(repo), "java must flag {repo}");
        }
        for repo in [
            "rules_java++toolchains+remotejdk21_linux",
            "rules_python++python+pythons_hub",
        ] {
            assert!(!flagged(repo), "java must not flag {repo}");
        }
    }

    #[test]
    fn bytes_fail_beyond_the_margin_either_way_and_without_a_budget() {
        let budget = dx_testing::serde_json::json!({"go": 1000});
        assert!(byte_problems("go", 1000, &budget).is_empty());
        assert!(byte_problems("go", 1050, &budget).is_empty());
        assert!(byte_problems("go", 950, &budget).is_empty());
        assert_eq!(
            byte_problems("go", 1051, &budget),
            [
                "downloads 1051 bytes, above the budget 1000 plus 5%, raise the budget to 1051 in core/modules/cold_start_byte_budget.json if the growth is intended"
            ]
        );
        assert_eq!(
            byte_problems("go", 949, &budget),
            ["downloads 949 bytes, more than 5% below the budget 1000, lower the budget to 949"]
        );
        assert_eq!(
            byte_problems("rust", 7, &budget),
            ["rust has no byte budget, set it to 7 in core/modules/cold_start_byte_budget.json"]
        );
    }

    #[test]
    fn archive_sizes_come_from_the_repository_cache_largest_first() {
        let cache =
            std::path::PathBuf::from(dx_testing::env_text("TEST_TMPDIR")).join("repo-cache");
        let small = "a".repeat(64);
        let large = "b".repeat(64);
        let missing = "c".repeat(64);
        dx_testing::write_text(&cache::entry(&cache, &small), "x");
        dx_testing::write_text(&cache::entry(&cache, &large), "xyz");
        let fetches = Fetches {
            archives: [
                (small.clone(), "small+".to_owned()),
                (large.clone(), "large+".to_owned()),
                (missing.clone(), "gone+".to_owned()),
            ]
            .into_iter()
            .collect(),
            unchecked: ["https://u/v".to_owned()].into_iter().collect(),
            unreadable: ["odd+".to_owned()].into_iter().collect(),
            ..Fetches::default()
        };
        let (sizes, problems) = archive_sizes(&cache, &fetches);
        assert_eq!(
            sizes,
            [
                (3, format!("large+ {large}")),
                (1, format!("small+ {small}"))
            ]
        );
        assert_eq!(problems.len(), 3);
        assert_eq!(
            problems[0],
            "downloads https://u/v without a checksum, so its bytes are not counted"
        );
        assert_eq!(
            problems[1],
            "odd+ logged a download entry that cannot be read, so its bytes are not counted"
        );
        assert!(problems[2].starts_with(&format!("gone+ downloaded {missing}, but ")));
    }

    #[test]
    fn upstream_registered_archives_skip_the_foreign_check_but_stay_listed() {
        let want = listed("rules_kotlin+\n");
        let measured: BTreeSet<String> = ["rules_kotlin+", "rules_scala+"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let fetches = Fetches {
            ran: ["rules_kotlin+", "rules_scala+"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
            downloaded: ["rules_kotlin+", "rules_scala+"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
            ..Fetches::default()
        };
        assert_eq!(
            problems(
                &measured,
                &want,
                &["kotlin", "scala", "cuda"],
                &["rules_kotlin+", "rules_scala+", "rules_cuda+"],
                &fetches,
            ),
            [
                "new fetch: rules_scala+",
                "no longer fetched; drop it from UPSTREAM_REGISTERED and close #14346: rules_cuda+",
            ]
        );
    }
}
