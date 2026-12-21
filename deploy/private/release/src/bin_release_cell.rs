#![deny(clippy::indexing_slicing, clippy::string_slice)]

use dx_release_tools::ReleaseError;
use dx_release_tools::cell::{self, CellRecord, Verdict};

const CELL_TIMEOUT: core::time::Duration = core::time::Duration::from_mins(30);

struct CommandRunner;

impl cell::Runner for CommandRunner {
    fn run(
        &self,
        program: &std::path::Path,
        args: &[&str],
        cwd: &std::path::Path,
    ) -> cell::RunOutput {
        let mut command = std::process::Command::new(program);
        let _unused = command.args(args).current_dir(cwd);
        match dx_process_core::capture::run_captured(&mut command, CELL_TIMEOUT) {
            Ok(out) => cell::RunOutput::new(
                out.success(),
                out.stdout_text(),
                String::from_utf8_lossy(&out.stderr).into_owned(),
            ),
            Err(error) => cell::RunOutput::new(false, String::new(), error.to_string()),
        }
    }
}

fn qualify_outcome(record: &CellRecord) -> (i32, String) {
    let failed: Vec<String> = record
        .checks
        .iter()
        .filter(|check| check.verdict != Verdict::Ok)
        .map(|check| format!("{} {:?}: {}", check.name, check.verdict, check.detail))
        .collect();
    if record.result == Verdict::Ok {
        return (0, format!("release_cell: {} qualified\n", record.cell));
    }
    (
        1,
        format!(
            "release_cell: {} not qualified\n{}\n",
            record.cell,
            failed.join("\n")
        ),
    )
}

fn usage() -> i32 {
    eprintln!("usage: release_cell {}", cell::QUALIFY_USAGE);
    eprintln!("       release_cell {}", cell::VERIFY_USAGE);
    eprintln!("       release_cell {}", cell::VERSION_USAGE);
    1
}

fn run(argv: &[String]) -> i32 {
    let rest = argv.get(2..).unwrap_or(&[]);
    match argv.get(1).map(String::as_str) {
        Some("qualify") => match cell::qualify_main(rest, &CommandRunner) {
            Ok(record) => {
                let (code, text) = qualify_outcome(&record);
                eprint!("{text}");
                code
            }
            Err(error) => dx_release_tools::bin_error(ReleaseError::Cell(error)),
        },
        Some("verify") => match cell::verify_main(rest) {
            Ok((ok, text)) => {
                print!("{text}");
                i32::from(!ok)
            }
            Err(error) => dx_release_tools::bin_error(ReleaseError::Cell(error)),
        },
        Some("version") => match cell::version_main(rest, &CommandRunner) {
            Ok(version) => {
                println!("{version}");
                0
            }
            Err(error) => dx_release_tools::bin_error(ReleaseError::Cell(error)),
        },
        _ => usage(),
    }
}

fn main() {
    std::process::exit(run(&std::env::args().collect::<Vec<_>>()));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(result: Verdict) -> CellRecord {
        serde_json::from_value(serde_json::json!({
            "schema": cell::RECORD_SCHEMA,
            "cell": "dx-linux-x86_64",
            "archive": {"name": "dx-linux-x86_64.tar.gz", "sha256": "", "bytes": 0},
            "binary": {"sha256": "", "bytes": 0, "format": "elf", "machine": "x86_64", "abi": "gnu", "needed": []},
            "members": [],
            "sha": "", "version": "", "workflow_ref": "", "workflow_sha": "",
            "run_id": "", "job": "",
            "runner": {"os": "linux", "arch": "x86_64"},
            "checks": [
                {"name": "run", "verdict": "ok", "detail": ""},
                {"name": "consumer", "verdict": "skipped", "detail": "no --consumer"},
            ],
            "result": result,
        }))
        .expect("record")
    }

    #[test]
    fn qualify_outcome_exits_zero_only_when_qualified() {
        assert_eq!(
            qualify_outcome(&record(Verdict::Ok)),
            (0i32, "release_cell: dx-linux-x86_64 qualified\n".to_owned())
        );
        assert_eq!(
            qualify_outcome(&record(Verdict::Failed)),
            (
                1i32,
                "release_cell: dx-linux-x86_64 not qualified\nconsumer Skipped: no --consumer\n"
                    .to_owned()
            )
        );
    }

    fn argv(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn version_runs_the_executable_and_reads_its_version_line() {
        let scratch = dx_test_scratch::tempdir("release-cell-version");
        let dx = dx_testing::sidecar_tool(&scratch.path().join("dx"), "dx 1.2.3\n", "", 0);
        let broken = dx_testing::sidecar_tool(&scratch.path().join("broken"), "", "", 1);
        let absent = scratch.path().join("absent");
        for (exe, code) in [(&dx, 0), (&broken, 1), (&absent, 1)] {
            let exe = exe.to_str().expect("utf8");
            assert_eq!(
                run(&argv(&["release_cell", "version", "--exe", exe])),
                code,
                "{exe}"
            );
        }
    }

    #[test]
    fn qualify_and_verify_report_a_release_without_archives() {
        let scratch = dx_test_scratch::tempdir("release-cell-qualify");
        let matrix = std::env::var("DX_RELEASE_MATRIX").expect("DX_RELEASE_MATRIX");
        let cells: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&matrix).expect("matrix")).expect("json");
        let cell = cells["cells"][0]["name"].as_str().expect("cell name");
        let path = |name: &str| scratch.path().join(name).to_string_lossy().into_owned();
        let sha = "a".repeat(40);
        let qualify = argv(&[
            "release_cell",
            "qualify",
            "--matrix",
            &matrix,
            "--cell",
            cell,
            "--archive",
            &path("absent.tar.gz"),
            "--rebuild",
            &path("rebuild.tar.gz"),
            "--work",
            &path("work"),
            "--sha",
            &sha,
            "--version",
            "1.2.3",
            "--workflow-ref",
            "ref",
            "--workflow-sha",
            &sha,
            "--run-id",
            "1",
            "--job",
            "cell",
            "--out",
            &path("record.json"),
        ]);
        assert_eq!(run(&qualify), 1);
        assert!(scratch.path().join("record.json").is_file());
        let verify = argv(&[
            "release_cell",
            "verify",
            "--matrix",
            &matrix,
            "--records",
            &path("records"),
            "--archives",
            &path("archives"),
            "--sha",
            &sha,
            "--version",
            "1.2.3",
            "--workflow-ref",
            "ref",
        ]);
        assert_eq!(run(&verify), 1);
        for subcommand in ["qualify", "verify", "version"] {
            assert_eq!(run(&argv(&["release_cell", subcommand])), 1, "{subcommand}");
        }
        assert_eq!(run(&argv(&["release_cell"])), 1);
    }
}
