use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_adopt::SourceTree;
use dx_plan::plan::quality::{QUALITY_COMMANDS, plan_shared_build};
use dx_plan::plan::{Consumer, Selection};
use dx_plan::resolve::ResolvedScope;
use dx_process::Scope;
use dx_process_core::{capture, lifecycle};

use crate::generate::write_workspace;
use crate::report::{Report, Setup};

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
        write_workspace(&workspace, &self.rules_dx, setup.targets, setup.mix)?;
        let mut options = setup.bazel_options.clone();
        options.push(format!(
            "--memory_profile={}",
            root.join("memory").display()
        ));
        let mut argv = plan(&workspace, &output_base, &bep, &options)?;
        argv.insert(0, format!("--host_jvm_args=-Xmx{}m", setup.heap_mb));
        let startup = argv
            .iter()
            .take_while(|option| option.starts_with("--"))
            .count();
        let bazel = |options: &[String]| {
            let mut command = Command::new(&self.bazel);
            let _configured: &mut Command = command.args(options).current_dir(&workspace);
            command
        };
        let built = lifecycle::run_command_streamed(&bazel(&argv))
            .map_err(|error| format!("bazel cannot start: {error}"));
        argv.truncate(startup);
        argv.push("shutdown".to_owned());
        let stopped = lifecycle::run_command_streamed(&bazel(&argv))
            .map_err(|error| format!("bazel cannot stop: {error}"));
        match built?.code() {
            Some(0) => {}
            Some(code) => {
                return Err(format!(
                    "bazel exited with {code}, so the numbers would be incomplete"
                ));
            }
            None => return Err("bazel was stopped by a signal".to_owned()),
        }
        if stopped?.code() != Some(0) {
            return Err("bazel shutdown failed".to_owned());
        }
        let events = File::open(&bep).map_err(|error| format!("cannot read the events: {error}"))?;
        let metrics = dx_bep::collect_run_metrics(BufReader::new(events));
        let totals = metrics.totals.ok_or("Bazel reported no metrics")?;
        Ok(Report {
            commit,
            setup,
            configured_targets: totals
                .configured_targets
                .ok_or("Bazel reported no configured targets")?,
            actions: metrics.actions.ok_or("Bazel reported no actions")?.created,
            repositories: outside_repos::count_repos(&output_base.join("external")),
            peak_heap_bytes: totals
                .peak_heap_bytes
                .ok_or("Bazel reported no peak heap")?,
            wall_ms: totals.wall_ms.ok_or("Bazel reported no wall time")?,
        })
    }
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

fn plan(
    workspace: &Path,
    output_base: &Path,
    bep: &Path,
    bazel_options: &[String],
) -> Result<Vec<String>, String> {
    let targets = vec!["//...".to_owned()];
    let mut marks = dx_adopt::consumer_quality_marks(&SourceTree::settled(workspace), &targets)
        .map_err(|error| error.to_string())?
        .found;
    marks.extend(dx_families::rule_kind_marks());
    let resolved = ResolvedScope {
        excluded: Vec::new(),
        kept: Vec::new(),
        scope: Scope::Labels(targets.clone()),
        targets,
    };
    let mut argv = plan_shared_build(
        &QUALITY_COMMANDS,
        &resolved,
        bazel_options,
        bep.to_str().ok_or("the scratch directory needs a UTF-8 path")?,
        &[format!("--output_base={}", output_base.display())],
        Selection {
            consumer: Some(Consumer { extensions: &marks }),
            ..Selection::default()
        },
    )
    .map_err(|error| error.to_string())?
    .argv;
    let _bazel = argv.remove(0);
    Ok(argv)
}

#[cfg(test)]
mod tests {
    use super::Runner;
    use crate::generate::Mix;
    use crate::report::{Report, Setup};
    use dx_testing::{shell_script, write};
    use std::fs;
    use std::path::Path;

    const BAZEL: &str = r#"dir=${0%/*}
echo "$*" >> "$dir/calls"
for arg in "$@"; do
  case "$arg" in
    --output_base=*) base=${arg#*=} ;;
    --build_event_binary_file=*) bep=${arg#*=} ;;
    shutdown) exit 0 ;;
  esac
done
[ -f MODULE.bazel ] || exit 90
mkdir -p "$base/external/rules_a" "$base/external/rules_b"
: > "$base/external/@rules_a.marker"
cat "$dir/events" > "$bep"
exit "$(cat "$dir/code")"
"#;

    const METRICS: &str = r#"{"id":{"buildMetrics":{}},"buildMetrics":{"actionSummary":{"actionsCreated":"12"},"targetMetrics":{"targetsConfigured":"34"},"memoryMetrics":{"peakPostGcHeapSize":"56"},"timingMetrics":{"wallTimeInMs":"78"}},"lastMessage":true}"#;

    struct Outcome {
        calls: Vec<String>,
        commit: String,
        left: usize,
        result: Result<Report, String>,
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

    fn run(events: &str, code: &str) -> Outcome {
        let (_scratch, work) = dx_testing::canonical_tempdir("check_scale");
        let rules_dx = work.join("rules_dx");
        write(&rules_dx.join(".bazelversion"), "1.2.3\n");
        dx_test_git::init_main(&rules_dx, &work);
        dx_test_git::commit_all(&rules_dx, &work, "rules");
        let tools = work.join("bin");
        shell_script(&tools.join("bazel"), BAZEL);
        write(&tools.join("code"), code);
        fs::write(
            tools.join("events"),
            dx_bep_testing::encode_stream(events).expect("events"),
        )
        .expect("write the events");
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
        }
    }

    #[test]
    fn a_run_reports_what_bazel_measured_and_leaves_nothing() {
        let outcome = run(METRICS, "0");
        assert_eq!(
            outcome.result,
            Ok(Report {
                commit: outcome.commit,
                setup: setup(),
                configured_targets: 34,
                actions: 12,
                repositories: 2,
                peak_heap_bytes: 56,
                wall_ms: 78,
            })
        );
        assert_eq!(outcome.left, 0);
        let [build, shutdown] = outcome.calls.as_slice() else {
            panic!("{:?}", outcome.calls);
        };
        let (startup, options) = build.split_once(" build ").expect("a build");
        assert!(startup.contains("--host_jvm_args=-Xmx4096m"), "{startup}");
        assert_eq!(shutdown, &format!("{startup} shutdown"));
        for wanted in ["--aspects=", "--nobuild", "--memory_profile=", "//..."] {
            assert!(options.contains(wanted), "{wanted}: {options}");
        }
    }

    #[test]
    fn a_run_without_full_numbers_fails_and_still_stops_bazel() {
        for (events, code) in [
            (METRICS, "1"),
            ("", "0"),
            (r#"{"id":{"buildMetrics":{}},"buildMetrics":{}}"#, "0"),
        ] {
            let outcome = run(events, code);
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
