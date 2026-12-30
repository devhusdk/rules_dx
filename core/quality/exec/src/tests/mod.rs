mod batching;
mod command_templates;
mod fixes;
mod hosted;
mod jacoco;
mod notebook;
mod plan_capture;
mod results;
mod runfiles;
mod scratch_tree;
mod semanticdb;
mod servers;
mod spawning;
mod staged_inputs;
mod staging_and_timeouts;
mod steps;
mod tokens;

use crate::execute;
use crate::schema::{
    Capture, CleanReport, Command, FILES, Fix, Globs, Plan, Report, Results, Runfiles, SCRATCH,
    Stage, Step,
};
use alloc::collections::BTreeMap;
use core::iter;
use dx_testing::fake_tool;
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub(crate) struct TempRoot {
    path: PathBuf,
    _guard: dx_test_scratch::TempDir,
}

impl core::ops::Deref for TempRoot {
    type Target = PathBuf;

    fn deref(&self) -> &PathBuf {
        &self.path
    }
}

impl AsRef<Path> for TempRoot {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

pub(crate) fn copy_executable(from: &Path, to: &Path) -> io::Result<()> {
    crate::spawn::write_executable(to, &fs::read(from)?)
}

pub(crate) fn temp(name: &str) -> TempRoot {
    let guard = dx_test_scratch::tempdir(name);
    TempRoot {
        path: guard.path().to_path_buf(),
        _guard: guard,
    }
}

fn tool_env() -> Vec<(String, String)> {
    let profile = env::var("LLVM_PROFILE_FILE")
        .ok()
        .map(|path| ("LLVM_PROFILE_FILE".to_owned(), path));
    iter::once(("TMPDIR".to_owned(), SCRATCH.to_owned()))
        .chain(profile)
        .collect()
}

fn command(mode: &str) -> Command {
    Command {
        argv: vec![fake_tool(), mode.to_owned(), FILES.to_owned()],
        argv_limit: Some(32_000),
        cwd: String::new(),
        dll_dirs: Vec::new(),
        env: tool_env(),
        inherit: vec!["SystemRoot".to_owned()],
        lock: String::new(),
        make_archives: Vec::new(),
        make_copies: Vec::new(),
        make_dirs: Vec::new(),
        make_extracts: Vec::new(),
        make_files: Vec::new(),
        outputs: Vec::new(),
        path_tools: Vec::new(),
        runfiles: Runfiles::None,
        scrub: Vec::new(),
        serve: false,
        short_tmp: false,
        sort_json: false,
        globs: Globs::Literal,
        resolve_program: false,
        resolve_args: Vec::new(),
    }
}

fn running(argv: Vec<String>) -> Command {
    Command {
        argv,
        ..command("check")
    }
}

fn results() -> Results {
    Results {
        codes: vec![0, 1, 2],
        phrases: Vec::new(),
        report: Report::None,
    }
}

fn step(command: Command) -> Step {
    Step {
        files: None,
        command,
        if_ok: false,
        rendered: None,
        results: results(),
        stdout_to: None,
    }
}

fn stage(files: &[&str], fix: Option<Fix>) -> Stage {
    Stage {
        checks: vec![step(command("check"))],
        check_budget: None,
        config: None,
        files: files.iter().map(|&file| file.to_owned()).collect(),
        fix,
        per_file_on_failure: false,
        placeholders: Vec::new(),
        tool: "fake".to_owned(),
        tool_files: Vec::new(),
    }
}

fn fix(mode: &str, batch_budget: u64) -> Fix {
    Fix {
        accept: vec![0],
        batch_budget,
        cell_sources: false,
        clean_report: CleanReport::None,
        command: command(mode),
        crash: Vec::new(),
        groups: Vec::new(),
        match_newlines: false,
        outputs_only: false,
        quiet_stderr: false,
        results: results(),
    }
}

fn plan(root: &Path, texts: &[(&str, &str)], stages: Vec<Stage>) -> Plan {
    let mut sources = BTreeMap::new();
    for &(rel, text) in texts {
        let path = root.join("src").join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(&path, text).expect("write source");
        drop(sources.insert(rel.to_owned(), path.to_str().expect("utf8").to_owned()));
    }
    Plan {
        context: BTreeMap::new(),
        max_rounds: 4,
        sources,
        stages,
    }
}

fn run_plan(root: &Path, plan: &Plan) -> Capture {
    let scratch = root.join("scratch");
    fs::create_dir_all(&scratch).expect("scratch parent");
    let capture =
        { execute(plan, root, &scratch, dx_test_wait::time_left(), None).expect("execute") };
    assert_eq!(
        fs::read_dir(&scratch).expect("scratch parent").count(),
        0,
        "every scratch is removed"
    );
    capture
}
