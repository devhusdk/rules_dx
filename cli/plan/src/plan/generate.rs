#[cfg(test)]
use dx_error::DxError;
use dx_path::label::{Label, Repo};
use dx_process::describe_scope;

use super::{BuildPlan, bazel_argv, rules_dx_label, workflow_scope_labels};
use crate::resolve::ResolvedScope;
use dx_config::conventions;

/// Generate env intended.
pub const GENERATE_ENV_INTENDED: &str = "DX_GENERATE_INTENDED";
/// Generate env scope.
pub const GENERATE_ENV_SCOPE: &str = "DX_GENERATE_SCOPE";
/// Generate env mode.
pub const GENERATE_ENV_MODE: &str = "DX_GENERATE_MODE";

/// Generate scope element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerateScopeElement {
    /// Dirs.
    pub dirs: Vec<String>,
    /// Element.
    pub element: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Traversal {
    dir: String,
    recursive: bool,
}

impl Traversal {
    fn covers(&self, other: &Self) -> bool {
        if self.dir == other.dir {
            return self.recursive || !other.recursive;
        }
        self.recursive && (self.dir.is_empty() || other.dir.starts_with(&format!("{}/", self.dir)))
    }

    const fn is_repo_wide(&self) -> bool {
        self.recursive && self.dir.is_empty()
    }

    fn pattern(&self) -> String {
        match (self.recursive, self.dir.is_empty()) {
            (true, true) => "//...".to_owned(),
            (true, false) => format!("//{}/...", self.dir),
            (false, _) => format!("//{}:all", self.dir),
        }
    }
    const fn repo_wide() -> Self {
        Self {
            dir: String::new(),
            recursive: true,
        }
    }
}

/// Generate target.
#[must_use]
#[inline]
pub fn generate_target(check: bool) -> String {
    rules_dx_label(dx_families::repo_relative(if check {
        dx_families::GENERATE_CHECK
    } else {
        dx_families::GENERATE
    }))
}

fn generate_traversal(target: &str) -> Traversal {
    let Some(label) = Label::parse(target) else {
        return Traversal::repo_wide();
    };
    match label.repo {
        Repo::Local | Repo::Apparent("") | Repo::Canonical("") if !label.relative => {}
        Repo::Local | Repo::Apparent(_) | Repo::Canonical(_) => return Traversal::repo_wide(),
    }
    if label.package == "..." {
        return Traversal::repo_wide();
    }
    label.package.strip_suffix("/...").map_or_else(
        || Traversal {
            dir: label.package.to_owned(),
            recursive: false,
        },
        |dir| Traversal {
            dir: dir.to_owned(),
            recursive: true,
        },
    )
}

fn generate_traversal_dir(target: &str) -> String {
    generate_traversal(target).dir
}

fn collapse(mut traversals: Vec<Traversal>) -> Vec<Traversal> {
    if traversals.iter().any(Traversal::is_repo_wide) {
        return vec![Traversal::repo_wide()];
    }
    traversals.sort();
    traversals.dedup();
    let kept: Vec<Traversal> = traversals
        .iter()
        .filter(|walk| {
            !traversals
                .iter()
                .any(|other| other != *walk && other.covers(walk))
        })
        .cloned()
        .collect();
    kept
}

/// Generate package scope.
#[inline]
pub fn generate_package_scope(targets: &[String]) -> Vec<String> {
    collapse(
        targets
            .iter()
            .map(|target| generate_traversal(target))
            .collect(),
    )
    .iter()
    .map(Traversal::pattern)
    .collect()
}

/// Generate package scope within.
#[inline]
pub fn generate_package_scope_within(patterns: &[String], scope: &[String]) -> Vec<String> {
    let scope_second: Vec<Traversal> = scope
        .iter()
        .map(|entry| generate_traversal(entry))
        .collect();
    let mut kept = Vec::new();
    for pattern in patterns {
        let walk = generate_traversal(pattern);
        for entry in &scope_second {
            let covered = entry.covers(&walk);
            if covered {
                kept.push(walk.clone());
            }
            if !covered && walk.covers(entry) {
                kept.push(entry.clone());
            }
        }
    }
    collapse(kept).iter().map(Traversal::pattern).collect()
}

/// Generate scope elements.
#[must_use]
#[inline]
pub fn generate_scope_elements(resolved: &ResolvedScope) -> Vec<GenerateScopeElement> {
    let (_, labels) = workflow_scope_labels(resolved);
    labels
        .iter()
        .map(|target| GenerateScopeElement {
            element: target.clone(),
            dirs: vec![generate_traversal_dir(target)],
        })
        .collect()
}

/// Generate scope json.
#[must_use]
#[inline]
pub fn generate_scope_json(resolved: &ResolvedScope) -> String {
    let items: Vec<serde_json::Value> = generate_scope_elements(resolved)
        .iter()
        .map(|element| {
            serde_json::json!({"element": element.element.clone(), "dirs": element.dirs.clone()})
        })
        .collect();
    serde_json::Value::Array(items).to_string()
}

fn generate_traversals(resolved: &ResolvedScope) -> Vec<Traversal> {
    let (_, labels) = workflow_scope_labels(resolved);
    collapse(
        labels
            .iter()
            .map(|target| generate_traversal(target))
            .collect(),
    )
}

/// Generate scope visits.
#[must_use]
#[inline]
pub fn generate_scope_visits(resolved: &ResolvedScope, dir: &str) -> bool {
    let package = Traversal {
        dir: if dir == "." {
            String::new()
        } else {
            dir.to_owned()
        },
        recursive: false,
    };
    generate_traversals(resolved)
        .iter()
        .any(|walk| walk.covers(&package))
}

/// Generate traversal dirs.
#[must_use]
#[inline]
pub fn generate_traversal_dirs(resolved: &ResolvedScope) -> Vec<String> {
    generate_traversals(resolved)
        .into_iter()
        .map(|walk| walk.dir)
        .collect()
}

/// Generate exclude dirs.
#[inline]
pub fn generate_exclude_dirs(resolved: &ResolvedScope) -> Vec<String> {
    let mut dirs: Vec<String> = resolved
        .excluded
        .iter()
        .filter_map(|pattern| conventions::recursive_dir(pattern))
        .map(str::to_owned)
        .collect();
    dirs.sort();
    dirs.dedup();
    dirs
}

/// Plan generate.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn plan_generate(
    resolved: &ResolvedScope,
    bazel_options: &[String],
    check: bool,
    startup_options: &[String],
    patch: Option<&str>,
) -> Result<BuildPlan, DxError> {
    let mut argv = bazel_argv(
        "run",
        bazel_options,
        &[],
        &[],
        &[generate_target(check)],
        startup_options,
    )?;
    let extra = gazelle_args(resolved, patch.filter(|_| check));
    if !extra.is_empty() {
        argv.push("--".to_owned());
        argv.extend(extra);
    }
    Ok(BuildPlan {
        argv,
        summary: generate_summary(resolved),
    })
}

fn gazelle_args(resolved: &ResolvedScope, patch: Option<&str>) -> Vec<String> {
    let walks = generate_traversals(resolved);
    let root_only = walks.iter().any(Traversal::is_repo_wide);
    let mut args: Vec<String> = patch
        .map(|file| format!("-patch={file}"))
        .into_iter()
        .collect();
    if root_only {
        args.extend(
            generate_exclude_dirs(resolved)
                .iter()
                .map(|dir| format!("-exclude={dir}")),
        );
    }
    if !root_only && !walks.is_empty() {
        if !walks.iter().any(|walk| walk.recursive) {
            args.push("-r=false".to_owned());
        }
        args.extend(walks.into_iter().map(|walk| {
            if walk.dir.is_empty() {
                ".".to_owned()
            } else if walk.dir.starts_with('-') {
                format!("./{}", walk.dir)
            } else {
                walk.dir
            }
        }));
    }
    args
}

fn generate_summary(resolved: &ResolvedScope) -> String {
    let (scope, _) = workflow_scope_labels(resolved);
    format!("Running generate for {}", describe_scope(&scope))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::exclude;
    use dx_process::Scope;
    use dx_testing::cli::strings;

    fn resolved(targets: &[&str]) -> ResolvedScope {
        ResolvedScope {
            scope: if targets.is_empty() {
                Scope::Repository
            } else {
                Scope::Labels(strings(targets))
            },
            targets: strings(targets),
            excluded: Vec::new(),
            kept: Vec::new(),
        }
    }

    #[test]
    fn generate_plan_runs_canonical_runner_repo_wide() {
        assert_eq!(generate_target(false), "@rules_dx//dx:generate");
        assert_eq!(generate_target(true), "@rules_dx//dx:generate_check");
        let plan =
            plan_generate(&resolved(&[]), &strings(&["--jobs=4"]), false, &[], None).expect("plan");
        assert!(plan.argv.contains(&"run".to_owned()), "{plan:?}");
        assert!(plan.argv.contains(&"--jobs=4".to_owned()), "{plan:?}");
        assert_eq!(plan.argv.last(), Some(&generate_target(false)), "{plan:?}");
        assert!(!plan.argv.contains(&"--".to_owned()), "{plan:?}");
        assert_eq!(plan.summary, "Running generate for //...");
        let bare = plan_generate(&resolved(&[]), &[], false, &[], None).expect("plan");
        assert_eq!(bare.argv.last(), Some(&generate_target(false)), "{bare:?}");
    }

    #[test]
    fn generate_plan_over_the_whole_repo_passes_scope_excludes() {
        let mut scope = resolved(&[]);
        scope.excluded = strings(&["//third_party/...", "//a/b/...", "//x:y", "@ext//..."]);
        let plan = plan_generate(&scope, &[], false, &[], None).expect("plan");
        assert_eq!(
            plan.argv[plan.argv.len() - 3..],
            strings(&["--", "-exclude=a/b", "-exclude=third_party"])
        );
        let scoped = ResolvedScope {
            excluded: strings(&["//third_party/..."]),
            ..resolved(&["//a:one"])
        };
        let plan_second = plan_generate(&scoped, &[], false, &[], None).expect("plan");
        assert_eq!(
            plan_second.argv[plan_second.argv.len() - 3..],
            strings(&["--", "-r=false", "a"])
        );
    }

    #[test]
    fn generate_plan_keeps_a_dash_dir_from_reading_as_a_flag() {
        for target in ["//-x:all", "//-x/..."] {
            let plan = plan_generate(&resolved(&[target]), &[], false, &[], None).expect("plan");
            assert_eq!(
                plan.argv.last().map(String::as_str),
                Some("./-x"),
                "{target}"
            );
        }
    }

    #[test]
    fn generate_plan_check_selects_non_mutating_runner() {
        let plan = plan_generate(&resolved(&[]), &[], true, &[], None).expect("plan");
        assert_eq!(plan.argv.last(), Some(&generate_target(true)), "{plan:?}");
        assert!(!plan.argv.contains(&"--".to_owned()), "{plan:?}");
        assert_eq!(plan.summary, "Running generate for //...");
        let scoped = plan_generate(&resolved(&["//a:one"]), &[], true, &[], None).expect("plan");
        assert_eq!(
            scoped.argv.last(),
            Some(&"a".to_owned()),
            "check keeps scoped traversal: {scoped:?}"
        );
        assert!(scoped.argv.contains(&generate_target(true)), "{scoped:?}");
    }

    #[test]
    fn generate_plan_check_puts_the_patch_flag_before_the_dirs() {
        let patch = "-patch=/t/x.patch".to_owned();
        let root = plan_generate(&resolved(&[]), &[], true, &[], Some("/t/x.patch")).expect("plan");
        assert_eq!(
            root.argv[root.argv.len() - 2..],
            ["--".to_owned(), patch.clone()]
        );
        let scoped = plan_generate(&resolved(&["//a:one"]), &[], true, &[], Some("/t/x.patch"))
            .expect("plan");
        assert_eq!(
            scoped.argv[scoped.argv.len() - 4..],
            [
                "--".to_owned(),
                patch,
                "-r=false".to_owned(),
                "a".to_owned()
            ]
        );
        let apply =
            plan_generate(&resolved(&[]), &[], false, &[], Some("/t/x.patch")).expect("plan");
        assert!(!apply.argv.iter().any(|arg| arg.starts_with("-patch=")));
    }

    #[test]
    fn generate_plan_forwards_the_consumer_policy_selection() {
        let selection = "--@rules_dx//config:workspace=//consumer:policy";
        let plan =
            plan_generate(&resolved(&[]), &strings(&[selection]), false, &[], None).expect("plan");
        assert!(
            plan.argv.contains(&selection.to_owned()),
            "the consumer policy selection reaches bazel: {plan:?}"
        );
    }

    #[test]
    fn generate_plan_rejects_startup_options() {
        let err = plan_generate(&resolved(&[]), &strings(&["--home_rc"]), false, &[], None)
            .expect_err("startup option must fail");
        assert!(err.message().starts_with("invalid_usage: --"));
    }

    #[test]
    fn generate_plan_forwards_scoped_traversal_dirs() {
        let plan =
            plan_generate(&resolved(&["//b/...", "//a:one"]), &[], false, &[], None).expect("plan");
        assert_eq!(
            plan.argv[plan.argv.len() - 4..],
            strings(&[generate_target(false).as_str(), "--", "a", "b"])
        );
        assert_eq!(plan.summary, "Running generate for //b/... //a:one");
    }

    #[test]
    fn generate_plan_root_package_label_visits_only_the_root_package() {
        let plan = plan_generate(&resolved(&["//:foo"]), &[], false, &[], None).expect("plan");
        assert_eq!(
            plan.argv[plan.argv.len() - 3..],
            strings(&["--", "-r=false", "."])
        );
        assert_eq!(plan.summary, "Running generate for //:foo");
        let plan_second =
            plan_generate(&resolved(&["//..."]), &[], false, &[], None).expect("plan");
        assert!(
            !plan_second.argv.contains(&"--".to_owned()),
            "root traversal needs no positional arguments: {plan_second:?}"
        );
    }

    #[test]
    fn generate_plan_for_packages_leaves_their_subpackages_alone() {
        let plan = plan_generate(
            &resolved(&["//cli/cli/src/exec:all", "//:all", "//cli/cli/src/exec:x"]),
            &[],
            false,
            &[],
            None,
        )
        .expect("plan");
        assert_eq!(
            plan.argv[plan.argv.len() - 4..],
            strings(&["--", "-r=false", ".", "cli/cli/src/exec"])
        );
    }

    #[test]
    fn generate_scope_visits_only_the_packages_the_walk_reaches() {
        let whole = resolved(&[]);
        assert!(generate_scope_visits(&whole, "."));
        assert!(generate_scope_visits(&whole, "php/app"));
        let scoped = resolved(&["//a:one", "//b/..."]);
        assert!(generate_scope_visits(&scoped, "a"));
        assert!(!generate_scope_visits(&scoped, "a/sub"));
        assert!(generate_scope_visits(&scoped, "b"));
        assert!(generate_scope_visits(&scoped, "b/sub"));
        assert!(!generate_scope_visits(&scoped, "bc"));
        assert!(!generate_scope_visits(&scoped, "."));
        assert!(generate_scope_visits(&resolved(&["//:all"]), "."));
    }

    #[test]
    fn generate_scope_json_matches_manifest_contract() {
        let json = generate_scope_json(&resolved(&["//a:one", "//b/..."]));
        assert_eq!(
            json,
            r#"[{"dirs":["a"],"element":"//a:one"},{"dirs":["b"],"element":"//b/..."}]"#
        );
        assert_eq!(
            generate_scope_json(&resolved(&[])),
            r#"[{"dirs":[""],"element":"//..."}]"#
        );
    }

    #[test]
    fn generate_traversal_dir_reads_label_forms() {
        for (label, dir) in [
            ("//...", ""),
            ("//...:all", ""),
            ("...", ""),
            ("//pkg/...:all", "pkg"),
            ("//pkg/...:*", "pkg"),
            ("//pkg:all", "pkg"),
            ("//pkg:all-targets", "pkg"),
            ("//pkg:x", "pkg"),
            ("//pkg", "pkg"),
            ("@//pkg:x", "pkg"),
            ("@@//pkg/...", "pkg"),
            ("//:x", ""),
            ("@ext//p", ""),
            ("@@ext+//p:n", ""),
            ("@ext", ""),
            (":n", ""),
            ("pkg:n", ""),
        ] {
            assert_eq!(generate_traversal_dir(label), dir, "{label}");
        }
    }

    #[test]
    fn scoped_all_targets_never_widen_to_the_root_package() {
        let resolved = resolved(&["//cli/cli:all", "//docs:all"]);
        assert_eq!(
            generate_traversal_dirs(&resolved),
            strings(&["cli/cli", "docs"])
        );
        let plan = plan_generate(&resolved, &[], false, &[], None).expect("plan");
        let tail: Vec<&str> = plan.argv.iter().rev().take(4).map(String::as_str).collect();
        assert_eq!(tail, ["docs", "cli/cli", "-r=false", "--"]);
    }

    #[test]
    fn generate_package_scope_collapses_labels_to_packages() {
        assert_eq!(
            generate_package_scope(&strings(&["//a:x", "//a:y", "//b/c:z"])),
            strings(&["//a:all", "//b/c:all"])
        );
        assert_eq!(
            generate_package_scope(&strings(&["//a/...", "//a/b:x", "//a:y"])),
            strings(&["//a/..."])
        );
        assert_eq!(
            generate_package_scope(&strings(&["//a:x", "//a/b:y", "//a/...:all"])),
            strings(&["//a/..."])
        );
        assert_eq!(
            generate_package_scope(&strings(&["//ab:x", "//a:y", "//a/b:z"])),
            strings(&["//a:all", "//a/b:all", "//ab:all"])
        );
        assert_eq!(
            generate_package_scope(&strings(&["//a:x", "//..."])),
            strings(&["//..."])
        );
        assert_eq!(
            generate_package_scope(&strings(&["//:root", "//b:y"])),
            strings(&["//:all", "//b:all"])
        );
        assert_eq!(
            generate_package_scope(&strings(&["@ext//p:t", "//b:y"])),
            strings(&["//..."])
        );
        assert_eq!(generate_package_scope(&[]), Vec::<String>::new());
    }

    #[test]
    fn generate_traversal_dirs_sort_dedup_and_fall_back() {
        assert_eq!(
            generate_traversal_dirs(&resolved(&["//b/...", "//b/...", "//a:one"])),
            strings(&["a", "b"])
        );
        assert_eq!(generate_traversal_dirs(&resolved(&[])), vec![String::new()]);
        assert_eq!(
            generate_traversal_dirs(&resolved(&["@ext//pkg/..."])),
            vec![String::new()]
        );
        assert_eq!(
            generate_traversal_dirs(&resolved(&["//a"])),
            strings(&["a"])
        );
        let resolved_owners = ResolvedScope {
            scope: Scope::ResolvedOwners(strings(&["//a:one"])),
            targets: strings(&["//a:one"]),
            excluded: Vec::new(),
            kept: Vec::new(),
        };
        assert_eq!(
            generate_scope_elements(&resolved_owners),
            &[GenerateScopeElement {
                element: "//a:one".to_owned(),
                dirs: vec!["a".to_owned()],
            }]
        );
    }

    #[test]
    fn generate_package_scope_within_keeps_the_overlap() {
        let within = |patterns: &[&str], scope: &[&str]| {
            generate_package_scope_within(&strings(patterns), &strings(scope))
        };
        assert_eq!(
            within(&["//..."], &["//svc:bin", "//web/..."]),
            strings(&["//svc:all", "//web/..."])
        );
        assert_eq!(
            within(&["//svc/...", "//web:all"], &["//svc/api:lib"]),
            strings(&["//svc/api:all"])
        );
        assert_eq!(
            within(&["//svc:all", "//svc/api:all"], &["//svc/..."]),
            strings(&["//svc:all", "//svc/api:all"])
        );
        assert_eq!(
            within(&["//svc:all"], &["//svc/api/...", "//web:all"]),
            Vec::<String>::new()
        );
    }

    #[test]
    fn excluded_dirs_are_not_traversed() {
        let resolved = exclude::apply(
            resolved(&["//app/...", "//third_party/x/..."]),
            &strings(&["//third_party/..."]),
            &strings(&["app", "third_party/x"]),
        )
        .expect("apply");
        assert_eq!(generate_traversal_dirs(&resolved), strings(&["app"]));
    }

    #[test]
    fn every_recursive_exclude_spelling_reaches_gazelle() {
        for pattern in [
            "//vendor/...",
            "//vendor/...:all",
            "//vendor/...:*",
            "//vendor/...:all-targets",
        ] {
            let mut resolved = resolved(&["//app/..."]);
            resolved.excluded = strings(&[pattern, "//pkg:all", "//...", "@ext//vendor/..."]);
            assert_eq!(
                generate_exclude_dirs(&resolved),
                strings(&["vendor"]),
                "{pattern}"
            );
        }
    }
}
