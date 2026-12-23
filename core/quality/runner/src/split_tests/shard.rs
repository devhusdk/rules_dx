use super::fixtures::{
    Fixture, Tool, capture, edited, parsed, plan, planned_from, scratch_path, slashed, tool_request,
};
use super::tool_case::arguments;
use alloc::collections::BTreeMap;
use quality_commands::exec;
use quality_exec::quoted_parent_dirs;
use quality_exec::schema::{
    Capture, Command, Convergence, FILE_DIRS, FILES, Fix, Plan, Run, SCRATCH, SCRATCH_JSON,
    SCRATCH_URL,
};
use quality_exec_schema::spawn::Output;
use quality_result::proto::QualityResult;
use serde_json::{Value, json};
use std::fs;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};

pub(super) type Texts = &'static [(&'static str, &'static str)];

#[derive(Clone, Copy)]
pub(super) struct Shard {
    pub(super) capability: &'static str,
    pub(super) class: &'static str,
    pub(super) config: Option<(&'static str, &'static str)>,
    pub(super) files: Texts,
    pub(super) id: &'static str,
    pub(super) tool_files: Texts,
}

#[derive(Clone, Copy)]
pub(super) struct Out<'text> {
    code: Option<i32>,
    ran: bool,
    report: &'text str,
    stderr: &'text str,
    stdout: &'text str,
}

pub(super) const KILLED: Out<'_> = Out {
    code: None,
    ran: true,
    report: "",
    stderr: "",
    stdout: "",
};

pub(super) const CLEAN: Out<'_> = exit(0, "", "");

pub(super) const SKIPPED: Out<'_> = Out {
    ran: false,
    ..CLEAN
};

pub(super) const fn exit<'text>(code: i32, stdout: &'text str, stderr: &'text str) -> Out<'text> {
    Out {
        code: Some(code),
        ran: true,
        report: "",
        stderr,
        stdout,
    }
}

pub(super) const fn wrote(code: i32, report: &str) -> Out<'_> {
    Out {
        report,
        ..exit(code, "", "")
    }
}

pub(super) struct Planned {
    pub(super) fixture: Fixture,
    pub(super) plan: Plan,
}

pub(super) fn staged(root: &Path, files: &[(&str, &str)]) -> Value {
    files
        .iter()
        .map(|&(rel, text)| {
            let path = root.join("staged").join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            json!({"workspace": rel, "exec": path.to_str().unwrap()})
        })
        .collect()
}

impl Shard {
    fn requested(
        &self,
        edit: impl FnOnce(&Path, &mut Value),
    ) -> (dx_test_scratch::TempDir, PathBuf, PathBuf) {
        let tool = Tool {
            class: self.class,
            file: self.files[0].0,
            id: self.id,
        };
        let (dir, root, request) = tool_request(&tool, self.capability, "");
        let written = |parent: &str, rel: &str, text: &str| {
            let path = root.join(parent).join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            path.to_str().unwrap().to_owned()
        };
        edited(&request, |doc| {
            doc["sources"] = self
                .files
                .iter()
                .map(|&(rel, text)| json!({"workspace": rel, "exec": written("src", rel, text)}))
                .collect();
            doc["stages"][0]["sources"] = self.files.iter().map(|file| file.0).collect();
            let entry = &mut doc["tools"][self.id];
            entry["files"] = self
                .config
                .iter()
                .chain(self.tool_files)
                .map(|&(rel, text)| json!({"mirror_rel": rel, "exec": written("tool", rel, text)}))
                .collect();
            if let Some((rel, _)) = self.config {
                entry["config"] = json!(rel);
            }
            edit(&root, doc);
        });
        (dir, root, request)
    }

    pub(super) fn refused_with(&self, edit: impl FnOnce(&Path, &mut Value)) -> String {
        let (_dir, root, request) = self.requested(edit);
        let output = root.join("plan.json");
        let error = plan(request.to_str().unwrap(), output.to_str().unwrap()).expect_err(&format!(
            "{} {} with {:?}",
            self.id, self.capability, self.config
        ));
        assert!(!output.exists(), "{} wrote a plan", self.id);
        error
    }

    pub(super) fn refused(&self) -> String {
        self.refused_with(|_, _| ())
    }

    pub(super) fn planned_with(&self, edit: impl FnOnce(&Path, &mut Value)) -> Planned {
        let (dir, root, request) = self.requested(edit);
        let (plan_path, plan) = planned_from(&root, &request);
        for command in commands(&plan) {
            assert_hermetic(self.id, command);
        }
        Planned {
            fixture: Fixture {
                _dir: dir,
                plan: plan_path,
                request,
                root,
            },
            plan,
        }
    }

    pub(super) fn planned(&self) -> Planned {
        self.planned_with(|_, _| ())
    }
}

impl Planned {
    pub(super) fn check(&self) -> &Command {
        &self.plan.stages[0].checks[0].command
    }

    pub(super) fn steps(&self) -> Vec<Vec<String>> {
        self.plan.stages[0]
            .checks
            .iter()
            .map(|step| arguments(&step.command))
            .collect()
    }

    pub(super) fn fix(&self) -> &Fix {
        self.plan.stages[0].fix.as_ref().unwrap()
    }

    pub(super) fn tool_files(&self) -> Vec<&str> {
        self.plan.stages[0]
            .tool_files
            .iter()
            .map(|pair| pair.0.as_str())
            .collect()
    }

    fn native(&self, text: &str) -> String {
        let url = if MAIN_SEPARATOR == '/' {
            format!("file://{SCRATCH}")
        } else {
            "file:///${scratch_fwd}".to_owned()
        };
        let stage = &self.plan.stages[0];
        let made: Vec<String> = stage
            .checks
            .iter()
            .flat_map(|step| &step.command.make_files)
            .filter_map(|file| {
                let rel = slashed(&file.0);
                rel.strip_prefix(&format!("{SCRATCH}/")).map(str::to_owned)
            })
            .collect();
        stage
            .files
            .iter()
            .chain(&made)
            .map(String::as_str)
            .chain(self.tool_files())
            .chain(self.plan.context.keys().map(String::as_str))
            .fold(text.replace(SCRATCH_URL, &url), |text, rel| {
                let escaped = scratch_path(SCRATCH_JSON, rel).replace('\\', "\\\\");
                text.replace(&format!("{SCRATCH_JSON}/{rel}"), &escaped)
                    .replace(&format!("{SCRATCH}/{rel}"), &scratch_path(SCRATCH, rel))
            })
    }

    pub(super) fn batches(&self) -> Vec<(usize, Vec<String>)> {
        let stage = &self.plan.stages[0];
        let mut batches = Vec::new();
        for (index, step) in stage.checks.iter().enumerate() {
            let files = step.files.as_ref().unwrap_or(&stage.files);
            if stage.check_budget == Some(0) && step.files.is_none() {
                batches.extend(files.iter().map(|file| (index, vec![file.clone()])));
            } else {
                batches.push((index, files.clone()));
            }
        }
        batches
    }

    fn runs(&self, outs: &[Out<'_>]) -> Result<Vec<Run>, String> {
        let stage = &self.plan.stages[0];
        let batches = self.batches();
        assert_eq!(
            outs.len(),
            batches.len(),
            "{}: one run per batch",
            stage.tool
        );
        let mut runs = Vec::new();
        for ((index, batch), out) in batches.into_iter().zip(outs) {
            let step = &stage.checks[index];
            if !out.ran {
                assert!(step.if_ok, "{}: step {index} always runs", stage.tool);
                continue;
            }
            let (stdout, stderr, report) = (
                self.native(out.stdout),
                self.native(out.stderr),
                self.native(out.report),
            );
            let code = step.results.exit_code(
                "check",
                &Output {
                    exit: out.code.ok_or_else(|| "signal 9".to_owned()),
                    stderr: stderr.clone().into_bytes(),
                    stdout: stdout.clone().into_bytes(),
                },
                &batch,
            )?;
            runs.push(Run {
                args: expanded(&step.command.argv, &batch),
                batch,
                code: Some(code),
                files: step
                    .command
                    .outputs
                    .iter()
                    .map(|path| (path.clone(), report.clone().into_bytes()))
                    .collect(),
                stderr: stderr.into_bytes(),
                stdout: stdout.into_bytes(),
                step: u64::try_from(index).unwrap(),
                ..Run::default()
            });
        }
        Ok(runs)
    }

    pub(super) fn checked(&self, outs: &[Out<'_>]) -> Result<QualityResult, String> {
        parsed(
            &self.fixture,
            &Capture {
                convergence: Convergence::Stable,
                rounds: 1,
                ..capture(self.runs(outs)?)
            },
        )
    }

    pub(super) fn settled(
        &self,
        before: &[Out<'_>],
        changed: Texts,
        after: &[Out<'_>],
    ) -> Result<QualityResult, String> {
        let mut runs = self.runs(before)?;
        runs.extend(self.runs(after)?.into_iter().map(|run| Run {
            recheck: true,
            ..run
        }));
        parsed(
            &self.fixture,
            &Capture {
                changed: changed
                    .iter()
                    .map(|&(rel, text)| (rel.to_owned(), text.to_owned()))
                    .collect::<BTreeMap<_, _>>(),
                convergence: Convergence::Stable,
                rounds: 1,
                ..capture(runs)
            },
        )
    }
}

fn expanded(argv: &[String], batch: &[String]) -> Vec<String> {
    let files: Vec<PathBuf> = batch
        .iter()
        .map(|rel| PathBuf::from(scratch_path(SCRATCH, rel)))
        .collect();
    let dirs = quoted_parent_dirs(files.iter().map(PathBuf::as_path)).unwrap_or_default();
    argv.iter()
        .skip(1)
        .flat_map(|arg| {
            if arg == FILES {
                files
                    .iter()
                    .map(|file| file.to_str().unwrap().to_owned())
                    .collect()
            } else {
                vec![arg.replace(FILE_DIRS, &dirs)]
            }
        })
        .collect()
}

pub(super) fn commands(plan: &Plan) -> Vec<&Command> {
    plan.stages
        .iter()
        .flat_map(|stage| {
            stage
                .checks
                .iter()
                .map(|step| &step.command)
                .chain(stage.fix.iter().flat_map(|fix| {
                    core::iter::once(&fix.command)
                        .chain(fix.groups.iter().map(|group| &group.command))
                }))
        })
        .collect()
}

pub(super) fn env_value(command: &Command, key: &str) -> Option<String> {
    command
        .env
        .iter()
        .find(|pair| pair.0.eq_ignore_ascii_case(key))
        .map(|pair| slashed(&pair.1))
}

pub(super) fn made_dirs(command: &Command) -> Vec<String> {
    command.make_dirs.iter().map(|dir| slashed(dir)).collect()
}

pub(super) fn made_file<'command>(command: &'command Command, path: &str) -> &'command str {
    let made: Vec<&str> = command
        .make_files
        .iter()
        .filter(|file| slashed(&file.0) == path)
        .map(|file| file.1.as_str())
        .collect();
    assert_eq!(made.len(), 1, "{path}");
    made[0]
}

fn system_path(id: &str) -> Option<String> {
    (cfg!(windows) && id == "dialyzer").then(|| {
        slashed(&format!(
            "{}/System32",
            std::env::var("SystemRoot").unwrap()
        ))
    })
}

fn assert_hermetic(id: &str, command: &Command) {
    for (key, value) in [
        ("TMPDIR", SCRATCH),
        ("TEMP", SCRATCH),
        ("TMP", SCRATCH),
        ("LANG", "C.UTF-8"),
    ]
    .into_iter()
    .chain(exec::FIXED_ENV)
    {
        assert_eq!(
            env_value(command, key).as_deref(),
            Some(value),
            "{id}: {key}"
        );
    }
    for key in ["HOME", "USERPROFILE"] {
        assert!(
            env_value(command, key).is_none_or(|value| value.starts_with(SCRATCH)),
            "{id}: {key} is outside scratch"
        );
    }
    let (paths, others): (Vec<_>, Vec<_>) = command
        .env
        .iter()
        .partition(|pair| pair.0.eq_ignore_ascii_case("PATH"));
    let paths: Vec<String> = paths.iter().map(|pair| slashed(&pair.1)).collect();
    assert_eq!(paths, Vec::from_iter(system_path(id)), "{id}: PATH");
    let passed: Vec<String> = others
        .into_iter()
        .map(|pair| &pair.0)
        .chain(&command.inherit)
        .map(|key| key.to_ascii_uppercase())
        .collect();
    for denied in [
        "PATH",
        "APPDATA",
        "LOCALAPPDATA",
        "HOMEDRIVE",
        "HOMEPATH",
        "PUBLIC",
        "ALLUSERSPROFILE",
        "PROGRAMDATA",
        "USERNAME",
        "PYTHONPATH",
        "PYTHONHOME",
        "NODE_OPTIONS",
        "NODE_PATH",
    ] {
        assert!(
            !passed.iter().any(|key| key == denied),
            "{id}: {denied} leaks"
        );
    }
    assert!(
        !command
            .inherit
            .iter()
            .any(|key| ["HOME", "USERPROFILE"].contains(&key.to_ascii_uppercase().as_str())),
        "{id}: the real home leaks"
    );
}
