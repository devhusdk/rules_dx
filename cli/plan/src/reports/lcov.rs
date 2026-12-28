use super::ReportError;
use dx_lcov::LcovFiles;

#[inline]
pub fn read_lcov(bytes: &[u8]) -> Result<LcovFiles, ReportError> {
    let invalid = |detail: String| ReportError::InvalidLcov { detail };
    let text =
        core::str::from_utf8(bytes).map_err(|err| invalid(format!("LCOV is not UTF-8: {err}")))?;
    dx_lcov::read_lcov_report(text).map_err(|err| invalid(err.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn validate(bytes: &[u8]) -> Result<(), ReportError> {
        read_lcov(bytes).map(drop)
    }

    #[test]
    fn lcov_validation_covers_all_branches() {
        let good = "SF:/a.rs\nDA:1,1\nend_of_record\n";
        validate(good.as_bytes()).unwrap();
        assert!(matches!(
            validate(&[0xff]),
            Err(ReportError::InvalidLcov { .. })
        ));
        assert!(matches!(
            validate(b"DA:1,1\nend_of_record\n"),
            Err(ReportError::InvalidLcov { .. })
        ));
        assert!(matches!(
            validate(b"SF:\nDA:1,1\nend_of_record\n"),
            Err(ReportError::InvalidLcov { .. })
        ));
        assert!(matches!(
            validate(b"SF:/a.rs\nSF:/b.rs\n"),
            Err(ReportError::InvalidLcov { .. })
        ));
        assert!(matches!(
            validate(b"SF:/a.rs\nDA:bad,1\nend_of_record\n"),
            Err(ReportError::InvalidLcov { .. })
        ));
        assert!(matches!(
            validate(b"SF:/a.rs\nDA:0,1\nend_of_record\n"),
            Err(ReportError::InvalidLcov { .. })
        ));
        assert!(matches!(
            validate(b"SF:/a.rs\nDA:1,bad\nend_of_record\n"),
            Err(ReportError::InvalidLcov { .. })
        ));
        assert!(matches!(
            validate(b"end_of_record\n"),
            Err(ReportError::InvalidLcov { .. })
        ));
        assert!(matches!(
            validate(b"SF:/a.rs\nDA:1,1\n"),
            Err(ReportError::InvalidLcov { .. })
        ));
        assert!(matches!(
            validate(b""),
            Err(ReportError::InvalidLcov { .. })
        ));
        let with_noise = "\nSF:/a.rs\nFN:1,fn\nBRDA:1,0,0,1\nDA:1,1\nend_of_record\n";
        validate(with_noise.as_bytes()).unwrap();
    }

    #[test]
    fn lcov_validation_accepts_matching_branch_summary() {
        let matching =
            "SF:/a.rs\nDA:1,1\nBRDA:1,0,0,1\nBRDA:1,0,1,-\nBRF:2\nBRH:1\nend_of_record\n";
        validate(matching.as_bytes()).unwrap();
    }

    #[test]
    fn lcov_validation_rejects_incomplete_branch_summary() {
        let short = "SF:/a.rs\nDA:1,1\nBRDA:1,0,0,1\nBRF:2\nend_of_record\n";
        assert!(matches!(
            validate(short.as_bytes()),
            Err(ReportError::InvalidLcov { .. })
        ));
        let malformed = "SF:/a.rs\nDA:1,1\nBRDA:1,0,0,x\nend_of_record\n";
        assert!(matches!(
            validate(malformed.as_bytes()),
            Err(ReportError::InvalidLcov { .. })
        ));
        let outside = "BRDA:1,0,0,1\nend_of_record\n";
        assert!(matches!(
            validate(outside.as_bytes()),
            Err(ReportError::InvalidLcov { .. })
        ));
    }
}
