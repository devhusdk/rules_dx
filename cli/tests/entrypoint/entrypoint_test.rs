use serde_json::Value;
use std::collections::BTreeSet;
use std::env;
use std::fs;

type Failure = Box<dyn std::error::Error>;

struct StatusRun {
    events: Vec<Value>,
    exit: i32,
    stderr: String,
}

impl StatusRun {
    fn check(&self, name: &str) -> Option<&Value> {
        self.events
            .iter()
            .find(|event| event["event"] == "status" && event["name"] == name)
    }

    fn error(&self) -> Option<&Value> {
        self.events.iter().find(|event| event["event"] == "error")
    }

    fn tools_record(&self) -> Option<&Value> {
        self.events
            .iter()
            .find(|event| event["event"] == "capability" && event["name"] == "workspace:tools")
    }
}

fn read(key: &str) -> Result<String, Failure> {
    let rel =
        env::var(key).map_err(|error| format!("{key} must name a captured output: {error}"))?;
    let path = dx_testing::resolve_runfiles(&rel);
    let text =
        fs::read_to_string(&path).map_err(|error| format!("read {}: {error}", path.display()))?;
    Ok(text)
}

fn release() -> String {
    read("DX_PREBUILT_PINS")
        .unwrap()
        .lines()
        .find_map(|line| {
            line.strip_prefix("DX_VERSION = \"")?
                .strip_suffix('"')
                .map(str::to_owned)
        })
        .expect("pins.bzl must define DX_VERSION")
}

#[test]
fn the_public_label_answers_help_from_the_consumer_repository() {
    let help = read("DX_PUBLIC_HELP").unwrap();
    assert_eq!(
        help.lines().next(),
        Some("dx - Run Bazel workflows"),
        "{help}"
    );
}

#[test]
fn root_module_public_label_is_the_source_binary() {
    assert_eq!(
        read("DX_PUBLIC_HELP").unwrap(),
        read("DX_CRATE_HELP").unwrap(),
        "in the root module, @rules_dx//dx/launch:dx must stay the source binary @rules_dx//cli/cli:dx"
    );
}

fn status_rows(text: &str) -> Vec<(&str, &str, &str)> {
    text.lines()
        .filter_map(|line| {
            let (name, rest) = line.split_once(": ")?;
            let (state, rest) = rest.split_once(" (")?;
            let (detail, _hint) = rest.rsplit_once(") hint: ")?;
            Some((name, state, detail))
        })
        .collect()
}

#[test]
fn the_public_label_runs_real_commands_over_a_consumer_workspace() {
    let release = release();
    assert_eq!(
        read("DX_PUBLIC_VERSION").unwrap(),
        format!("dx {release}\n")
    );
    let status = read("DX_PUBLIC_STATUS").unwrap();
    let rows: Vec<(&str, &str, String)> = status_rows(&status)
        .into_iter()
        .filter(|row| matches!(row.0, "module" | "pin"))
        .map(|(name, state, detail)| (name, state, detail.to_owned()))
        .collect();
    assert_eq!(
        rows,
        [
            (
                "module",
                "ok",
                format!("available: rules_dx {release} matches dx {release}")
            ),
            (
                "pin",
                "ok",
                format!("MODULE.bazel pins rules_dx {release}, matching this dx")
            ),
        ],
        "{status}"
    );
    let completion = read("DX_PUBLIC_COMPLETION").unwrap();
    let registrations: Vec<Vec<&str>> = completion
        .lines()
        .filter_map(|line| line.trim().strip_prefix("complete "))
        .map(|flags| flags.split_whitespace().rev().take(3).collect())
        .collect();
    assert_eq!(
        registrations,
        [
            ["dx", "_clap_complete_dx", "-F"],
            ["dx", "_clap_complete_dx", "-F"]
        ],
        "{completion}"
    );
}

fn status_run(key: &str) -> Result<StatusRun, Failure> {
    let text = read(key)?;
    let mut run = StatusRun {
        exit: -1,
        events: Vec::new(),
        stderr: String::new(),
    };
    for line in text.lines() {
        if let Some(code) = line.strip_prefix("exit=") {
            run.exit = code.parse()?;
        } else if line.starts_with('{') && run.exit < 0i32 {
            run.events.push(serde_json::from_str(line)?);
        } else {
            run.stderr.push_str(line);
            run.stderr.push('\n');
        }
    }
    Ok(run)
}

type Check = (String, String, String, String);

fn check(name: &str, severity: &str, detail: &str, hint: &str) -> Check {
    (
        name.to_owned(),
        severity.to_owned(),
        detail.to_owned(),
        hint.to_owned(),
    )
}

#[test]
fn consumer_status_reports_each_check_and_fails_on_errors() {
    let release = release();
    let module_ok = check(
        "module",
        "info",
        &format!("available: rules_dx {release} matches dx {release}"),
        "dx status",
    );
    let pin_ok = check(
        "pin",
        "info",
        &format!("MODULE.bazel pins rules_dx {release}, matching this dx"),
        "dx status",
    );
    let unselected = check(
        "tools",
        "warning",
        "unknown: no managed environment is selected in .dx/local/setups/current",
        "dx sync",
    );
    let missing = if cfg!(windows) {
        "tool is missing"
    } else {
        "tool points at a missing Bazel artifact"
    };
    let unavailable = |problem: &str| {
        check(
            "tools",
            "error",
            &format!("unavailable: environment aaaaaaaaaaaa: {problem}"),
            "dx sync",
        )
    };
    let failed = |checks: &str| {
        Some(format!(
            "status_check_failed: failed checks: {checks} (see hint)"
        ))
    };
    let cases = [
        (
            "DX_STATUS_HEALTHY",
            0i32,
            None,
            vec![
                module_ok.clone(),
                check(
                    "tools",
                    "info",
                    "available: 1 managed tool in environment aaaaaaaaaaaa",
                    "dx sync",
                ),
                pin_ok.clone(),
            ],
            "available",
        ),
        (
            "DX_STATUS_UNSELECTED",
            0i32,
            None,
            vec![module_ok.clone(), unselected.clone(), pin_ok.clone()],
            "unknown",
        ),
        (
            "DX_STATUS_SKEW",
            1i32,
            failed("module"),
            vec![
                check(
                    "module",
                    "error",
                    &format!("unavailable: MODULE.bazel declares rules_dx 9.9.9, dx is {release}"),
                    &format!("dx upgrade --to {release}"),
                ),
                unselected.clone(),
                check(
                    "pin",
                    "warning",
                    &format!("MODULE.bazel pins rules_dx 9.9.9; this dx is {release}"),
                    "dx upgrade",
                ),
            ],
            "unknown",
        ),
        (
            "DX_STATUS_BARE",
            1i32,
            failed("module"),
            vec![
                check(
                    "module",
                    "error",
                    "unavailable: MODULE.bazel and its includes have no rules_dx dependency",
                    "dx init",
                ),
                unselected,
                check(
                    "pin",
                    "warning",
                    &format!("MODULE.bazel pins no rules_dx version (this dx is {release})"),
                    "dx init --apply",
                ),
            ],
            "unknown",
        ),
        (
            "DX_STATUS_MISSING_TOOL",
            1i32,
            failed("tools"),
            vec![module_ok.clone(), unavailable(missing), pin_ok.clone()],
            "unavailable",
        ),
        (
            "DX_STATUS_CORRUPT_TOOL",
            1i32,
            failed("tools"),
            vec![module_ok, unavailable("tool is not a managed link"), pin_ok],
            "unavailable",
        ),
    ];
    for (key, exit, error, checks, tools) in cases {
        let run = status_run(key).unwrap();
        let actual_checks: Vec<Check> = ["module", "tools", "pin"]
            .into_iter()
            .filter_map(|name| {
                let event = run.check(name)?;
                let field = |field: &str| event[field].as_str().unwrap_or_default().to_owned();
                Some((
                    name.to_owned(),
                    field("severity"),
                    field("detail"),
                    field("hint"),
                ))
            })
            .collect();
        let actual_error = run.error().map(|event| {
            format!(
                "{}: {}",
                event["code"].as_str().unwrap_or_default(),
                event["message"].as_str().unwrap_or_default()
            )
        });
        let stderr = error
            .as_ref()
            .map(|error| format!("dx: {error}\n"))
            .unwrap_or_default();
        let availability = run
            .tools_record()
            .map(|record| record["availability"].clone());
        assert_eq!(
            (
                run.exit,
                actual_error,
                run.stderr,
                actual_checks,
                availability
            ),
            (exit, error, stderr, checks, Some(tools.into())),
            "{key}"
        );
    }
}

fn events(output: &str) -> Vec<Value> {
    output
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).expect("--output=json prints JSON lines"))
        .collect()
}

fn error_event(output: &str) -> Option<Value> {
    events(output)
        .into_iter()
        .find(|event| event["event"] == "error")
}

fn finished(output: &str) -> Option<(Value, Value)> {
    events(output)
        .into_iter()
        .find(|event| event["event"] == "command_finished")
        .map(|event| {
            (
                event["exit_code"].clone(),
                event["results_complete"].clone(),
            )
        })
}

#[test]
fn consumer_dependency_sets_audit_and_reject_edit() {
    for (key, set, family) in [
        ("DX_SETS_SECURITY", "pypi-frontend", "pypi"),
        ("DX_SETS_SECURITY_NPM", "web", "npm"),
        ("DX_SETS_SECURITY_RUBY", "gems", "rubygems"),
        ("DX_SETS_SECURITY_CARGO", "crates", "cargo"),
        ("DX_SETS_SECURITY_CPAN", "cpan_deps", "cpan"),
        ("DX_SETS_SECURITY_SWIFTPM", "swiftpm", "swifturl"),
        ("DX_SETS_SECURITY_COMPOSER", "vendor", "packagist"),
    ] {
        let error = error_event(&read(key).unwrap()).unwrap();
        assert_eq!(
            (&error["code"], &error["message"]),
            (
                &"offline_required".into(),
                &format!(
                    "audit security: failed to assess {set}: offline_required: no advisory data on disk for {set}: no {family} advisories under .dx/local/advisory (run once without --offline to download it)"
                )
                .into()
            ),
            "{key}"
        );
    }
    let license = read("DX_SETS_LICENSE").unwrap();
    let notices: Vec<Value> = events(&license)
        .into_iter()
        .filter(|event| event["event"] == "notice")
        .map(|event| event["code"].clone())
        .collect();
    assert_eq!(
        notices,
        ["audit_license_clean"],
        "license passes with no packages: {license}"
    );
    assert_eq!(
        finished(&license),
        Some((0.into(), true.into())),
        "{license}"
    );
    for (key, code, message, exit) in [
        (
            "DX_SETS_EDIT",
            "invalid_arguments",
            "update needs one package, not a whole set: \"pypi-frontend\" selects the set; use `pypi-frontend:<package> <version>`",
            2i32,
        ),
        (
            "DX_SETS_UPDATE_RUBY",
            "offline_required",
            "failed to check gems: offline_required: cannot update gems without network (re-run without --offline once connected)",
            1i32,
        ),
        (
            "DX_SETS_EDIT_PINNED",
            "update_widen_failed",
            "update pending: gems:rack 1.0 is not declared in apps/rb/Gemfile (run `dx update gems:rack 1.0 --apply`)",
            1i32,
        ),
        (
            "DX_SETS_EDIT_CARGO",
            "update_widen_failed",
            "update pending: crates:serde 2.0.0 is not declared in apps/rs/Cargo.toml (run `dx update crates:serde 2.0.0 --apply`)",
            1i32,
        ),
        (
            "DX_SETS_EDIT_CARGO_HUB",
            "update_set_unsupported",
            "cannot check crates: dependency set \"crates\" cannot resolve cargo hub \"crates\": MODULE.bazel must list \"crates\" in use_repo of the crate extension",
            1i32,
        ),
        (
            "DX_SETS_EDIT_COMPOSER",
            "update_widen_failed",
            "failed to add vendor:acme/other: unsupported manifest shape in apps/php/composer.json: expected exact semver (nothing added)",
            1i32,
        ),
        (
            "DX_SETS_EDIT_OPAM",
            "update_widen_failed",
            "failed to add ocaml_app:lwt: unsupported manifest shape in apps/ml/ocaml_app.opam: expected exact semver (nothing added)",
            1i32,
        ),
        (
            "DX_SETS_BAD_KIND",
            "invalid_arguments",
            "cannot read dependency sets from MODULE.bazel: npm.npm_translate_lock at line 3 needs literal arguments",
            2i32,
        ),
    ] {
        let output = read(key).unwrap();
        let error = error_event(&output).unwrap();
        assert_eq!(
            (&error["code"], &error["message"]),
            (&code.into(), &message.into()),
            "{key}: {output}"
        );
        assert_eq!(
            finished(&output).map(|(exit_code, _)| exit_code),
            Some(exit.into()),
            "{key}: {output}"
        );
    }
}

fn wrote(output: &str) -> BTreeSet<&str> {
    output
        .lines()
        .filter_map(|line| line.strip_prefix("wrote "))
        .collect()
}

fn exits(output: &str) -> Vec<&str> {
    output
        .lines()
        .filter_map(|line| line.strip_prefix("exit="))
        .collect()
}

#[test]
fn consumer_init_writes_what_check_plans_and_rechecks_clean() {
    let check = read("DX_INIT_CHECK").unwrap();
    let planned: BTreeSet<&str> = check
        .lines()
        .filter_map(|line| line.strip_prefix("    "))
        .collect();
    assert_eq!(
        (
            check.lines().next().map(str::to_owned),
            check.lines().rev().nth(1),
            exits(&check)
        ),
        (
            Some(format!("would create {} files:", planned.len())),
            Some("run `dx init --apply` to create them"),
            vec!["1"]
        ),
        "{check}"
    );
    let dir_apply = read("DX_INIT_DIR_APPLY").unwrap();
    let in_dir: BTreeSet<String> = planned
        .iter()
        .map(|path| format!("myproj/{path}"))
        .collect();
    assert_eq!(
        (
            wrote(&dir_apply)
                .into_iter()
                .map(str::to_owned)
                .collect::<BTreeSet<_>>(),
            exits(&dir_apply)
        ),
        (in_dir, vec!["0"]),
        "a new directory gets every planned file: {dir_apply}"
    );
    let reapply = read("DX_INIT_DIR_REAPPLY").unwrap();
    assert_eq!(
        (wrote(&reapply), exits(&reapply)),
        (BTreeSet::new(), vec!["0"]),
        "re-apply into the initialised directory writes nothing: {reapply}"
    );
    let apply = read("DX_INIT_APPLY").unwrap();
    let kept: BTreeSet<&str> = planned
        .iter()
        .copied()
        .filter(|path| !matches!(*path, "MODULE.bazel" | ".bazelversion"))
        .collect();
    assert_eq!(
        (wrote(&apply), exits(&apply)),
        (kept, vec!["0"]),
        "a tree with its own MODULE.bazel keeps it and its Bazel version: {apply}"
    );
    assert_eq!(
        read("DX_SCAFFOLD_MODULE").unwrap(),
        format!(
            "# dx: yours; dx adds its missing lines\nmodule(name = \"myproj\")\n\nbazel_dep(name = \"rules_dx\", version = \"{}\")\n",
            release()
        )
    );
    let bazelversion = read("DX_SCAFFOLD_BAZELVERSION").unwrap();
    assert_eq!(
        bazelversion
            .lines()
            .filter(|line| !line.trim().is_empty())
            .count(),
        1,
        "a new directory pins one Bazel version: {bazelversion}"
    );
    let outputs: Vec<(&str, String)> = [("DX_INIT_CLEAN", "clean"), ("DX_INIT_BAD", "bad")]
        .into_iter()
        .map(|(key, name)| (name, read(key).unwrap()))
        .collect();
    let lines: Vec<(&str, Vec<&str>)> = outputs
        .iter()
        .map(|(name, output)| (*name, output.lines().collect()))
        .collect();
    assert_eq!(
        lines,
        [
            ("clean", vec!["init current: mine", "exit=0"]),
            (
                "bad",
                vec![
                    "dx: invalid directory for dx init: \"../evil\": directories stay inside the current directory (no empty, '.' or '..' segments)",
                    "exit=2"
                ]
            ),
        ]
    );
}

#[test]
fn consumer_dependency_set_fixtures_fail_closed() {
    for (key, message) in [
        (
            "DX_SETS_NOLOCK",
            "audit license: failed to assess pypi-frontend: could not read apps/frontend/uv.lock: no such file",
        ),
        (
            "DX_SETS_SECURITY_LUAROCKS",
            "audit security: failed to assess rocks: no advisory backend for LuaRocks rocks; OSV defines no LuaRocks ecosystem (https://ossf.github.io/osv-schema/); accept it with an [[uncovered]] entry in security.toml; no advisory coverage for rocks",
        ),
    ] {
        let output = read(key).unwrap();
        let error = error_event(&output).unwrap();
        assert_eq!(
            (&error["code"], &error["message"]),
            (&"audit_failed".into(), &message.into()),
            "{key}"
        );
        assert_eq!(
            finished(&output),
            Some((1.into(), false.into())),
            "{key}: {output}"
        );
    }
}
