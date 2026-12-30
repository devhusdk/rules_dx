use dx_error::code::ErrorCode;
use serde_json::{Value, json};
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

fn launch_error_of_a_missing_program() -> std::io::Error {
    let error = std::process::Command::new("dx-no-such-program")
        .spawn()
        .expect_err("dx-no-such-program must not exist");
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound, "{error}");
    error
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
    let rows: Vec<(&str, &str, &str)> = status_rows(&status)
        .into_iter()
        .filter(|row| row.0 == "module")
        .collect();
    let detail = format!("available: rules_dx {release} matches dx {release}");
    assert_eq!(rows, [("module", "ok", detail.as_str())], "{status}");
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
    let unselected = check(
        "tools",
        "warning",
        "unknown: no managed environment is selected in .cache/dx/setups/current",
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
            ],
            "available",
        ),
        (
            "DX_STATUS_UNSELECTED",
            0i32,
            None,
            vec![module_ok.clone(), unselected.clone()],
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
                    &format!(
                        "unavailable: MODULE.bazel declares rules_dx \"9.9.9\", dx is {release}"
                    ),
                    &format!("dx upgrade --to {release}"),
                ),
                unselected.clone(),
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
            ],
            "unknown",
        ),
        (
            "DX_STATUS_MISSING_TOOL",
            1i32,
            failed("tools"),
            vec![module_ok.clone(), unavailable(missing)],
            "unavailable",
        ),
        (
            "DX_STATUS_CORRUPT_TOOL",
            1i32,
            failed("tools"),
            vec![module_ok, unavailable("tool is not a managed link")],
            "unavailable",
        ),
    ];
    for (key, exit, error, checks, tools) in cases {
        let run = status_run(key).unwrap();
        let actual_checks: Vec<Check> = ["module", "tools"]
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
        let next = run
            .error()
            .and_then(|event| event["next"].as_str())
            .unwrap_or_default();
        let stderr = error
            .as_ref()
            .map(|error| {
                format!(
                    "dx: {error}\n{}\nnext: {next}\n",
                    ErrorCode::StatusCheckFailed.explanation()
                )
            })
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
                    "audit security: failed to assess {set}: no advisory data on disk for {set}: no {family} advisories under .cache/dx/advisory (run once without --offline to download it)"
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
        "license passes when every package has a license: {license}"
    );
    assert_eq!(
        finished(&license),
        Some((0.into(), true.into())),
        "{license}"
    );
    let not_found = launch_error_of_a_missing_program();
    let opam = format!(
        "failed to refresh ocaml_app:lwt: failed to launch `bazel run @rules_dx//ocaml/private/tools/lock`: {not_found} (add kept in apps/ml/ocaml_app.opam; run `dx update --apply ocaml_app:lwt` to lock it)"
    );
    let composer = format!(
        "failed to refresh vendor:acme/other: failed to launch `bazel run @rules_dx//php/private/tools/lock`: {not_found} (add kept in apps/php/composer.json; run `dx update --apply vendor:acme/other` to lock it)"
    );
    for (key, code, message, exit) in [
        (
            "DX_SETS_EDIT",
            "invalid_arguments",
            "give one package, not a whole set: \"pypi-frontend\" selects the set; use `pypi-frontend:<package>`",
            2i32,
        ),
        (
            "DX_SETS_UPDATE_RUBY",
            "offline_required",
            "failed to check gems: cannot update gems without network (re-run without --offline once connected)",
            1i32,
        ),
        (
            "DX_SETS_EDIT_PINNED",
            "update_widen_failed",
            "failed to widen gems:rack: no declared requirement for \"rack\" in apps/rb/Gemfile (nothing widened)",
            1i32,
        ),
        (
            "DX_SETS_EDIT_CARGO",
            "update_widen_failed",
            "failed to widen crates:serde: no declared requirement for \"serde\" in any manifest of set crates (nothing widened)",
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
            "update_failed",
            composer.as_str(),
            1i32,
        ),
        ("DX_SETS_EDIT_OPAM", "update_failed", opam.as_str(), 1i32),
        (
            "DX_SETS_BAD_KIND",
            "invalid_config",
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
    let (patches, scaffold): (BTreeSet<String>, BTreeSet<String>) = wrote(&dir_apply)
        .into_iter()
        .map(str::to_owned)
        .partition(|path| path.starts_with("myproj/third_party/rules_dx/"));
    assert!(
        patches.contains("myproj/third_party/rules_dx/rules_dx.MODULE.bazel"),
        "--no-generate still writes the patches rules_dx needs: {dir_apply}"
    );
    assert_eq!(
        (scaffold, exits(&dir_apply)),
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
    let only_in_a_new_directory = BTreeSet::from([
        "MODULE.bazel",
        "djlint.toml",
        ".cache/dx/config/taplo/base.toml",
        ".cache/dx/config/tombi/base.toml",
    ]);
    let kept: BTreeSet<&str> = planned
        .difference(&only_in_a_new_directory)
        .copied()
        .collect();
    assert_eq!(
        (wrote(&apply), exits(&apply)),
        (kept, vec!["0"]),
        "a tree with its own MODULE.bazel keeps it and gets no template config: {apply}"
    );
    assert_eq!(
        read("DX_SCAFFOLD_MODULE").unwrap(),
        format!(
            "# dx: yours; dx adds its missing lines\nmodule(name = \"myproj\")\n\nbazel_dep(name = \"rules_dx\", version = \"{}\")\n\ninclude(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\n\ndx_licenses = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_licenses\")\ndx_licenses.accept(\n    ids = [\"visual-studio-build-tools\"],\n    terms_sha256 = {{\"visual-studio-build-tools\": \"3a6b4f656ef527d164dc7d0ba1410752c1d147f2c430c1f59ddc86cc16d3a64f\"}},\n)\n",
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
fn a_consumer_set_without_its_lock_fails() {
    let output = read("DX_SETS_NOLOCK").unwrap();
    let error = error_event(&output).unwrap();
    assert_eq!(
        (&error["code"], &error["message"]),
        (
            &"audit_failed".into(),
            &"audit license: failed to assess pypi-frontend: could not read apps/frontend/uv.lock: no such file".into()
        ),
        "{output}"
    );
    assert_eq!(
        finished(&output),
        Some((1.into(), false.into())),
        "{output}"
    );
}

#[test]
fn a_consumer_set_without_advisories_is_named_as_not_checked() {
    let output = read("DX_SETS_SECURITY_LUAROCKS").unwrap();
    let notices: Vec<Value> = events(&output)
        .into_iter()
        .filter(|event| event["event"] == "notice")
        .map(|event| json!([event["code"], event["message"]]))
        .collect();
    assert_eq!(
        notices,
        [json!([
            "audit_not_checked",
            "no findings; not checked: luarocks, 1 package"
        ])],
        "{output}"
    );
    assert_eq!(finished(&output), Some((0.into(), true.into())), "{output}");
}
