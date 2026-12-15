use alloc::collections::BTreeMap;
use core::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

const GENERATED_SUFFIXES: [&str; 2] = [".cudafe1.cpp", ".cudafe1.stub.c"];

pub(crate) struct LineMap {
    lines: Vec<Option<(String, u64)>>,
}

impl LineMap {
    #[must_use]
    pub(crate) fn lookup(&self, line: u64) -> Option<(&str, u64)> {
        let index = usize::try_from(line.checked_sub(1)?).ok()?;
        let entry = self.lines.get(index)?.as_ref()?;
        Some((entry.0.as_str(), entry.1))
    }

    #[must_use]
    pub(crate) fn parse(text: &str) -> Self {
        let mut lines = Vec::new();
        let mut current: Option<(String, u64)> = None;
        for line in text.lines() {
            if let Some((number, marked)) = marker(line) {
                let file = marked.or_else(|| current.as_ref().map(|entry| entry.0.clone()));
                current = file.map(|name| (name, number));
                lines.push(None);
                continue;
            }
            lines.push(current.clone());
            if let Some((_, ref mut next)) = current {
                *next = next.saturating_add(1);
            }
        }
        Self { lines }
    }
}

enum Placed {
    Branch((u64, String, String), Option<u64>),
    Function(u64, String, u64),
    Line(u64, u64),
}

#[derive(Default)]
struct Record {
    branches: BTreeMap<(u64, String, String), Option<u64>>,
    function_hits: BTreeMap<String, u64>,
    functions: BTreeMap<String, u64>,
    lines: BTreeMap<u64, u64>,
    preamble: Vec<String>,
}

impl Record {
    fn absorb(&mut self, line: &str) {
        if let Some(rest) = line.strip_prefix("FN:") {
            if let Some((number_text, name)) = rest.split_once(',')
                && let Ok(number) = number_text.parse()
            {
                let _previous = self.functions.insert(name.to_owned(), number);
            }
            return;
        }
        if let Some(rest) = line.strip_prefix("FNDA:") {
            if let Some((count_text, name)) = rest.split_once(',')
                && let Ok(count) = count_text.parse()
            {
                self.hit_function(name, count);
            }
            return;
        }
        if let Some(rest) = line.strip_prefix("DA:") {
            let mut parts = rest.split(',');
            if let (Some(Ok(number)), Some(Ok(count))) =
                (parts.next().map(str::parse), parts.next().map(str::parse))
            {
                self.hit_line(number, count);
            }
            return;
        }
        if let Some(rest) = line.strip_prefix("BRDA:") {
            let mut parts = rest.splitn(4, ',');
            if let (Some(number_text), Some(block), Some(branch), Some(taken)) =
                (parts.next(), parts.next(), parts.next(), parts.next())
                && let Ok(number) = number_text.parse()
            {
                self.take_branch(
                    (number, block.to_owned(), branch.to_owned()),
                    taken.parse().ok(),
                );
            }
            return;
        }
        if !is_total(line) {
            self.preamble.push(line.to_owned());
        }
    }

    fn hit_function(&mut self, name: &str, count: u64) {
        let hits = self.function_hits.entry(name.to_owned()).or_default();
        *hits = (*hits).max(count);
    }

    fn hit_line(&mut self, line: u64, count: u64) {
        let hits = self.lines.entry(line).or_default();
        *hits = (*hits).max(count);
    }

    fn merge(&mut self, other: Self) {
        for (name, line) in other.functions {
            let _slot = self.functions.entry(name).or_insert(line);
        }
        for (name, count) in other.function_hits {
            self.hit_function(&name, count);
        }
        for (line, count) in other.lines {
            self.hit_line(line, count);
        }
        for (key, taken) in other.branches {
            self.take_branch(key, taken);
        }
    }

    fn parse(body: &[&str]) -> Self {
        let mut record = Self::default();
        for line in body {
            record.absorb(line);
        }
        record
    }

    fn remap_into(
        &self,
        map: &LineMap,
        targets: &mut BTreeMap<String, Self>,
        order: &mut Vec<String>,
    ) {
        let mut target = |generated: &str| -> Option<String> {
            let file = kept_target(generated)?;
            if !targets.contains_key(&file) {
                order.push(file.clone());
                let _previous = targets.insert(
                    file.clone(),
                    Self {
                        preamble: self.preamble.clone(),
                        ..Self::default()
                    },
                );
            }
            Some(file)
        };
        let mut placed = Vec::new();
        for (&line, &count) in &self.lines {
            if let Some((origin, number)) = map.lookup(line)
                && let Some(file) = target(origin)
            {
                placed.push((file, Placed::Line(number, count)));
            }
        }
        for (name, &line) in &self.functions {
            if let Some((origin, number)) = map.lookup(line)
                && let Some(file) = target(origin)
            {
                let count = self.function_hits.get(name).copied().unwrap_or(0);
                placed.push((file, Placed::Function(number, name.clone(), count)));
            }
        }
        for (key, &taken) in &self.branches {
            if let Some((origin, number)) = map.lookup(key.0)
                && let Some(file) = target(origin)
            {
                placed.push((
                    file,
                    Placed::Branch((number, key.1.clone(), key.2.clone()), taken),
                ));
            }
        }
        for (file, item) in placed {
            let Some(record) = targets.get_mut(&file) else {
                continue;
            };
            match item {
                Placed::Branch(key, taken) => record.take_branch(key, taken),
                Placed::Function(number, name, count) => {
                    let _slot = record.functions.entry(name.clone()).or_insert(number);
                    record.hit_function(&name, count);
                }
                Placed::Line(number, count) => record.hit_line(number, count),
            }
        }
    }

    fn render(&self, out: &mut String, source: &str) {
        for line in &self.preamble {
            writeln!(out, "{line}").unwrap_or_default();
        }
        writeln!(out, "SF:{source}").unwrap_or_default();
        for (name, line) in &self.functions {
            writeln!(out, "FN:{line},{name}").unwrap_or_default();
        }
        for (name, count) in &self.function_hits {
            writeln!(out, "FNDA:{count},{name}").unwrap_or_default();
        }
        writeln!(out, "FNF:{}", self.functions.len()).unwrap_or_default();
        writeln!(
            out,
            "FNH:{}",
            self.function_hits
                .values()
                .filter(|&&count| count > 0)
                .count()
        )
        .unwrap_or_default();
        for (key, taken) in &self.branches {
            let shown = taken.map_or_else(|| "-".to_owned(), |hits| hits.to_string());
            writeln!(out, "BRDA:{},{},{},{shown}", key.0, key.1, key.2).unwrap_or_default();
        }
        writeln!(out, "BRF:{}", self.branches.len()).unwrap_or_default();
        writeln!(
            out,
            "BRH:{}",
            self.branches
                .values()
                .filter(|taken| taken.is_some_and(|hits| hits > 0))
                .count()
        )
        .unwrap_or_default();
        for (line, count) in &self.lines {
            writeln!(out, "DA:{line},{count}").unwrap_or_default();
        }
        writeln!(out, "LF:{}", self.lines.len()).unwrap_or_default();
        writeln!(
            out,
            "LH:{}",
            self.lines.values().filter(|&&count| count > 0).count()
        )
        .unwrap_or_default();
        writeln!(out, "end_of_record").unwrap_or_default();
    }

    fn take_branch(&mut self, key: (u64, String, String), taken: Option<u64>) {
        let slot = self.branches.entry(key).or_default();
        *slot = match (*slot, taken) {
            (Some(old), Some(new)) => Some(old.max(new)),
            (old, new) => old.or(new),
        };
    }
}

fn is_total(line: &str) -> bool {
    ["FNF:", "FNH:", "BRF:", "BRH:", "LF:", "LH:"]
        .iter()
        .any(|prefix| line.starts_with(prefix))
}

fn kept_target(file: &str) -> Option<String> {
    let slashed = file.replace('\\', "/");
    let relative = slashed.strip_prefix("./").unwrap_or(&slashed);
    let dropped = relative.starts_with('<')
        || relative.starts_with('/')
        || relative.get(1..2) == Some(":")
        || relative.starts_with("external/")
        || relative.contains("/external/");
    (!dropped).then(|| relative.to_owned())
}

fn marker(line: &str) -> Option<(u64, Option<String>)> {
    let after_hash = line.trim_start().strip_prefix('#')?.trim_start();
    let directive = after_hash.strip_prefix("line").unwrap_or(after_hash);
    if !directive.starts_with([' ', '\t']) && !directive.starts_with(|ch: char| ch.is_ascii_digit())
    {
        return None;
    }
    let args = directive.trim_start();
    let digits = args
        .find(|ch: char| !ch.is_ascii_digit())
        .unwrap_or(args.len());
    let (number_text, after_number) = args.split_at_checked(digits)?;
    let number = number_text.parse().ok()?;
    let tail = after_number.trim_start();
    let Some(quoted) = tail.strip_prefix('"') else {
        return tail.is_empty().then_some((number, None));
    };
    let end = quoted.find('"')?;
    let (file, _) = quoted.split_at_checked(end)?;
    Some((number, Some(file.to_owned())))
}

fn is_generated(source: &str) -> bool {
    GENERATED_SUFFIXES
        .iter()
        .any(|suffix| source.ends_with(suffix))
}

#[must_use]
pub(crate) fn remap(report: String, locate: &dyn Fn(&str) -> Option<PathBuf>) -> String {
    let has_generated = report
        .lines()
        .filter_map(|line| line.strip_prefix("SF:"))
        .any(|source| is_generated(source.trim_end()));
    if !has_generated {
        return report;
    }
    remap_generated(&report, locate).unwrap_or(report)
}

fn remap_generated(report: &str, locate: &dyn Fn(&str) -> Option<PathBuf>) -> Option<String> {
    let mut out = String::new();
    let mut records: BTreeMap<String, Record> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut generated: Vec<(Record, LineMap)> = Vec::new();
    let mut body: Vec<&str> = Vec::new();
    let mut source: Option<&str> = None;
    let mut changed = false;
    for line in report.lines() {
        if let Some(file) = line.strip_prefix("SF:") {
            source = Some(file.trim_end());
        } else if line == "end_of_record" {
            let record = Record::parse(&body);
            body.clear();
            let Some(sf) = source.take() else {
                continue;
            };
            let parsed = is_generated(sf)
                .then(|| locate(sf))
                .flatten()
                .and_then(|path| fs::read_to_string(path).ok())
                .map(|text| LineMap::parse(&text));
            if let Some(line_map) = parsed {
                generated.push((record, line_map));
                changed = true;
            } else if let Some(existing) = records.get_mut(sf) {
                existing.merge(record);
            } else {
                order.push(sf.to_owned());
                let _previous = records.insert(sf.to_owned(), record);
            }
        } else {
            body.push(line);
        }
    }
    if !changed {
        return None;
    }
    for entry in &generated {
        entry.0.remap_into(&entry.1, &mut records, &mut order);
    }
    for sf in &order {
        if let Some(record) = records.get(sf) {
            record.render(&mut out, sf);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::TempDir;
    use std::path::Path;

    const KEPT: &str = "# 1 \"cuda/tests/conformance/greet.cu\"\n\
        int a;\n\
        # 1 \"/usr/include/stdio.h\" 1 3\n\
        int s;\n\
        # 3 \"cuda/tests/conformance/greet.cu\" 2\n\
        int f() {\n\
        return 1;\n\
        #line 10 \"cuda/tests/conformance/greet.h\"\n\
        int g;\n\
        # 1 \"<built-in>\"\n\
        int b;\n";

    fn scratch(name: &str, text: &str) -> (TempDir, PathBuf) {
        let dir = dx_test_scratch::tempdir(&format!("linemap_{name}"));
        let path = dir.path().join("greet.compute_120.cudafe1.cpp");
        fs::write(&path, text).unwrap();
        (dir, path)
    }

    #[test]
    fn parses_markers() {
        let map = LineMap::parse(KEPT);
        assert_eq!(map.lookup(1), None);
        assert_eq!(map.lookup(2), Some(("cuda/tests/conformance/greet.cu", 1)));
        assert_eq!(map.lookup(4), Some(("/usr/include/stdio.h", 1)));
        assert_eq!(map.lookup(6), Some(("cuda/tests/conformance/greet.cu", 3)));
        assert_eq!(map.lookup(7), Some(("cuda/tests/conformance/greet.cu", 4)));
        assert_eq!(map.lookup(9), Some(("cuda/tests/conformance/greet.h", 10)));
        assert_eq!(map.lookup(11), Some(("<built-in>", 1)));
        assert_eq!(map.lookup(0), None);
        assert_eq!(map.lookup(99), None);
    }

    #[test]
    fn reads_marker_forms() {
        assert_eq!(marker("# 7 \"a.cu\" 2"), Some((7, Some("a.cu".to_owned()))));
        assert_eq!(
            marker("#line 7 \"a.cu\""),
            Some((7, Some("a.cu".to_owned())))
        );
        assert_eq!(marker("#line 7"), Some((7, None)));
        assert_eq!(marker("#include \"a.h\""), None);
        assert_eq!(marker("#pragma once"), None);
        assert_eq!(marker("int x;"), None);
    }

    #[test]
    fn merges_lines_functions_and_branches_into_targets() {
        let (_dir, kept) = scratch("merge", KEPT);
        let sf = "bazel-out/k8/bin/greet.keep/greet.compute_120.cudafe1.cpp";
        let report = format!(
            "SF:cuda/tests/conformance/greet.cu\nDA:3,5\nDA:4,0\nLF:2\nLH:2\nend_of_record\n\
             SF:{sf}\nFN:6,_Z1fv\nFNDA:7,_Z1fv\nFNF:1\nFNH:1\nBRDA:7,0,0,3\nBRDA:7,0,1,-\nBRF:2\nBRH:1\n\
             DA:2,1\nDA:4,9\nDA:6,2\nDA:7,4\nDA:9,8\nDA:11,6\nLF:6\nLH:6\nend_of_record\n"
        );
        let out = remap(report, &|path| (path == sf).then(|| kept.clone()));
        assert_eq!(
            out,
            "SF:cuda/tests/conformance/greet.cu\nFN:3,_Z1fv\nFNDA:7,_Z1fv\nFNF:1\nFNH:1\n\
             BRDA:4,0,0,3\nBRDA:4,0,1,-\nBRF:2\nBRH:1\n\
             DA:1,1\nDA:3,5\nDA:4,4\nLF:3\nLH:3\nend_of_record\n\
             SF:cuda/tests/conformance/greet.h\nFNF:0\nFNH:0\nBRF:0\nBRH:0\nDA:10,8\nLF:1\nLH:1\nend_of_record\n"
        );
    }

    #[test]
    fn drops_builtin_absolute_and_external_targets() {
        assert_eq!(kept_target("<built-in>"), None);
        assert_eq!(kept_target("<command-line>"), None);
        assert_eq!(kept_target("/usr/include/stdio.h"), None);
        assert_eq!(kept_target("C:\\cuda\\include\\x.h"), None);
        assert_eq!(kept_target("external/cuda/include/x.h"), None);
        assert_eq!(kept_target("./a/b.cu"), Some("a/b.cu".to_owned()));
    }

    #[test]
    fn leaves_other_records_untouched() {
        let report =
            "TN:\nSF:a.cc\nDA:1,1\nLF:1\nLH:1\nend_of_record\nSF:a.cc\nDA:1,0\nend_of_record\n";
        assert_eq!(
            remap(report.to_owned(), &|_| panic!("located a non-nvcc file")),
            report
        );
    }

    #[test]
    fn keeps_the_record_when_the_kept_file_is_missing() {
        let report = "SF:x.cudafe1.cpp\nDA:1,1\nLF:1\nLH:1\nend_of_record\n";
        assert_eq!(remap(report.to_owned(), &|_| None), report);
        let missing = Path::new("/nonexistent/x.cudafe1.cpp").to_path_buf();
        assert_eq!(remap(report.to_owned(), &|_| Some(missing.clone())), report);
    }
}
