use crate::env_inputs::{env_file, env_files};
use crate::files::{path_text, write};
use crate::process::{assert_success, run};
use dx_test_scratch::TempDir;
use serde_json::Value;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy)]
pub struct JvmTool {
    pub entry: &'static str,
    pub jars_var: Option<&'static str>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct JvmRun {
    pub code: i64,
    pub stderr: String,
    pub stdout: String,
}

impl JvmRun {
    #[must_use]
    #[inline]
    pub fn combined(&self) -> String {
        format!("{}{}", self.stdout, self.stderr)
    }

    #[must_use]
    #[inline]
    pub const fn success(&self) -> bool {
        self.code == 0
    }

    fn parse(line: &str) -> Option<Self> {
        let answer: Value = serde_json::from_str(line).ok()?;
        Some(Self {
            code: answer.get("code")?.as_i64()?,
            stderr: answer.get("stderr")?.as_str()?.to_owned(),
            stdout: answer.get("stdout")?.as_str()?.to_owned(),
        })
    }
}

#[derive(Debug)]
pub struct JvmBatch {
    calls: Vec<Value>,
    labels: Vec<&'static str>,
    scratch: TempDir,
}

impl JvmBatch {
    #[must_use]
    #[inline]
    pub fn new() -> Self {
        Self {
            calls: Vec::new(),
            labels: Vec::new(),
            scratch: dx_test_scratch::tempdir("jvm-batch"),
        }
    }

    #[must_use]
    #[inline]
    pub fn scratch(&self) -> &Path {
        self.scratch.path()
    }

    #[inline]
    pub fn call(&mut self, label: &'static str, tool: JvmTool, args: &[&str]) {
        assert!(!self.labels.contains(&label), "two calls named {label}");
        let jars: Vec<String> = tool
            .jars_var
            .map(env_files)
            .unwrap_or_default()
            .iter()
            .map(|jar| path_text(jar))
            .collect();
        self.labels.push(label);
        self.calls.push(serde_json::json!({
            "args": args,
            "classpath": jars,
            "entry": tool.entry,
        }));
    }

    #[inline]
    pub fn compile(
        &mut self,
        label: &'static str,
        compiler: JvmTool,
        flags: &[&str],
        sources: &[PathBuf],
        classpath_vars: &[&str],
    ) {
        let classes = self.scratch().join(format!("classes-{label}"));
        fs::create_dir_all(&classes)
            .unwrap_or_else(|err| panic!("create {}: {err}", classes.display()));
        let out = path_text(&classes);
        let path = classpath(classpath_vars);
        let names: Vec<String> = sources.iter().map(|source| path_text(source)).collect();
        let mut args: Vec<&str> = flags.to_vec();
        args.extend(["-d", out.as_str()]);
        if !classpath_vars.is_empty() {
            args.extend(["-classpath", path.as_str()]);
        }
        args.extend(names.iter().map(String::as_str));
        self.call(label, compiler, &args);
    }

    #[must_use]
    #[inline]
    pub fn run(self) -> BTreeMap<&'static str, JvmRun> {
        let calls = self.scratch().join("calls.json");
        let lines: Vec<String> = self.calls.iter().map(Value::to_string).collect();
        write(&calls, lines.join("\n"));
        let batch = run(
            &env_file("DX_JVM_TOOL_BATCH"),
            &[path_text(&calls).as_str()],
            &[],
        )
        .unwrap_or_else(|err| panic!("the JVM tools {:?} run: {err}", self.labels));
        assert_success(&batch);
        let runs: Vec<JvmRun> = batch
            .stdout
            .lines()
            .map(|line| JvmRun::parse(line).unwrap_or_else(|| panic!("not an answer: {line}")))
            .collect();
        assert_eq!(runs.len(), self.labels.len(), "one answer for each call");
        self.labels.into_iter().zip(runs).collect()
    }
}

impl Default for JvmBatch {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

fn classpath(vars: &[&str]) -> String {
    let joined = env::join_paths(vars.iter().map(|var| env_file(var)))
        .unwrap_or_else(|err| panic!("classpath entries join: {err}"));
    joined.to_string_lossy().into_owned()
}
