use alloc::collections::BTreeMap;
use alloc::collections::btree_map::Entry;
use core::fmt::Write as _;

use super::LcovError;
use lcov::Record;
use lcov::record::ParseRecordError;

#[derive(Debug, Default, PartialEq, Eq, Clone)]
pub struct FileHits {
    pub branch_data: bool,
    pub branches: BTreeMap<(u32, u32, u32), Option<u64>>,
    pub lines: BTreeMap<u32, u64>,
}

impl FileHits {
    #[inline]
    pub fn merge(&mut self, other: Self) {
        for (line, count) in other.lines {
            let cell = self.lines.entry(line).or_insert(0);
            *cell = (*cell).max(count);
        }
        for (id, taken) in other.branches {
            let cell = self.branches.entry(id).or_insert(None);
            *cell = union_taken(*cell, taken);
        }
        self.branch_data = self.branch_data || other.branch_data;
    }
}

fn union_taken(held: Option<u64>, next: Option<u64>) -> Option<u64> {
    match (held, next) {
        (Some(current), Some(seen)) => Some(current.max(seen)),
        (Some(current), None) => Some(current),
        (None, taken) => taken,
    }
}

struct Section {
    branch_declared: Option<u32>,
    branch_recorded: usize,
    hits: FileHits,
    path: String,
}

impl Section {
    fn open(path: String) -> Self {
        Self {
            branch_declared: None,
            branch_recorded: 0,
            hits: FileHits::default(),
            path,
        }
    }

    fn check_branch_summary(&self) -> Result<(), LcovError> {
        match self.branch_declared {
            Some(declared) if usize::try_from(declared) != Ok(self.branch_recorded) => {
                Err(LcovError::BranchSummaryMismatch {
                    path: self.path.clone(),
                    declared,
                    recorded: self.branch_recorded,
                })
            }
            _ => Ok(()),
        }
    }

    fn add(&mut self, record: Record, line: &str) -> Result<(), LcovError> {
        match record {
            Record::LineData {
                line: lineno,
                count,
                checksum: _checksum,
            } => {
                if lineno == 0 {
                    return Err(LcovError::MalformedLineNumber {
                        path: self.path.clone(),
                        line: line.to_owned(),
                    });
                }
                let slot = self.hits.lines.entry(lineno).or_insert(0);
                *slot = (*slot).max(count);
            }
            Record::BranchData {
                line: lineno,
                block,
                branch,
                taken,
            } => {
                if lineno == 0 {
                    return Err(LcovError::MalformedBranch {
                        path: self.path.clone(),
                        line: line.to_owned(),
                    });
                }
                self.hits.branch_data = true;
                let cell = self
                    .hits
                    .branches
                    .entry((lineno, block, branch))
                    .or_insert(None);
                *cell = union_taken(*cell, taken);
                self.branch_recorded += 1;
            }
            Record::BranchesFound { found } => {
                self.hits.branch_data = true;
                self.branch_declared = Some(found);
            }
            Record::BranchesHit { hit: _hit } => self.hits.branch_data = true,
            _ => {}
        }
        Ok(())
    }
}

fn outside_sf(record: &Record, line: &str) -> Result<(), LcovError> {
    match *record {
        Record::LineData { .. } => Err(LcovError::DaOutsideSf {
            line: line.to_owned(),
        }),
        Record::BranchData { .. } | Record::BranchesFound { .. } | Record::BranchesHit { .. } => {
            Err(LcovError::BranchOutsideSf {
                line: line.to_owned(),
            })
        }
        _ => Ok(()),
    }
}

fn record_error(line: &str, current: Option<&str>, err: &ParseRecordError) -> Option<LcovError> {
    let kind = line.split_once(':').map_or("", |(key, _)| key);
    if kind != "DA" && kind != "BRDA" {
        return None;
    }
    let Some(path) = current.map(str::to_owned) else {
        return Some(if kind == "DA" {
            LcovError::DaOutsideSf {
                line: line.to_owned(),
            }
        } else {
            LcovError::BranchOutsideSf {
                line: line.to_owned(),
            }
        });
    };
    if kind == "BRDA" {
        return Some(LcovError::MalformedBranch {
            path,
            line: line.to_owned(),
        });
    }
    Some(match *err {
        ParseRecordError::ParseIntError("line", _) | ParseRecordError::FieldNotFound("line") => {
            LcovError::MalformedLineNumber {
                path,
                line: line.to_owned(),
            }
        }
        ParseRecordError::FieldNotFound(_)
        | ParseRecordError::TooManyFields
        | ParseRecordError::ParseIntError(..)
        | ParseRecordError::UnknownRecord => LcovError::MalformedHitCount {
            path,
            line: line.to_owned(),
        },
    })
}

fn walk(report: &str, strict: bool, mut close: impl FnMut(Section)) -> Result<(), LcovError> {
    let mut sections = 0u64;
    let mut current: Option<Section> = None;
    for raw in report.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if line == "end_of_record" {
            match current.take() {
                Some(section) => {
                    section.check_branch_summary()?;
                    close(section);
                }
                None if strict => return Err(LcovError::EndOfRecordOutsideSf),
                None => {}
            }
            continue;
        }
        if !line.contains(':') {
            continue;
        }
        match line.parse::<Record>() {
            Ok(Record::SourceFile { path }) => {
                let path_str = path.to_string_lossy().into_owned();
                if path_str.is_empty() {
                    return Err(LcovError::EmptySfPath);
                }
                if let Some(unclosed) = current.take() {
                    if strict {
                        return Err(LcovError::SfBeforeEndOfRecord);
                    }
                    close(unclosed);
                }
                sections += 1;
                current = Some(Section::open(path_str));
            }
            Ok(record) => match current.as_mut() {
                Some(section) => section.add(record, line)?,
                None => outside_sf(&record, line)?,
            },
            Err(err) => {
                let path = current.as_ref().map(|section| section.path.as_str());
                if let Some(error) = record_error(line, path, &err) {
                    return Err(error);
                }
            }
        }
    }
    if strict && sections == 0 {
        return Err(LcovError::NoSfRecords);
    }
    if let Some(unclosed) = current {
        if strict {
            return Err(LcovError::SfWithoutEndOfRecord);
        }
        close(unclosed);
    }
    Ok(())
}

fn merge_section(files: &mut BTreeMap<String, FileHits>, section: Section) {
    match files.entry(section.path) {
        Entry::Vacant(slot) => {
            let _unused = slot.insert(section.hits);
        }
        Entry::Occupied(mut slot) => slot.get_mut().merge(section.hits),
    }
}

#[inline]
pub fn compact_lcov_reports(documents: &[String]) -> Result<String, LcovError> {
    let mut out = String::new();
    for (path, hits) in merge_documents(documents)? {
        writeln!(out, "SF:{path}").unwrap_or_default();
        for (line, count) in &hits.lines {
            writeln!(out, "DA:{line},{count}").unwrap_or_default();
        }
        for ((line, block, branch), taken) in &hits.branches {
            let taken = taken.map_or_else(|| "-".to_owned(), |count| count.to_string());
            writeln!(out, "BRDA:{line},{block},{branch},{taken}").unwrap_or_default();
        }
        if hits.branch_data {
            writeln!(out, "BRF:{}", hits.branches.len()).unwrap_or_default();
        }
        out.push_str("end_of_record\n");
    }
    Ok(out)
}

#[inline]
pub fn parse_lcov(report: &str) -> Result<BTreeMap<String, FileHits>, LcovError> {
    merge_documents([report])
}

#[inline]
pub fn merge_lcov_reports(documents: &[String]) -> Result<BTreeMap<String, FileHits>, LcovError> {
    merge_documents(documents)
}

pub(crate) fn merge_documents<I>(documents: I) -> Result<BTreeMap<String, FileHits>, LcovError>
where
    I: IntoIterator,
    I::Item: AsRef<str>,
{
    let mut merged: BTreeMap<String, FileHits> = BTreeMap::new();
    for document in documents {
        walk(document.as_ref(), false, |section| {
            merge_section(&mut merged, section);
        })?;
    }
    Ok(merged)
}

#[inline]
pub fn validate_lcov_report(report: &str) -> Result<(), LcovError> {
    walk(report, true, drop)
}

pub(crate) fn line_records(files: &BTreeMap<String, BTreeMap<u32, u64>>) -> String {
    let mut out = String::new();
    for (path, lines) in files {
        writeln!(out, "SF:{path}").unwrap_or_default();
        for (num, count) in lines {
            writeln!(out, "DA:{num},{count}").unwrap_or_default();
        }
        let hit = lines.values().filter(|count| **count > 0).count();
        writeln!(out, "LF:{}\nLH:{hit}\nend_of_record", lines.len()).unwrap_or_default();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_unions_duplicate_records() {
        let report = parse_lcov(
            "TN:\nSF:a.rs\nDA:1,0\nDA:2,3\nend_of_record\nSF:a.rs\nDA:1,2\nDA:3,1\nend_of_record\n",
        )
        .unwrap();
        assert_eq!(report["a.rs"].lines[&1], 2);
        assert_eq!(report["a.rs"].lines[&2], 3);
        assert_eq!(report["a.rs"].lines[&3], 1);
    }

    #[test]
    fn parses_checksum_suffix_and_ignores_summaries() {
        let report = parse_lcov(
            "TN:\nSF:a.rs\nFN:1,main\nFNDA:1,main\nFNF:1\nFNH:1\nBRDA:2,0,0,0\nBRF:1\nBRH:0\nDA:1,1,abcd1234\nLH:1\nLF:1\nend_of_record\n",
        )
        .unwrap();
        assert_eq!(report["a.rs"].lines.len(), 1);
        assert_eq!(report["a.rs"].lines[&1], 1);
    }

    #[test]
    fn a_compacted_report_parses_to_the_union_of_its_sources() {
        let documents = [
            "SF:a.rs\nDA:1,0\nDA:2,3\nBRDA:2,0,0,-\nBRDA:2,0,1,1\nBRF:2\nend_of_record\n",
            "SF:a.rs\nDA:1,2\nBRDA:2,0,0,4\nBRF:1\nend_of_record\nSF:b.rs\nBRF:0\nend_of_record\n",
            "SF:c.rs\nBRDA:1,0,0,-\nend_of_record\n",
        ]
        .map(str::to_owned);
        let compacted = compact_lcov_reports(&documents).unwrap();
        validate_lcov_report(&compacted).unwrap();
        assert_eq!(
            parse_lcov(&compacted).unwrap(),
            merge_lcov_reports(&documents).unwrap()
        );
    }

    #[test]
    fn empty_report_parses_to_empty_map() {
        assert!(parse_lcov("").unwrap().is_empty());
        assert!(parse_lcov("\n  \n").unwrap().is_empty());
    }

    #[test]
    fn rejects_da_outside_sf() {
        let err = parse_lcov("DA:1,1\n").unwrap_err();
        assert!(err.to_string().contains("outside any SF"), "{err}");
    }

    #[test]
    fn rejects_malformed_da_numbers() {
        drop(parse_lcov("SF:a.rs\nDA:x,1\nend_of_record\n").expect_err("expected an error"));
        drop(parse_lcov("SF:a.rs\nDA:1,x\nend_of_record\n").expect_err("expected an error"));
        drop(parse_lcov("SF:a.rs\nDA:1\nend_of_record\n").expect_err("expected an error"));
    }

    #[test]
    fn rejects_zero_line_number() {
        drop(parse_lcov("SF:a.rs\nDA:0,1\nend_of_record\n").expect_err("expected an error"));
    }

    #[test]
    fn rejects_empty_sf_path() {
        drop(parse_lcov("SF:\nDA:1,1\nend_of_record\n").expect_err("expected an error"));
    }

    #[test]
    fn retains_branch_records_with_taken_and_unevaluated() {
        let report = parse_lcov(
            "SF:a.rs\nDA:1,1\nBRDA:2,0,0,3\nBRDA:2,0,1,-\nBRF:2\nBRH:1\nend_of_record\n",
        )
        .unwrap();
        assert!(report["a.rs"].branch_data);
        assert_eq!(report["a.rs"].branches[&(2, 0, 0)], Some(3));
        assert_eq!(report["a.rs"].branches[&(2, 0, 1)], None);
    }

    #[test]
    fn marks_summary_only_section_as_branch_data() {
        let report =
            parse_lcov("SF:a.rs\nDA:1,1\nend_of_record\nSF:b.rs\nBRF:0\nBRH:0\nend_of_record\n")
                .unwrap();
        assert!(!report["a.rs"].branch_data);
        assert!(report["b.rs"].branch_data);
        assert!(report["b.rs"].branches.is_empty());
    }

    #[test]
    fn unions_duplicate_branch_records_with_max_winning() {
        let report = parse_lcov(
            "SF:a.rs\nDA:1,1\nBRDA:2,0,0,1\nBRDA:2,0,0,4\nBRDA:2,0,1,-\nBRDA:3,0,0,0\nBRDA:3,0,0,-\nend_of_record\n",
        )
        .unwrap();
        assert_eq!(report["a.rs"].branches[&(2, 0, 0)], Some(4));
        assert_eq!(report["a.rs"].branches[&(2, 0, 1)], None);
        assert_eq!(report["a.rs"].branches[&(3, 0, 0)], Some(0));
    }

    #[test]
    fn rejects_branch_records_outside_sf() {
        let err = parse_lcov("BRDA:1,0,0,1\nend_of_record\n").unwrap_err();
        assert!(err.to_string().contains("outside any SF"), "{err}");
        drop(parse_lcov("BRDA:x,0,0,1\nend_of_record\n").expect_err("expected an error"));
        drop(parse_lcov("BRF:1\nend_of_record\n").expect_err("expected an error"));
        drop(parse_lcov("BRH:1\nend_of_record\n").expect_err("expected an error"));
    }

    #[test]
    fn rejects_malformed_branch_records() {
        drop(parse_lcov("SF:a.rs\nBRDA:x,0,0,1\nend_of_record\n").expect_err("expected an error"));
        drop(parse_lcov("SF:a.rs\nBRDA:1,x,0,1\nend_of_record\n").expect_err("expected an error"));
        drop(parse_lcov("SF:a.rs\nBRDA:1,0,x,1\nend_of_record\n").expect_err("expected an error"));
        drop(parse_lcov("SF:a.rs\nBRDA:1,0,0,x\nend_of_record\n").expect_err("expected an error"));
        drop(parse_lcov("SF:a.rs\nBRDA:1,0,0\nend_of_record\n").expect_err("expected an error"));
        drop(
            parse_lcov("SF:a.rs\nBRDA:1,0,0,1,2\nend_of_record\n").expect_err("expected an error"),
        );
        drop(parse_lcov("SF:a.rs\nBRDA:0,0,0,1\nend_of_record\n").expect_err("expected an error"));
        let err = parse_lcov("SF:a.rs\nBRDA:1,0,0,x\nend_of_record\n").unwrap_err();
        assert!(err.to_string().contains("malformed LCOV BRDA"), "{err}");
    }

    #[test]
    fn rejects_branch_summary_mismatch() {
        let err = parse_lcov("SF:a.rs\nDA:1,1\nBRDA:2,0,0,1\nBRF:2\nend_of_record\n").unwrap_err();
        assert!(err.to_string().contains("declares 2"), "{err}");
        drop(
            parse_lcov("SF:a.rs\nDA:1,1\nBRDA:2,0,0,1\nBRF:0\nend_of_record\n")
                .expect_err("expected an error"),
        );
    }

    #[test]
    fn resets_branch_summary_between_duplicate_sections() {
        let report = parse_lcov(
            "SF:a.rs\nDA:1,1\nBRDA:1,0,0,1\nBRF:1\nend_of_record\nSF:a.rs\nDA:2,1\nBRDA:2,0,0,1\nBRF:1\nend_of_record\n",
        )
        .unwrap();
        assert_eq!(report["a.rs"].branches.len(), 2);
    }

    #[test]
    fn ignores_malformed_branch_summary_like_other_summaries() {
        let report = parse_lcov("SF:a.rs\nDA:1,1\nBRF:x\nBRDA:1,0,0,1\nend_of_record\n").unwrap();
        assert!(report["a.rs"].branch_data);
        assert_eq!(report["a.rs"].branches.len(), 1);
    }

    #[test]
    fn ignores_unknown_records_like_hand_parser() {
        let report = parse_lcov("SF:a.rs\nFOO:1,2\nDA:1,1\nend_of_record\n").unwrap();
        assert_eq!(report["a.rs"].lines[&1], 1);
    }

    #[test]
    fn strict_validator_requires_closed_sections() {
        validate_lcov_report("SF:/a.rs\nDA:1,1\nend_of_record\n").expect("expected success");
        drop(validate_lcov_report("").expect_err("expected an error"));
        drop(validate_lcov_report("SF:/a.rs\nDA:1,1\n").expect_err("expected an error"));
        drop(validate_lcov_report("SF:/a.rs\nSF:/b.rs\n").expect_err("expected an error"));
        drop(validate_lcov_report("end_of_record\n").expect_err("expected an error"));
        drop(validate_lcov_report("DA:1,1\nend_of_record\n").expect_err("expected an error"));
    }

    #[test]
    fn merges_documents_with_max_hits_winning() {
        let docs = [
            "SF:a.rs\nDA:1,0\nDA:2,1\nend_of_record\n".to_owned(),
            "SF:a.rs\nDA:1,3\nDA:3,0\nend_of_record\n".to_owned(),
        ];
        let merged = merge_lcov_reports(&docs).unwrap();
        assert_eq!(merged["a.rs"].lines[&1], 3);
        assert_eq!(merged["a.rs"].lines[&2], 1);
        assert_eq!(merged["a.rs"].lines[&3], 0);
        assert!(merge_lcov_reports(&[]).unwrap().is_empty());
        drop(merge_lcov_reports(&["DA:1,1\n".to_owned()]).expect_err("expected an error"));
    }

    #[test]
    fn skips_colonless_lines_and_suffix_end_markers() {
        let report = parse_lcov(
            "SF:a.rs\ngarbage line without colon\nDA:1,1\nend_of_record:trailing\nend_of_record\n",
        )
        .unwrap();
        assert_eq!(report["a.rs"].lines[&1], 1);
        validate_lcov_report("SF:/a.rs\ngarbage line without colon\nDA:1,1\nend_of_record\n")
            .unwrap();
    }

    #[test]
    fn rejects_malformed_da_outside_sf() {
        drop(parse_lcov("DA:x,1\nend_of_record\n").expect_err("expected an error"));
        drop(validate_lcov_report("DA:x,1\nend_of_record\n").expect_err("expected an error"));
    }

    #[test]
    fn merges_branch_records_with_max_taken_winning() {
        let docs = [
            "SF:a.rs\nDA:1,1\nBRDA:2,0,0,-\nend_of_record\n".to_owned(),
            "SF:a.rs\nDA:1,1\nBRDA:2,0,0,2\nBRDA:2,0,1,-\nend_of_record\n".to_owned(),
        ];
        let merged = merge_lcov_reports(&docs).unwrap();
        assert_eq!(merged["a.rs"].branches[&(2, 0, 0)], Some(2));
        assert_eq!(merged["a.rs"].branches[&(2, 0, 1)], None);
        assert!(merged["a.rs"].branch_data);
        let bare = ["SF:a.rs\nDA:1,1\nend_of_record\n".to_owned()];
        assert!(!merge_lcov_reports(&bare).unwrap()["a.rs"].branch_data);
    }

    #[test]
    fn validator_covers_empty_and_malformed_branches() {
        validate_lcov_report("SF:/a.rs\n\nDA:1,1\nend_of_record\n").expect("expected success");
        drop(validate_lcov_report("SF:\nDA:1,1\nend_of_record\n").expect_err("expected an error"));
        drop(
            validate_lcov_report("SF:/a.rs\nDA:0,1\nend_of_record\n")
                .expect_err("expected an error"),
        );
        drop(
            validate_lcov_report("SF:/a.rs\nDA:x,1\nend_of_record\n")
                .expect_err("expected an error"),
        );
        drop(
            validate_lcov_report("SF:/a.rs\nDA:1,x\nend_of_record\n")
                .expect_err("expected an error"),
        );
        drop(
            validate_lcov_report("SF:/a.rs\nDA:1\nend_of_record\n").expect_err("expected an error"),
        );
        validate_lcov_report("SF:/a.rs\nFOO:bad:bad\nDA:1,1\nend_of_record\n")
            .expect("expected success");
        validate_lcov_report("SF:/a.rs\nFN:1,main\nDA:1,1\nend_of_record\n")
            .expect("expected success");
        validate_lcov_report("SF:/a.rs\nDA:1,1\nend_of_record:trailing\nend_of_record\n").unwrap();
    }

    #[test]
    fn validator_accepts_matching_branch_summary() {
        validate_lcov_report(
            "SF:/a.rs\nDA:1,1\nBRDA:2,0,0,1\nBRDA:2,0,1,-\nBRF:2\nBRH:1\nend_of_record\n",
        )
        .unwrap();
        validate_lcov_report(
            "SF:/a.rs\nDA:1,1\nBRDA:1,0,0,1\nBRF:1\nend_of_record\nSF:/a.rs\nDA:2,1\nBRDA:2,0,0,1\nBRF:1\nend_of_record\n",
        )
        .unwrap();
    }

    #[test]
    fn validator_rejects_branch_summary_mismatch() {
        let err = validate_lcov_report("SF:/a.rs\nDA:1,1\nBRDA:2,0,0,1\nBRF:2\nend_of_record\n")
            .unwrap_err();
        assert!(err.to_string().contains("declares 2"), "{err}");
        assert!(
            validate_lcov_report("SF:/a.rs\nDA:1,1\nBRDA:2,0,0,1\nBRF:0\nend_of_record\n").is_err()
        );
    }

    #[test]
    fn validator_rejects_branch_records_outside_sf() {
        drop(validate_lcov_report("BRDA:1,0,0,1\nend_of_record\n").expect_err("expected an error"));
        drop(validate_lcov_report("BRDA:x,0,0,1\nend_of_record\n").expect_err("expected an error"));
        drop(validate_lcov_report("BRF:1\nend_of_record\n").expect_err("expected an error"));
        drop(validate_lcov_report("BRH:1\nend_of_record\n").expect_err("expected an error"));
    }

    #[test]
    fn validator_rejects_malformed_branch_records() {
        drop(
            validate_lcov_report("SF:/a.rs\nBRDA:x,0,0,1\nend_of_record\n")
                .expect_err("expected an error"),
        );
        drop(
            validate_lcov_report("SF:/a.rs\nBRDA:1,0,0,x\nend_of_record\n")
                .expect_err("expected an error"),
        );
        drop(
            validate_lcov_report("SF:/a.rs\nBRDA:0,0,0,1\nend_of_record\n")
                .expect_err("expected an error"),
        );
    }

    #[test]
    fn keeps_unterminated_and_empty_sections() {
        let report =
            parse_lcov("SF:a.rs\nDA:1,1\nBRF:3\nSF:b.rs\nDA:2,1\nSF:c.rs\nend_of_record\n")
                .unwrap();
        assert_eq!(report["a.rs"].lines[&1], 1);
        assert!(report["a.rs"].branch_data);
        assert_eq!(report["b.rs"].lines[&2], 1);
        assert!(report["c.rs"].lines.is_empty());
        let tail = parse_lcov("SF:a.rs\nDA:1,2\nend_of_record\nSF:a.rs\nDA:1,1\nDA:4,0\n").unwrap();
        assert_eq!(tail["a.rs"].lines[&1], 2);
        assert_eq!(tail["a.rs"].lines[&4], 0);
    }

    #[test]
    fn validator_names_the_broken_section_structure() {
        for (report, want) in [
            ("", LcovError::NoSfRecords),
            ("TN:\n", LcovError::NoSfRecords),
            ("SF:/a.rs\nSF:/b.rs\n", LcovError::SfBeforeEndOfRecord),
            ("SF:/a.rs\nDA:1,1\n", LcovError::SfWithoutEndOfRecord),
            ("end_of_record\n", LcovError::EndOfRecordOutsideSf),
            (
                "SF:/a.rs\nend_of_record\nend_of_record\n",
                LcovError::EndOfRecordOutsideSf,
            ),
            ("SF:/a.rs\nSF:\n", LcovError::EmptySfPath),
        ] {
            assert_eq!(validate_lcov_report(report), Err(want), "{report:?}");
        }
    }
}
