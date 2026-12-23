use crate::outcome::FileInput;
use alloc::collections::BTreeMap;
use std::fs;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RunnerError {
    #[error("{message}")]
    Args { message: String },
    #[error("invalid request: {detail}")]
    BadRequest { detail: String },
    #[error("exec failed: {0}")]
    ExecFailed(String),
    #[error("invalid result: {detail}")]
    InvalidResult { detail: String },
    #[error("pipeline failed: {detail}")]
    PipelineFailed { detail: String },
    #[error("cannot read request {path:?}: {detail}")]
    UnreadableRequest { detail: String, path: String },
    #[error("cannot read resolve {workspace:?}: {detail}")]
    UnreadableResolve { detail: String, workspace: String },
    #[error("cannot read sibling {workspace:?}: {detail}")]
    UnreadableSibling { detail: String, workspace: String },
    #[error("cannot read {workspace:?}: {detail}")]
    UnreadableSource { detail: String, workspace: String },
    #[error("cannot read tool file {rel:?} for {tool:?}: {detail}")]
    UnreadableToolFile {
        detail: String,
        rel: String,
        tool: String,
    },
    #[error("cannot write {output:?}: {detail}")]
    UnwritableOutput { detail: String, output: String },
}

#[derive(Debug, Default)]
pub struct Flags(BTreeMap<String, String>);

impl Flags {
    #[inline]
    #[must_use]
    pub fn optional(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }

    #[inline]
    pub fn required(&self, name: &str) -> Result<&str, String> {
        self.optional(name).ok_or_else(|| format!("missing {name}"))
    }

    #[inline]
    pub fn take(&mut self, name: &str, value: Option<&String>) -> Result<(), String> {
        let given = value.ok_or_else(|| format!("{name} needs a value"))?;
        if self.0.insert(name.to_owned(), given.clone()).is_some() {
            return Err(format!("{name} given twice"));
        }
        Ok(())
    }
}

#[inline]
pub fn flag_groups(args: &[String], names: &[&str]) -> Result<Vec<Flags>, String> {
    let mut groups: Vec<Flags> = Vec::new();
    let mut remaining = args.iter();
    while let Some(arg) = remaining.next() {
        if !names.contains(&arg.as_str()) {
            return Err(format!("unknown argument {arg}"));
        }
        if arg == "--output" {
            groups.push(Flags::default());
        }
        groups
            .last_mut()
            .ok_or_else(|| format!("{arg} comes before --output"))?
            .take(arg, remaining.next())?;
    }
    Ok(groups)
}

fn read_inputs(
    mappings: &[(String, String)],
    unreadable: fn(String, String) -> RunnerError,
) -> Result<Vec<FileInput>, RunnerError> {
    let mut inputs = Vec::with_capacity(mappings.len());
    for row in mappings {
        let workspace = &row.0;
        let exec = &row.1;
        let bytes =
            fs::read(exec).map_err(|error| unreadable(workspace.clone(), error.to_string()))?;
        inputs.push(FileInput {
            bytes,
            path: workspace.clone(),
        });
    }
    Ok(inputs)
}

#[inline]
pub fn read_siblings(siblings: &[(String, String)]) -> Result<Vec<FileInput>, RunnerError> {
    read_inputs(siblings, unreadable_sibling)
}

#[inline]
pub fn read_resolves(resolves: &[(String, String)]) -> Result<Vec<FileInput>, RunnerError> {
    read_inputs(resolves, unreadable_resolve)
}

#[inline]
pub fn read_sources(sources: &[(String, String)]) -> Result<Vec<FileInput>, RunnerError> {
    read_inputs(sources, unreadable_source)
}

const fn unreadable_resolve(workspace: String, detail: String) -> RunnerError {
    RunnerError::UnreadableResolve { detail, workspace }
}

const fn unreadable_sibling(workspace: String, detail: String) -> RunnerError {
    RunnerError::UnreadableSibling { detail, workspace }
}

const fn unreadable_source(workspace: String, detail: String) -> RunnerError {
    RunnerError::UnreadableSource { detail, workspace }
}

#[cfg(test)]
mod tests {
    use super::{
        RunnerError, flag_groups, read_inputs, unreadable_resolve, unreadable_sibling,
        unreadable_source,
    };
    use std::fs;

    #[test]
    fn a_missing_input_names_the_role_that_could_not_read_it() {
        type Unreadable = fn(String, String) -> RunnerError;
        let scratch = dx_test_scratch::tempdir("absent_input");
        let missing = scratch.path().join("quality_parse_absent_input.py");
        let mappings = [("a.py".to_owned(), missing.display().to_string())];
        let cases: [(Unreadable, &str); 3] = [
            (unreadable_source, "cannot read \"a.py\""),
            (unreadable_sibling, "cannot read sibling \"a.py\""),
            (unreadable_resolve, "cannot read resolve \"a.py\""),
        ];
        for (unreadable, expected) in cases {
            let error = read_inputs(&mappings, unreadable).expect_err("missing input");
            let (RunnerError::UnreadableSource { workspace, detail }
            | RunnerError::UnreadableSibling { workspace, detail }
            | RunnerError::UnreadableResolve { workspace, detail }) = error.clone()
            else {
                panic!("unexpected error: {error:?}")
            };
            assert_eq!(workspace, "a.py");
            assert!(!detail.is_empty(), "{error:?}");
            assert!(error.to_string().starts_with(expected), "{error}");
        }
    }

    #[test]
    fn each_output_starts_a_group_and_a_malformed_command_line_is_refused() {
        let grouped = |args: &[&str]| {
            let owned: Vec<String> = args.iter().map(ToString::to_string).collect();
            flag_groups(&owned, &["--output", "--shard"])
        };
        let groups = grouped(&["--output", "a", "--shard", "s", "--output", "b"]).expect("groups");
        let read: Vec<_> = groups
            .iter()
            .map(|flags| (flags.required("--output"), flags.optional("--shard")))
            .collect();
        assert_eq!(read, [(Ok("a"), Some("s")), (Ok("b"), None)]);
        assert_eq!(
            groups[1].required("--shard"),
            Err("missing --shard".to_owned())
        );
        for (args, message) in [
            (&["--bogus"][..], "unknown argument --bogus"),
            (&["--shard", "s"][..], "--shard comes before --output"),
            (&["--output"][..], "--output needs a value"),
            (
                &["--output", "a", "--shard", "s", "--shard", "t"][..],
                "--shard given twice",
            ),
        ] {
            assert_eq!(grouped(args).expect_err("refused"), message, "{args:?}");
        }
    }

    #[test]
    fn inputs_are_read_from_the_exec_path_under_the_workspace_name() {
        let dir = dx_test_scratch::tempdir("dx-quality-");
        let exec = dir.path().join("a.py");
        fs::write(&exec, b"x = 1\n").expect("source file");
        let mappings = [("a.py".to_owned(), exec.display().to_string())];
        let inputs = read_inputs(&mappings, unreadable_source).expect("inputs");
        assert_eq!(inputs.len(), 1);
        assert_eq!(inputs[0].path, "a.py");
        assert_eq!(inputs[0].bytes, b"x = 1\n");
        assert_eq!(
            read_inputs(&mappings, unreadable_sibling).expect("siblings")[0].path,
            "a.py"
        );
        assert_eq!(
            read_inputs(&mappings, unreadable_resolve).expect("resolves")[0].path,
            "a.py"
        );
        assert_eq!(read_inputs(&[], unreadable_source).expect("none"), []);
    }
}
