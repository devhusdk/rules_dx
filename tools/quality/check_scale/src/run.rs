use core::time::Duration;
use std::fs::{self, File};
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_adopt::SourceTree;
use dx_plan::plan::quality::{QUALITY_COMMANDS, plan_shared_build};
use dx_plan::plan::{Consumer, Selection};
use dx_plan::resolve::{QueryResult, QueryRunner, ResolvedScope, ScopedSources, exclude_inert};
use dx_process::{Scope, WORKFLOW_STARTUP_OPTS};
use dx_process_core::{capture, lifecycle};

use crate::generate::{Edit, edits, write_workspace};
use crate::report::{Edited, Numbers, Phases, Report, Setup};

const QUERY_TIMEOUT: Duration = Duration::from_secs(3600);

pub(crate) struct Runner {
    pub bazel: PathBuf,
    pub rules_dx: PathBuf,
    pub scratch: PathBuf,
}

impl Runner {
    pub(crate) fn run(&self, setup: Setup) -> Result<Report, String> {
        let root = tempfile::Builder::new()
            .prefix("check-scale-")
            .tempdir_in(&self.scratch)
            .map_err(|error| format!("cannot write below {}: {error}", self.scratch.display()))?
            .keep();
        let result = self.measure(setup, &root);
        if dx_process::remove_tree(&root) {
            result
        } else {
            Err(format!("cannot remove {}", root.display()))
        }
    }

    fn measure(&self, setup: Setup, root: &Path) -> Result<Report, String> {
        let workspace = root.join("workspace");
        let output_base = root.join("output_base");
        let bep = root.join("build.bep");
        let commit = commit(&self.rules_dx)?;
        let edits = edits(setup.targets, setup.mix)
            .ok_or("the workspace is too small: no package has a dependent")?;
        write_workspace(&workspace, &self.rules_dx, setup.targets, setup.mix)?;
        dx_plan::plan::set_pattern_dir(root);
        let startup = [
            format!("--host_jvm_args=-Xmx{}m", setup.heap_mb),
            format!("--output_base={}", output_base.display()),
        ];
        let mut options = setup.bazel_options.clone();
        options.push(format!(
            "--memory_profile={}",
            root.join("memory").display()
        ));
        let measured = self
            .plan(&workspace, &startup, &bep, &options)
            .and_then(|argv| {
                let build = || {
                    self.bazel(&argv, &workspace)?;
                    numbers(&bep, &output_base)
                };
                let edit = |edit: &Edit| {
                    fs::write(workspace.join(&edit.file), &edit.text)
                        .map_err(|error| format!("cannot edit {}: {error}", edit.file))?;
                    build()
                };
                let cold = build()?;
                let warm = build()?;
                let reran = warm.executed_actions.saturating_add(warm.cache_hits);
                if reran > 0 {
                    return Err(format!(
                        "a build without a change ran {reran} actions again"
                    ));
                }
                Ok(Phases {
                    cold,
                    warm,
                    leaf_edit: edit(&edits.leaf)?,
                    hub_edit: edit(&edits.hub)?,
                })
            });
        let shutdown = WORKFLOW_STARTUP_OPTS
            .iter()
            .map(|&option| option.to_owned())
            .chain(startup)
            .chain(["shutdown".to_owned()]);
        let stopped = self.bazel(&shutdown.collect::<Vec<_>>(), &workspace);
        let phases = measured?;
        stopped?;
        let edited = |edit: Edit| Edited {
            dependents: edit.dependents,
            file: edit.file,
        };
        Ok(Report {
            commit,
            setup,
            hub: edited(edits.hub),
            leaf: edited(edits.leaf),
            phases,
        })
    }

    fn bazel(&self, args: &[String], workspace: &Path) -> Result<(), String> {
        let ended = lifecycle::run_command_streamed(
            Command::new(&self.bazel).args(args).current_dir(workspace),
        )
        .map_err(|error| format!("bazel cannot start: {error}"))?;
        match ended.code() {
            Some(0) => Ok(()),
            Some(code) => Err(format!(
                "bazel exited with {code}, so the numbers would be incomplete"
            )),
            None => Err("bazel was stopped by a signal".to_owned()),
        }
    }

    fn plan(
        &self,
        workspace: &Path,
        startup: &[String],
        bep: &Path,
        bazel_options: &[String],
    ) -> Result<Vec<String>, String> {
        let targets = vec!["//...".to_owned()];
        let widened = ScopedSources::default()
            .widen(&targets, workspace, self, startup)
            .map_err(|error| error.to_string())?;
        let mut marks =
            dx_adopt::consumer_quality_marks(&SourceTree::settled(workspace), &widened.scopes)
                .map_err(|error| error.to_string())?
                .found;
        marks.extend(widened.rule_kind_marks());
        let resolved = ResolvedScope {
            excluded: Vec::new(),
            kept: Vec::new(),
            scope: Scope::Labels(targets.clone()),
            targets,
        };
        let mut checks = Vec::new();
        for command in QUALITY_COMMANDS {
            let selected = widened
                .checks
                .select(&resolved, &[], command)
                .map_err(|error| error.to_string())?;
            checks.extend(selected.labels());
        }
        let mut argv = plan_shared_build(
            &QUALITY_COMMANDS,
            &exclude_inert(resolved, &widened.inert),
            bazel_options,
            bep.to_str()
                .ok_or("the scratch directory needs a UTF-8 path")?,
            startup,
            Selection {
                checks: &checks,
                consumer: Some(Consumer { extensions: &marks }),
                ..Selection::default()
            },
        )
        .map_err(|error| error.to_string())?
        .argv;
        let _bazel = argv.remove(0);
        Ok(argv)
    }
}

impl QueryRunner for Runner {
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        let ran = capture::run_captured(
            Command::new(&self.bazel)
                .args(argv.iter().skip(1))
                .current_dir(cwd),
            QUERY_TIMEOUT,
        )
        .map_err(io::Error::other)?;
        Ok(QueryResult {
            code: ran.code,
            stderr: ran.stderr,
            stdout: ran.stdout,
        })
    }
}

fn numbers(bep: &Path, output_base: &Path) -> Result<Numbers, String> {
    let events = File::open(bep).map_err(|error| format!("cannot read the events: {error}"))?;
    let metrics = dx_bep::collect_run_metrics(BufReader::new(events));
    fs::remove_file(bep).map_err(|error| format!("cannot remove the events: {error}"))?;
    let totals = metrics.totals.ok_or("Bazel reported no metrics")?;
    let actions = metrics.actions.ok_or("Bazel reported no actions")?;
    Ok(Numbers {
        configured_targets: totals
            .configured_targets_without_aspects
            .ok_or("Bazel reported no configured targets")?,
        configured_targets_and_aspects: totals
            .configured_targets
            .ok_or("Bazel reported no configured targets and aspects")?,
        actions: actions.created,
        executed_actions: actions.executed,
        cache_hits: actions
            .disk_cache_hits
            .saturating_add(actions.remote_cache_hits),
        repositories: outside_repos::count_repos(&output_base.join("external"))?,
        peak_heap_bytes: totals
            .peak_heap_bytes
            .ok_or("Bazel reported no peak heap")?,
        wall_ms: totals.wall_ms.ok_or("Bazel reported no wall time")?,
    })
}

fn commit(rules_dx: &Path) -> Result<String, String> {
    let described = capture::run_git(
        rules_dx,
        &[
            "describe",
            "--always",
            "--dirty",
            "--abbrev=40",
            "--exclude=*",
        ],
    )
    .map_err(|error| format!("cannot name the rules_dx commit: {error}"))?;
    Ok(String::from_utf8_lossy(&described).trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::Runner;
    use crate::generate::{Mix, edits, sources};
    use crate::report::{Numbers, Report, Setup};
    use alloc::collections::BTreeMap;
    use dx_testing::{shell_script, write};
    use std::fs;
    use std::path::Path;

    const BAZEL: &str = r#"dir=${0%/*}
echo "$*" >> "$dir/calls"
for arg in "$@"; do
  case "$arg" in
    --output_base=*) base=${arg#*=} ;;
    --build_event_binary_file=*) bep=${arg#*=} ;;
    query) cat "$dir/rules"; exit 0 ;;
    shutdown) exit 0 ;;
  esac
done
[ -f MODULE.bazel ] || exit 90
mkdir -p "$base/external/rules_a" "$base/external/rules_b"
: > "$base/external/@rules_a.marker"
build=$(($(ls "$dir" | grep -c '^seen') + 1))
cat group*/*/value.* > "$dir/seen$build"
[ ! -f "$bep" ] || exit 91
cat "$dir/events$build" > "$bep"
exit "$(cat "$dir/code")"
"#;

    const RULES: &str = r#"{"type":"RULE","rule":{"name":"//a:a","ruleClass":"go_library","attribute":[{"name":"tags","type":"STRING_LIST","stringListValue":["dx-has-checks","no-format","no-typecheck"]}]}}
{"type":"RULE","rule":{"name":"//a:a.lint","ruleClass":"check","attribute":[{"name":"tags","type":"STRING_LIST","stringListValue":["dx-check","dx-lint","manual"]},{"name":"owner","type":"STRING","stringValue":"a"},{"name":"target","type":"LABEL","stringValue":"//a:a_upstream"}]}}
"#;

    fn metrics(created: u64, executed: u64, cached: u64) -> String {
        format!(
            r#"{{"id":{{"buildMetrics":{{}}}},"buildMetrics":{{"actionSummary":{{"actionsCreated":"{created}","runnerCount":[{{"name":"internal","count":1}},{{"name":"disk cache hit","count":{cached}}},{{"name":"linux-sandbox","count":{executed}}}]}},"targetMetrics":{{"targetsConfigured":"34","targetsConfiguredNotIncludingAspects":"21"}},"memoryMetrics":{{"peakPostGcHeapSize":"56"}},"timingMetrics":{{"wallTimeInMs":"78"}}}},"lastMessage":true}}"#
        )
    }

    fn phases() -> [String; 4] {
        [
            metrics(12, 9, 2),
            metrics(0, 0, 0),
            metrics(0, 3, 0),
            metrics(0, 6, 1),
        ]
    }

    const fn numbers(actions: u64, executed_actions: u64, cache_hits: u64) -> Numbers {
        Numbers {
            configured_targets: 21,
            configured_targets_and_aspects: 34,
            actions,
            executed_actions,
            cache_hits,
            repositories: 2,
            peak_heap_bytes: 56,
            wall_ms: 78,
        }
    }

    struct Outcome {
        calls: Vec<String>,
        commit: String,
        left: usize,
        result: Result<Report, String>,
        seen: Vec<String>,
    }

    fn setup() -> Setup {
        Setup {
            targets: 10,
            mix: Mix::Go,
            heap_mb: 4096,
            bazel_options: vec!["--nobuild".to_owned()],
        }
    }

    fn entries(dir: &Path) -> usize {
        fs::read_dir(dir).expect("list the scratch").count()
    }

    fn run(events: &[String; 4], code: &str) -> Outcome {
        let (_scratch, work) = dx_testing::canonical_tempdir("check_scale");
        let rules_dx = work.join("rules_dx");
        write(&rules_dx.join(".bazelversion"), "1.2.3\n");
        dx_test_git::init_main(&rules_dx, &work);
        dx_test_git::commit_all(&rules_dx, &work, "rules");
        let tools = work.join("bin");
        shell_script(&tools.join("bazel"), BAZEL);
        write(&tools.join("code"), code);
        write(&tools.join("rules"), RULES);
        for (build, text) in (1..).zip(events) {
            fs::write(
                tools.join(format!("events{build}")),
                dx_bep_testing::encode_stream(text).expect("events"),
            )
            .expect("write the events");
        }
        let scratch = work.join("scratch");
        fs::create_dir_all(&scratch).expect("create the scratch");
        let result = Runner {
            bazel: tools.join("bazel"),
            rules_dx: rules_dx.clone(),
            scratch: scratch.clone(),
        }
        .run(setup());
        Outcome {
            calls: fs::read_to_string(tools.join("calls"))
                .expect("bazel ran")
                .lines()
                .map(str::to_owned)
                .collect(),
            commit: dx_test_git::git_ok(&rules_dx, &work, &["rev-parse", "HEAD"]),
            left: entries(&scratch),
            result,
            seen: (1..=4)
                .map_while(|build| fs::read_to_string(tools.join(format!("seen{build}"))).ok())
                .collect(),
        }
    }

    fn values(files: &BTreeMap<String, String>) -> String {
        files
            .iter()
            .filter(|(path, _)| path.ends_with("/value.go"))
            .map(|(_, text)| text.as_str())
            .collect()
    }

    #[test]
    fn a_run_reports_what_bazel_measured_and_leaves_nothing() {
        let outcome = run(&phases(), "0");
        let report = outcome.result.expect("a report");
        assert_eq!(report.commit, outcome.commit);
        assert_eq!(report.setup, setup());
        assert_eq!(report.phases.cold, numbers(12, 9, 2));
        assert_eq!(report.phases.warm, numbers(0, 0, 0));
        assert_eq!(report.phases.leaf_edit, numbers(0, 3, 0));
        assert_eq!(report.phases.hub_edit, numbers(0, 6, 1));
        let edits = edits(setup().targets, setup().mix).expect("edits");
        let mut files = sources(setup().targets, setup().mix);
        let mut seen = vec![values(&files), values(&files)];
        for (edited, edit) in [(report.leaf, edits.leaf), (report.hub, edits.hub)] {
            assert_eq!(
                (&edited.file, edited.dependents),
                (&edit.file, edit.dependents)
            );
            let _before = files.insert(edit.file, edit.text).expect("a known file");
            seen.push(values(&files));
        }
        assert_eq!(outcome.seen, seen);
        assert_eq!(outcome.left, 0);
        let [query, build, again @ .., shutdown] = outcome.calls.as_slice() else {
            panic!("{:?}", outcome.calls);
        };
        assert_eq!(again, [build.clone(), build.clone(), build.clone()]);
        let (startup, options) = build.split_once(" build ").expect("a build");
        assert!(startup.contains("--host_jvm_args=-Xmx4096m"), "{startup}");
        let heap_and_base = startup
            .find("--host_jvm_args=")
            .and_then(|start| startup.get(start..))
            .expect("the heap");
        assert!(heap_and_base.contains(" --output_base="), "{startup}");
        assert!(
            query.contains(&format!("{heap_and_base} query ")),
            "{query}"
        );
        assert_eq!(shutdown, &format!("{startup} shutdown"));
        for wanted in [
            "--aspects=",
            "--nobuild",
            "--memory_profile=",
            "//...",
            "//a:a.lint",
        ] {
            assert!(options.contains(wanted), "{wanted}: {options}");
        }
    }

    #[test]
    fn a_run_with_missing_numbers_or_a_busy_warm_build_fails_and_still_stops_bazel() {
        let empty = r#"{"id":{"buildMetrics":{}},"buildMetrics":{}}"#;
        for (build, text, code) in [
            (0, metrics(12, 9, 2), "1"),
            (0, String::new(), "0"),
            (3, empty.to_owned(), "0"),
            (1, metrics(0, 1, 0), "0"),
            (1, metrics(0, 0, 1), "0"),
        ] {
            let mut events = phases();
            events[build] = text;
            let outcome = run(&events, code);
            let _message = outcome.result.unwrap_err();
            assert_eq!(outcome.left, 0);
            assert!(
                outcome
                    .calls
                    .last()
                    .is_some_and(|call| call.ends_with(" shutdown")),
                "{:?}",
                outcome.calls
            );
        }
    }
}
