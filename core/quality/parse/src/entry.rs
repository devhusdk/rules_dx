use quality_plan_types::entry::{Flags, RunnerError, read_inputs};
use quality_plan_types::outcome::FileInput;
use quality_result::encode_validated;
use quality_result::proto::QualityResult;
use std::fs;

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

#[inline]
pub fn read_siblings(siblings: &[(String, String)]) -> Result<Vec<FileInput>, RunnerError> {
    read_inputs(siblings, |workspace, detail| {
        RunnerError::UnreadableSibling { detail, workspace }
    })
}

#[inline]
pub fn write_result(result: &QualityResult, output: &str) -> Result<(), RunnerError> {
    let encoded = encode_validated(result).map_err(|error| RunnerError::InvalidResult {
        detail: error.to_string(),
    })?;
    fs::write(output, &encoded).map_err(|error| RunnerError::UnwritableOutput {
        detail: error.to_string(),
        output: output.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::{RunnerError, flag_groups, read_siblings, write_result};
    use quality_result::decode_validated;
    use quality_result::proto::{Capability, Convergence, QualityResult, Stage};
    use std::fs;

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
    fn a_sibling_is_read_under_its_workspace_name_and_a_missing_one_is_named() {
        let dir = dx_test_scratch::tempdir("dx-quality-");
        let exec = dir.path().join("a.py");
        let siblings = [("pkg/a.py".to_owned(), exec.display().to_string())];
        let error = read_siblings(&siblings).expect_err("missing sibling");
        assert!(
            matches!(error, RunnerError::UnreadableSibling { ref workspace, ref detail } if workspace == "pkg/a.py" && !detail.is_empty()),
            "{error:?}"
        );
        assert!(
            error
                .to_string()
                .starts_with("cannot read sibling \"pkg/a.py\": "),
            "{error}"
        );
        fs::write(&exec, b"x = 1\n").expect("sibling file");
        let read = read_siblings(&siblings).expect("siblings");
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].path, "pkg/a.py");
        assert_eq!(read[0].bytes, b"x = 1\n");
    }

    #[test]
    fn a_result_replaces_an_earlier_one_and_an_invalid_or_unwritable_one_is_an_error() {
        let dir = dx_test_scratch::tempdir("dx-quality-");
        let output = dir.path().join("out.pb").display().to_string();
        assert!(matches!(
            write_result(&QualityResult::default(), &output),
            Err(RunnerError::InvalidResult { .. })
        ));
        let valid = QualityResult {
            capability: Capability::Lint.into(),
            convergence: Convergence::Stable.into(),
            producer: "//pkg:a".to_owned(),
            stages: vec![Stage {
                class_ids: vec!["toml".to_owned()],
                source_paths: vec!["a.toml".to_owned()],
                tool_id: "taplo".to_owned(),
            }],
            ..QualityResult::default()
        };
        fs::write(&output, vec![b'x'; 4096]).expect("a longer earlier result");
        write_result(&valid, &output).expect("replaces the earlier result");
        let written = fs::read(&output).expect("result");
        assert_eq!(decode_validated(&written).expect("valid result"), valid);
        let blocked = dir.path().join("file/out.pb").display().to_string();
        fs::write(dir.path().join("file"), b"").expect("file");
        let error = write_result(&valid, &blocked).expect_err("a file as the parent");
        assert!(
            matches!(error, RunnerError::UnwritableOutput { output: ref named, .. } if *named == blocked),
            "{error:?}"
        );
    }
}
