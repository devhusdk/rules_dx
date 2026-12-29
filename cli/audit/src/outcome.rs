use super::AuditFamily;
use dx_error::verdict::Verdict;

pub const EXIT_SUCCESS: i32 = dx_error::EXIT_SUCCESS;

pub const EXIT_FAILURE: i32 = dx_error::EXIT_FAILURE;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FamilyStatus {
    Clean,
    Findings,
    Incomplete,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FamilyOutcome {
    pub family: AuditFamily,
    pub status: FamilyStatus,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct AuditReport {
    pub outcomes: Vec<FamilyOutcome>,
}

impl AuditFamily {
    const fn order(self) -> u8 {
        match self {
            Self::Security => 0,
            Self::License => 1,
        }
    }
}

impl AuditReport {
    #[must_use]
    #[inline]
    pub fn aggregate(outcomes: Vec<FamilyOutcome>) -> Self {
        let mut sorted = outcomes;
        sorted.sort_by_key(|outcome| outcome.family.order());
        Self { outcomes: sorted }
    }

    #[must_use]
    #[inline]
    pub fn incomplete(&self) -> Vec<AuditFamily> {
        self.outcomes
            .iter()
            .filter(|outcome| outcome.status == FamilyStatus::Incomplete)
            .map(|outcome| outcome.family)
            .collect()
    }
}

#[must_use]
#[inline]
pub fn exit_code(report: &AuditReport) -> i32 {
    let assessed = report.outcomes.len() - report.incomplete().len();
    let failed = assessed != report.outcomes.len()
        || report
            .outcomes
            .iter()
            .any(|outcome| outcome.status == FamilyStatus::Findings);
    Verdict::of(assessed, failed, None).exit_code()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outcome(family: AuditFamily, status: FamilyStatus) -> FamilyOutcome {
        FamilyOutcome { family, status }
    }

    #[test]
    fn clean_run_exits_zero() {
        let report = AuditReport::aggregate(vec![
            outcome(AuditFamily::Security, FamilyStatus::Clean),
            outcome(AuditFamily::License, FamilyStatus::Clean),
        ]);
        assert_eq!(report.incomplete(), Vec::<AuditFamily>::new());
        assert_eq!(exit_code(&report), EXIT_SUCCESS);
        assert_eq!(exit_code(&report), 0i32);
    }

    #[test]
    fn findings_exit_one() {
        let report = AuditReport::aggregate(vec![
            outcome(AuditFamily::Security, FamilyStatus::Findings),
            outcome(AuditFamily::License, FamilyStatus::Clean),
        ]);
        assert_eq!(exit_code(&report), EXIT_FAILURE);
        assert_eq!(exit_code(&report), 1i32);
    }

    #[test]
    fn incomplete_assessment_exits_one() {
        let report = AuditReport::aggregate(vec![
            outcome(AuditFamily::Security, FamilyStatus::Clean),
            outcome(AuditFamily::License, FamilyStatus::Incomplete),
        ]);
        assert_eq!(report.incomplete(), vec![AuditFamily::License]);
        assert_eq!(exit_code(&report), 1i32);
    }

    #[test]
    fn aggregation_sorts_canonical_security_first() {
        let report = AuditReport::aggregate(vec![
            outcome(AuditFamily::License, FamilyStatus::Clean),
            outcome(AuditFamily::Security, FamilyStatus::Clean),
        ]);
        let order: Vec<AuditFamily> = report
            .outcomes
            .iter()
            .map(|outcome| outcome.family)
            .collect();
        assert_eq!(order, vec![AuditFamily::Security, AuditFamily::License]);
    }

    #[test]
    fn a_report_without_a_family_fails() {
        let report = AuditReport::aggregate(vec![]);
        assert_eq!(exit_code(&report), EXIT_FAILURE);
    }
}
