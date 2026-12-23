use quality_plan_types::entry::RunnerError;
use quality_result::encode_validated;
use quality_result::proto::QualityResult;
use std::fs;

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
    use super::{RunnerError, write_result};
    use quality_result::decode_validated;
    use quality_result::proto::{Capability, Convergence, QualityResult, Stage};
    use std::fs;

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
