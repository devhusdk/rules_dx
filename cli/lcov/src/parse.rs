use alloc::collections::btree_map::Entry;
use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use core::iter;

use super::LcovError;
use lcov::Record;
use lcov::record::ParseRecordError;

pub type LcovFiles = BTreeMap<String, FileHits>;

const SUMMARIES: [&str; 8] = ["BRF", "BRH", "FNF", "FNH", "LF", "LH", "MCF", "MCH"];

#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
pub struct FunctionHits {
    pub count: u64,
    pub end_line: Option<u32>,
}

impl FunctionHits {
    fn merge(&mut self, other: &Self) {
        self.count = self.count.saturating_add(other.count);
        self.end_line = self.end_line.max(other.end_line);
    }
}

pub type ConditionKey = (u32, String, u32, String, bool);

#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
pub struct ConditionHits {
    pub count: u64,
    pub excluded: bool,
}

impl ConditionHits {
    fn merge(&mut self, other: &Self) {
        self.count = self.count.saturating_add(other.count);
        self.excluded = self.excluded || other.excluded;
    }
}

#[derive(Debug, Default, PartialEq, Eq, Clone)]
pub struct FileHits {
    pub branch_data: bool,
    pub branches: BTreeMap<(u32, u32, u32), Option<u64>>,
    pub checksums: BTreeMap<u32, String>,
    pub condition_data: bool,
    pub conditions: BTreeMap<ConditionKey, ConditionHits>,
    pub function_data: bool,
    pub functions: BTreeMap<(String, Option<u32>), FunctionHits>,
    pub lines: BTreeMap<u32, u64>,
    pub other_records: BTreeSet<String>,
}

impl FileHits {
    #[inline]
    pub fn merge(&mut self, other: Self) {
        for (line, count) in other.lines {
            let cell = self.lines.entry(line).or_insert(0);
            *cell = cell.saturating_add(count);
        }
        for (id, taken) in other.branches {
            let cell = self.branches.entry(id).or_insert(None);
            *cell = sum_counts(*cell, taken);
        }
        for (key, function) in other.functions {
            self.functions.entry(key).or_default().merge(&function);
        }
        for (key, condition) in other.conditions {
            self.conditions.entry(key).or_default().merge(&condition);
        }
        for (line, checksum) in other.checksums {
            let _unused = self.checksums.entry(line).or_insert(checksum);
        }
        self.other_records.extend(other.other_records);
        self.branch_data = self.branch_data || other.branch_data;
        self.condition_data = self.condition_data || other.condition_data;
        self.function_data = self.function_data || other.function_data;
    }

    fn add_function(&mut self, name: String, start: Option<u32>, function: &FunctionHits) {
        self.functions
            .entry((name, start))
            .or_default()
            .merge(function);
    }
}

fn sum_counts(held: Option<u64>, next: Option<u64>) -> Option<u64> {
    match (held, next) {
        (Some(current), Some(seen)) => Some(current.saturating_add(seen)),
        (Some(current), None) => Some(current),
        (None, taken) => taken,
    }
}

#[derive(Default)]
struct NamedFunction {
    counts: Vec<u64>,
    lines: Vec<(u32, Option<u32>)>,
}

struct Section {
    aliases: Vec<(u32, u64, String)>,
    branch_declared: Option<u32>,
    branch_recorded: usize,
    function_lines: BTreeMap<u32, (u32, Option<u32>)>,
    functions: BTreeMap<String, NamedFunction>,
    hits: FileHits,
    path: String,
}

impl Section {
    fn open(path: String) -> Self {
        Self {
            aliases: Vec::new(),
            branch_declared: None,
            branch_recorded: 0,
            function_lines: BTreeMap::new(),
            functions: BTreeMap::new(),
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
                checksum,
            } => {
                if lineno == 0 {
                    return Err(LcovError::MalformedLineNumber {
                        path: self.path.clone(),
                        line: line.to_owned(),
                    });
                }
                let slot = self.hits.lines.entry(lineno).or_insert(0);
                *slot = slot.saturating_add(count);
                if let Some(text) = checksum {
                    let _unused = self.hits.checksums.entry(lineno).or_insert(text);
                }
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
                *cell = sum_counts(*cell, taken);
                self.branch_recorded += 1;
            }
            Record::BranchesFound { found } => {
                self.hits.branch_data = true;
                self.branch_declared = Some(found);
            }
            Record::BranchesHit { hit: _hit } => self.hits.branch_data = true,
            Record::FunctionName { name, start_line } => {
                self.hits.function_data = true;
                let (end_line, function) = split_end_line(name);
                let named = self.functions.entry(function).or_default();
                named.lines.push((start_line, end_line));
            }
            Record::FunctionData { name, count } => {
                self.hits.function_data = true;
                self.functions.entry(name).or_default().counts.push(count);
            }
            Record::FunctionsFound { .. } | Record::FunctionsHit { .. } => {
                self.hits.function_data = true;
            }
            _ => {}
        }
        Ok(())
    }

    fn add_extension(&mut self, line: &str) {
        let (kind, fields) = line.split_once(':').unwrap_or((line, ""));
        let read = match kind {
            "FNL" => self.add_function_line(fields),
            "FNA" => self.add_alias(fields),
            "MCDC" => self.add_condition(fields),
            _ => None,
        };
        self.hits.condition_data =
            self.hits.condition_data || matches!(kind, "MCDC" | "MCF" | "MCH");
        if read.is_none() && !SUMMARIES.contains(&kind) {
            let _unused = self.hits.other_records.insert(line.to_owned());
        }
    }

    fn add_function_line(&mut self, fields: &str) -> Option<()> {
        let mut parts = fields.split(',');
        let index = function_index(parts.next()?)?;
        let start = parts.next()?.parse().ok()?;
        let end = match parts.next() {
            Some(text) => Some(text.parse().ok()?),
            None => None,
        };
        let _unused = self.function_lines.insert(index, (start, end));
        self.hits.function_data = true;
        Some(())
    }

    fn add_alias(&mut self, fields: &str) -> Option<()> {
        let mut parts = fields.splitn(3, ',');
        let index = function_index(parts.next()?)?;
        let count = parts.next()?.parse().ok()?;
        self.aliases.push((index, count, parts.next()?.to_owned()));
        self.hits.function_data = true;
        Some(())
    }

    fn add_condition(&mut self, fields: &str) -> Option<()> {
        let mut parts = fields.splitn(6, ',');
        let line = parts.next()?.parse().ok()?;
        let size = parts.next()?;
        let when_false = match parts.next()? {
            "t" => false,
            "f" => true,
            _ => return None,
        };
        let count = parts.next()?.parse().ok()?;
        let index = parts.next()?.parse().ok()?;
        let group = size.strip_prefix('U').unwrap_or(size);
        let expression = parts.next()?.to_owned();
        let key = (line, group.to_owned(), index, expression, when_false);
        let condition = ConditionHits {
            count,
            excluded: group != size,
        };
        self.hits
            .conditions
            .entry(key)
            .or_default()
            .merge(&condition);
        Some(())
    }

    fn finish(self) -> (String, FileHits) {
        let mut hits = self.hits;
        for (name, NamedFunction { counts, lines }) in self.functions {
            for &(start, end_line) in &lines {
                let declared = FunctionHits { count: 0, end_line };
                hits.add_function(name.clone(), Some(start), &declared);
            }
            for (count, line) in counts.into_iter().zip(repeated(&lines)) {
                let called = FunctionHits {
                    count,
                    end_line: None,
                };
                hits.add_function(name.clone(), line.map(|(start, _)| start), &called);
            }
        }
        let mut unnamed = self.function_lines.clone();
        for (index, count, name) in self.aliases {
            let _unused = unnamed.remove(&index);
            let line = self.function_lines.get(&index).copied();
            let function = FunctionHits {
                count,
                end_line: line.and_then(|(_, end)| end),
            };
            hits.add_function(name, line.map(|(start, _)| start), &function);
        }
        for (index, (start, end)) in unnamed {
            let end_field = end.map_or_else(String::new, |line| format!(",{line}"));
            let _unused = hits
                .other_records
                .insert(format!("FNL:{index},{start}{end_field}"));
        }
        (self.path, hits)
    }
}

fn repeated(lines: &[(u32, Option<u32>)]) -> impl Iterator<Item = Option<(u32, Option<u32>)>> {
    let mut cycle = lines.iter().copied().cycle();
    iter::from_fn(move || Some(cycle.next()))
}

fn function_index(field: &str) -> Option<u32> {
    let digits = field
        .find(|letter: char| !letter.is_ascii_digit())
        .map_or(field, |end| field.split_at(end).0);
    digits.parse().ok()
}

fn split_end_line(name: String) -> (Option<u32>, String) {
    if let Some((end, function)) = name.split_once(',')
        && let Ok(end_line) = end.parse()
    {
        return (Some(end_line), function.to_owned());
    }
    (None, name)
}

fn record_kind(line: &str) -> &str {
    line.split_once(':').map_or("", |(key, _)| key)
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
    let kind = record_kind(line);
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

fn walk(
    report: &str,
    strict: bool,
    mut close: impl FnMut(String, FileHits),
) -> Result<(), LcovError> {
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
                    let (closed, hits) = section.finish();
                    close(closed, hits);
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
                    let (closed, hits) = unclosed.finish();
                    close(closed, hits);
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
                if let Some(section) = current.as_mut() {
                    section.add_extension(line);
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
        let (closed, hits) = unclosed.finish();
        close(closed, hits);
    }
    Ok(())
}

fn merge_file(files: &mut LcovFiles, path: String, hits: FileHits) {
    match files.entry(path) {
        Entry::Vacant(slot) => {
            let _unused = slot.insert(hits);
        }
        Entry::Occupied(mut slot) => slot.get_mut().merge(hits),
    }
}

#[inline]
pub fn merge_lcov_files(files: &mut LcovFiles, other: LcovFiles) {
    for (path, hits) in other {
        merge_file(files, path, hits);
    }
}

#[inline]
#[must_use]
pub fn render_lcov(files: &LcovFiles) -> String {
    let mut out = String::new();
    for (path, hits) in files {
        write_file(&mut out, path, hits);
    }
    out
}

fn write_file(out: &mut String, path: &str, hits: &FileHits) {
    writeln!(out, "SF:{path}").unwrap_or_default();
    for record in &hits.other_records {
        writeln!(out, "{record}").unwrap_or_default();
    }
    if hits.function_data {
        write_functions(out, &hits.functions);
    }
    if hits.condition_data {
        write_conditions(out, &hits.conditions);
    }
    for ((line, block, branch), taken) in &hits.branches {
        write!(out, "BRDA:{line},{block},{branch},").unwrap_or_default();
        match *taken {
            Some(count) => writeln!(out, "{count}").unwrap_or_default(),
            None => out.push_str("-\n"),
        }
    }
    if hits.branch_data {
        let found = hits.branches.len();
        let hit = hits
            .branches
            .values()
            .filter(|taken| is_hit(**taken))
            .count();
        writeln!(out, "BRF:{found}\nBRH:{hit}").unwrap_or_default();
    }
    for (line, count) in &hits.lines {
        write!(out, "DA:{line},{count}").unwrap_or_default();
        if let Some(checksum) = hits.checksums.get(line) {
            write!(out, ",{checksum}").unwrap_or_default();
        }
        out.push('\n');
    }
    let found = hits.lines.len();
    let hit = hits.lines.values().filter(|count| **count > 0).count();
    writeln!(out, "LF:{found}\nLH:{hit}\nend_of_record").unwrap_or_default();
}

fn write_functions(out: &mut String, functions: &BTreeMap<(String, Option<u32>), FunctionHits>) {
    let mut rows: Vec<(&str, Option<u32>, FunctionHits)> = Vec::new();
    for ((name, start), function) in functions {
        match rows.last_mut() {
            Some((held, line @ None, hits)) if *held == name.as_str() => {
                *line = *start;
                hits.merge(function);
            }
            _ => rows.push((name, *start, *function)),
        }
    }
    for (name, line, function) in &rows {
        if let Some(start) = *line {
            write!(out, "FN:{start},").unwrap_or_default();
            if let Some(end_line) = function.end_line {
                write!(out, "{end_line},").unwrap_or_default();
            }
            writeln!(out, "{name}").unwrap_or_default();
        }
    }
    for (name, _, function) in &rows {
        writeln!(out, "FNDA:{},{name}", function.count).unwrap_or_default();
    }
    let found = rows.len();
    let hit = rows
        .iter()
        .filter(|(_, _, function)| function.count > 0)
        .count();
    writeln!(out, "FNF:{found}\nFNH:{hit}").unwrap_or_default();
}

fn write_conditions(out: &mut String, conditions: &BTreeMap<ConditionKey, ConditionHits>) {
    for ((line, group, index, expression, when_false), condition) in conditions {
        let excluded = if condition.excluded { "U" } else { "" };
        let sense = if *when_false { "f" } else { "t" };
        let count = condition.count;
        writeln!(
            out,
            "MCDC:{line},{excluded}{group},{sense},{count},{index},{expression}"
        )
        .unwrap_or_default();
    }
    let found = conditions.len();
    let hit = conditions
        .values()
        .filter(|condition| condition.count > 0)
        .count();
    writeln!(out, "MCF:{found}\nMCH:{hit}").unwrap_or_default();
}

fn is_hit(count: Option<u64>) -> bool {
    count.is_some_and(|hits| hits > 0)
}

#[inline]
pub fn parse_lcov(report: &str) -> Result<LcovFiles, LcovError> {
    merge_documents([report])
}

#[inline]
pub fn merge_lcov_reports(documents: &[String]) -> Result<LcovFiles, LcovError> {
    merge_documents(documents)
}

pub(crate) fn merge_documents<I>(documents: I) -> Result<LcovFiles, LcovError>
where
    I: IntoIterator,
    I::Item: AsRef<str>,
{
    let mut merged = LcovFiles::new();
    for document in documents {
        walk(document.as_ref(), false, |path, hits| {
            merge_file(&mut merged, path, hits);
        })?;
    }
    Ok(merged)
}

#[inline]
pub fn read_lcov_report(report: &str) -> Result<LcovFiles, LcovError> {
    let mut files = LcovFiles::new();
    walk(report, true, |path, hits| {
        merge_file(&mut files, path, hits);
    })?;
    Ok(files)
}

pub(crate) fn line_records(files: BTreeMap<String, BTreeMap<u32, u64>>) -> String {
    let mut out = String::new();
    for (path, lines) in files {
        let hits = FileHits {
            lines,
            ..FileHits::default()
        };
        write_file(&mut out, &path, &hits);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn validate(report: &str) -> Result<(), LcovError> {
        read_lcov_report(report).map(drop)
    }

    #[test]
    fn parses_and_sums_duplicate_records() {
        let report = parse_lcov(
            "TN:\nSF:a.rs\nDA:1,0\nDA:2,3\nend_of_record\nSF:a.rs\nDA:1,2\nDA:2,4\nDA:3,1\nend_of_record\n",
        )
        .unwrap();
        assert_eq!(report["a.rs"].lines[&1], 2);
        assert_eq!(report["a.rs"].lines[&2], 7);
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
    fn two_reports_of_one_file_render_as_one_record_with_summed_hits() {
        let first = "TN:one\nSF:a.rs\nVER:7\nFN:1,9,main\nFN:4,map<K, V>\nFNDA:2,main\nFNDA:0,map<K, V>\nFNF:2\nFNH:1\nBRDA:2,0,0,3\nBRDA:2,0,1,-\nBRDA:3,0,0,0\nBRF:3\nBRH:1\nDA:1,2,c1\nDA:2,0\nDA:3,0\nLF:3\nLH:1\nend_of_record\n";
        let second = "TN:two\nSF:a.rs\nVER:7\nFN:1,9,main\nFN:12,late\nFNDA:5,main\nFNDA:1,late\nFNF:2\nFNH:2\nBRDA:2,0,0,4\nBRDA:2,0,1,1\nBRDA:3,0,0,-\nBRF:3\nBRH:2\nDA:1,3,c1\nDA:2,6\nDA:12,1\nLF:3\nLH:3\nend_of_record\nSF:b.rs\nDA:1,0\nFNF:0\nBRF:0\nLF:1\nLH:0\nend_of_record\n";
        let want = "SF:a.rs\nVER:7\nFN:12,late\nFN:1,9,main\nFN:4,map<K, V>\nFNDA:1,late\nFNDA:7,main\nFNDA:0,map<K, V>\nFNF:3\nFNH:2\nBRDA:2,0,0,7\nBRDA:2,0,1,1\nBRDA:3,0,0,0\nBRF:3\nBRH:2\nDA:1,5,c1\nDA:2,6\nDA:3,0\nDA:12,1\nLF:4\nLH:3\nend_of_record\nSF:b.rs\nFNF:0\nFNH:0\nBRF:0\nBRH:0\nDA:1,0\nLF:1\nLH:0\nend_of_record\n";
        for (left, right) in [(first, second), (second, first)] {
            let mut files = read_lcov_report(left).unwrap();
            merge_lcov_files(&mut files, read_lcov_report(right).unwrap());
            let rendered = render_lcov(&files);
            assert_eq!(rendered, want);
            assert_eq!(read_lcov_report(&rendered).unwrap(), files);
        }
    }

    fn merged(reports: &[&str]) -> String {
        let mut files = LcovFiles::new();
        for report in reports {
            merge_lcov_files(&mut files, read_lcov_report(report).unwrap());
        }
        let rendered = render_lcov(&files);
        assert_eq!(render_lcov(&read_lcov_report(&rendered).unwrap()), rendered);
        rendered
    }

    #[test]
    fn sums_indexed_function_and_condition_records() {
        let first = "SF:a.c\nFNL:0,1,3\nFNA:0,2,main\nFNF:1\nFNH:1\nMCDC:2,2,t,1,0,a\nMCDC:2,2,f,0,0,a\nMCF:2\nMCH:1\nDA:1,2\nend_of_record\n";
        let second = "SF:a.c\nFNL:0,7,9\nFNA:0,0,late\nFNL:1,1,3\nFNA:1,5,main\nFNA:1,1,alias<K, V>\nFNF:3\nFNH:2\nMCDC:2,2,t,3,0,a\nMCDC:2,2,f,4,0,a\nMCF:2\nMCH:2\nDA:1,6\nend_of_record\n";
        let alone = "SF:a.c\nFN:1,3,main\nFNDA:2,main\nFNF:1\nFNH:1\nMCDC:2,2,t,1,0,a\nMCDC:2,2,f,0,0,a\nMCF:2\nMCH:1\nDA:1,2\nLF:1\nLH:1\nend_of_record\n";
        let both = "SF:a.c\nFN:1,3,alias<K, V>\nFN:7,9,late\nFN:1,3,main\nFNDA:1,alias<K, V>\nFNDA:0,late\nFNDA:7,main\nFNF:3\nFNH:2\nMCDC:2,2,t,4,0,a\nMCDC:2,2,f,4,0,a\nMCF:2\nMCH:2\nDA:1,8\nLF:1\nLH:1\nend_of_record\n";
        assert_eq!(merged(&[first]), alone);
        assert_eq!(merged(&[first, second]), both);
        assert_eq!(merged(&[second, first]), both);
    }

    #[test]
    fn keeps_functions_that_share_a_name_apart() {
        let two = "SF:a.js\nFN:3,render\nFN:12,render\nFNF:2\nFNH:1\nFNDA:4,render\nFNDA:0,render\nend_of_record\n";
        let nameless_line = "SF:a.js\nFNDA:3,render\nend_of_record\n";
        let record = |count: u32| {
            format!(
                "SF:a.js\nFN:3,render\nFN:12,render\nFNDA:{count},render\nFNDA:0,render\nFNF:2\nFNH:1\nLF:0\nLH:0\nend_of_record\n"
            )
        };
        assert_eq!(merged(&[two]), record(4));
        assert_eq!(merged(&[two, two]), record(8));
        assert_eq!(merged(&[two, nameless_line]), record(7));
    }

    #[test]
    fn keeps_a_function_record_it_cannot_read() {
        let files = read_lcov_report("SF:a.rs\nFNDA:x,main\nDA:1,1\nend_of_record\n").unwrap();
        assert_eq!(
            render_lcov(&files),
            "SF:a.rs\nFNDA:x,main\nDA:1,1\nLF:1\nLH:1\nend_of_record\n"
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
    fn sums_duplicate_branch_records() {
        let report = parse_lcov(
            "SF:a.rs\nDA:1,1\nBRDA:2,0,0,1\nBRDA:2,0,0,4\nBRDA:2,0,1,-\nBRDA:3,0,0,0\nBRDA:3,0,0,-\nend_of_record\n",
        )
        .unwrap();
        assert_eq!(report["a.rs"].branches[&(2, 0, 0)], Some(5));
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
        validate("SF:/a.rs\nDA:1,1\nend_of_record\n").expect("expected success");
        drop(validate("").expect_err("expected an error"));
        drop(validate("SF:/a.rs\nDA:1,1\n").expect_err("expected an error"));
        drop(validate("SF:/a.rs\nSF:/b.rs\n").expect_err("expected an error"));
        drop(validate("end_of_record\n").expect_err("expected an error"));
        drop(validate("DA:1,1\nend_of_record\n").expect_err("expected an error"));
    }

    #[test]
    fn merges_documents_with_summed_hits() {
        let docs = [
            "SF:a.rs\nDA:1,2\nDA:2,1\nend_of_record\n".to_owned(),
            "SF:a.rs\nDA:1,3\nDA:3,0\nend_of_record\n".to_owned(),
        ];
        let merged = merge_lcov_reports(&docs).unwrap();
        assert_eq!(merged["a.rs"].lines[&1], 5);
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
        validate("SF:/a.rs\ngarbage line without colon\nDA:1,1\nend_of_record\n").unwrap();
    }

    #[test]
    fn rejects_malformed_da_outside_sf() {
        drop(parse_lcov("DA:x,1\nend_of_record\n").expect_err("expected an error"));
        drop(validate("DA:x,1\nend_of_record\n").expect_err("expected an error"));
    }

    #[test]
    fn merges_branch_records_that_were_not_evaluated() {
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
        validate("SF:/a.rs\n\nDA:1,1\nend_of_record\n").expect("expected success");
        drop(validate("SF:\nDA:1,1\nend_of_record\n").expect_err("expected an error"));
        drop(validate("SF:/a.rs\nDA:0,1\nend_of_record\n").expect_err("expected an error"));
        drop(validate("SF:/a.rs\nDA:x,1\nend_of_record\n").expect_err("expected an error"));
        drop(validate("SF:/a.rs\nDA:1,x\nend_of_record\n").expect_err("expected an error"));
        drop(validate("SF:/a.rs\nDA:1\nend_of_record\n").expect_err("expected an error"));
        validate("SF:/a.rs\nFOO:bad:bad\nDA:1,1\nend_of_record\n").expect("expected success");
        validate("SF:/a.rs\nFN:1,main\nDA:1,1\nend_of_record\n").expect("expected success");
        validate("SF:/a.rs\nDA:1,1\nend_of_record:trailing\nend_of_record\n").unwrap();
    }

    #[test]
    fn validator_accepts_matching_branch_summary() {
        validate("SF:/a.rs\nDA:1,1\nBRDA:2,0,0,1\nBRDA:2,0,1,-\nBRF:2\nBRH:1\nend_of_record\n")
            .unwrap();
        validate(
            "SF:/a.rs\nDA:1,1\nBRDA:1,0,0,1\nBRF:1\nend_of_record\nSF:/a.rs\nDA:2,1\nBRDA:2,0,0,1\nBRF:1\nend_of_record\n",
        )
        .unwrap();
    }

    #[test]
    fn validator_rejects_branch_summary_mismatch() {
        let err = validate("SF:/a.rs\nDA:1,1\nBRDA:2,0,0,1\nBRF:2\nend_of_record\n").unwrap_err();
        assert!(err.to_string().contains("declares 2"), "{err}");
        drop(
            validate("SF:/a.rs\nDA:1,1\nBRDA:2,0,0,1\nBRF:0\nend_of_record\n")
                .expect_err("expected an error"),
        );
    }

    #[test]
    fn validator_rejects_branch_records_outside_sf() {
        drop(validate("BRDA:1,0,0,1\nend_of_record\n").expect_err("expected an error"));
        drop(validate("BRDA:x,0,0,1\nend_of_record\n").expect_err("expected an error"));
        drop(validate("BRF:1\nend_of_record\n").expect_err("expected an error"));
        drop(validate("BRH:1\nend_of_record\n").expect_err("expected an error"));
    }

    #[test]
    fn validator_rejects_malformed_branch_records() {
        drop(validate("SF:/a.rs\nBRDA:x,0,0,1\nend_of_record\n").expect_err("expected an error"));
        drop(validate("SF:/a.rs\nBRDA:1,0,0,x\nend_of_record\n").expect_err("expected an error"));
        drop(validate("SF:/a.rs\nBRDA:0,0,0,1\nend_of_record\n").expect_err("expected an error"));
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
        assert_eq!(tail["a.rs"].lines[&1], 3);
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
            assert_eq!(validate(report), Err(want), "{report:?}");
        }
    }

    #[test]
    fn a_malformed_record_outside_a_section_is_named_by_its_kind() {
        for (report, want) in [
            (
                "DA:x\n",
                LcovError::DaOutsideSf {
                    line: "DA:x".to_owned(),
                },
            ),
            (
                "BRDA:x\n",
                LcovError::BranchOutsideSf {
                    line: "BRDA:x".to_owned(),
                },
            ),
        ] {
            assert_eq!(validate(report), Err(want), "{report:?}");
        }
    }
}
