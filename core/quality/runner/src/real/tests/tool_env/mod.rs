mod analyzer_cases;
mod case_tools;
mod clean_runs;
mod crash_runs;
mod finding_runs;
mod formatter_cases;
mod plan_asserts;
mod recording;
mod split_commands;
mod steady_output;
mod widened_parity;

use analyzer_cases::ANALYZER_CASES;
use clean_runs::nothing;
use formatter_cases::FORMATTER_CASES;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;

static SPAWNED: Mutex<Vec<Spawned>> = Mutex::new(Vec::new());

static WRAPPERS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

static DIRS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

static CONFIGS: Mutex<Vec<(PathBuf, String)>> = Mutex::new(Vec::new());

static CLEAN_RUN: Mutex<CleanRun> = Mutex::new(nothing);

const RUNFILES_DIR: &str = "RUNFILES_DIR";
const RUNFILES_MANIFEST_FILE: &str = "RUNFILES_MANIFEST_FILE";

type Spawned = (Vec<OsString>, PathBuf, Vec<(OsString, OsString)>);

type CleanRun = fn(&[OsString]) -> (String, String);

struct Case {
    capability: &'static str,
    clean_run: CleanRun,
    config: Option<&'static str>,
    edition: Option<&'static str>,
    file: &'static str,
    key: &'static str,
    path_tools: &'static [&'static str],
    tool_id: &'static str,
}

type Spawn2 = (Vec<String>, PathBuf);

struct Around<'case> {
    resolves: &'case [(&'case str, &'case str)],
    siblings: &'case [(&'case str, &'case str)],
    text: &'case str,
}

fn all_cases() -> impl Iterator<Item = &'static Case> {
    ANALYZER_CASES.iter().chain(FORMATTER_CASES)
}
