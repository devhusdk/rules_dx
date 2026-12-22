use crate::{ColumnEncoding, TextPosition};
use std::path::Path;

use super::common::{
    FileFinding, ParseError, as_text, code_name, diff_paths, finding, known_relative, path_row_col,
    unformatted_file, unplaced,
};
use crate::ToolSeverity;

const TOOL: &str = "cue";
const DISJUNCTION: &str = "empty disjunction";
const VALUE_ERRORS: [&str; 2] = [DISJUNCTION, "structural cycle"];
const MODULE_ERRORS: [&str; 4] = [
    "invalid module file ",
    "language version ",
    "module replace for ",
    "no language version declared in module.cue",
];

#[derive(Debug, Clone, Copy)]
pub struct VetFiles<'run> {
    pub known: &'run [&'run str],
    pub module: &'run str,
    pub owned: &'run [&'run str],
    pub package: &'run str,
}

type Located<'run> = (&'run str, u64, u64);

#[inline]
pub fn parse_cue(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
    cwd: &Path,
) -> Result<Vec<FileFinding>, ParseError> {
    let diff = as_text(TOOL, stdout)?;
    let errors = as_text(TOOL, stderr)?;
    match code {
        Some(0) if diff.trim().is_empty() => Ok(Vec::new()),
        Some(1) => {
            let mut findings = Vec::new();
            for path in diff_paths(diff) {
                let file = known_relative(TOOL, files, cwd, &path)?;
                findings.push(unformatted_file(TOOL, file));
            }
            findings.extend(syntax_errors(errors, files, cwd)?);
            if findings.is_empty() {
                return Err(ParseError::shape(
                    TOOL,
                    "exit 1 with no diff and no located errors",
                ));
            }
            Ok(findings)
        }
        _ => Err(ParseError::shape(
            TOOL,
            format!("unexpected exit {} with output", code_name(code)),
        )),
    }
}

fn syntax_errors(stderr: &str, files: &[&str], cwd: &Path) -> Result<Vec<FileFinding>, ParseError> {
    let lines: Vec<&str> = stderr.lines().collect();
    let mut findings = Vec::new();
    let mut index = 0;
    while let Some(&line) = lines.get(index) {
        index = index.saturating_add(1);
        if line.starts_with(char::is_whitespace) || line.trim().is_empty() {
            continue;
        }
        let message = line.trim_end().trim_end_matches(':').to_owned();
        let Some((path, row, column)) = lines
            .iter()
            .skip(index)
            .take_while(|next| next.starts_with(char::is_whitespace))
            .find_map(|next| {
                let (path, row, column) = path_row_col(next.trim())?;
                let relative = path.strip_prefix("./").unwrap_or(path);
                (!relative.is_empty()).then_some((relative, row, column))
            })
        else {
            findings.push(unlocated(files, message)?);
            continue;
        };
        let file = known_relative(TOOL, files, cwd, path)?;
        findings.push(finding(
            TOOL,
            file,
            String::new(),
            message,
            ToolSeverity::Error,
            within_file(file, row, column),
            ColumnEncoding::Scalars,
        ));
    }
    Ok(findings)
}

fn blames_the_module(message: &str) -> bool {
    MODULE_ERRORS.iter().any(|lead| message.starts_with(lead))
}

fn blames_the_files(message: &str) -> bool {
    VALUE_ERRORS.iter().any(|end| message.ends_with(end)) || blames_the_module(message)
}

fn without_module_path(message: String) -> String {
    const LEAD: &str = "invalid module file ";
    match message
        .strip_prefix(LEAD)
        .and_then(|rest| rest.split_once("module.cue: "))
    {
        Some((_, why)) => format!("{LEAD}cue.mod/module.cue: {why}"),
        None => message,
    }
}

fn unlocated(files: &[&str], message: String) -> Result<FileFinding, ParseError> {
    if !blames_the_files(&message) {
        return Err(ParseError::shape(
            TOOL,
            format!("error without a location: {message}"),
        ));
    }
    unplaced(
        TOOL,
        files,
        String::new(),
        without_module_path(message),
        ToolSeverity::Error,
    )
}

#[inline]
pub fn parse_cue_vet(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &VetFiles<'_>,
    cwd: &Path,
) -> Result<Vec<FileFinding>, ParseError> {
    let out = as_text(TOOL, stdout)?;
    let errors = as_text(TOOL, stderr)?;
    match code {
        Some(0) if out.trim().is_empty() && errors.trim().is_empty() => Ok(Vec::new()),
        Some(1) if out.trim().is_empty() => {
            let findings = vet_errors(errors, files, cwd)?;
            if findings.is_empty() {
                return Err(ParseError::shape(TOOL, "exit 1 with no located errors"));
            }
            Ok(findings)
        }
        _ => Err(ParseError::shape(
            TOOL,
            format!("unexpected vet exit {} with output", code_name(code)),
        )),
    }
}

fn vet_errors(
    stderr: &str,
    files: &VetFiles<'_>,
    cwd: &Path,
) -> Result<Vec<FileFinding>, ParseError> {
    let lines: Vec<&str> = stderr.lines().collect();
    let mut errors: Vec<(String, Option<Located<'_>>)> = Vec::new();
    let mut index = 0;
    while let Some(&line) = lines.get(index) {
        index = index.saturating_add(1);
        if line.starts_with(char::is_whitespace) || line.trim().is_empty() {
            continue;
        }
        let message = line.trim_end().trim_end_matches(':').to_owned();
        let mut located: Vec<Located<'_>> = Vec::new();
        let mut elsewhere = None;
        while let Some(next) = lines
            .get(index)
            .filter(|n| n.starts_with(char::is_whitespace))
        {
            index = index.saturating_add(1);
            if let Some((path, row, column)) = path_row_col(next.trim()) {
                let relative = path.strip_prefix("./").unwrap_or(path);
                match known_relative(TOOL, files.known, cwd, relative) {
                    Ok(file) => located.push((file, row, column)),
                    Err(unknown) => elsewhere = Some(unknown),
                }
            }
        }
        let pick = located
            .iter()
            .find(|pair| files.owned.contains(&pair.0))
            .or_else(|| located.first())
            .copied();
        if let (None, Some(unknown)) = (pick, elsewhere) {
            return Err(ParseError::shape(TOOL, format!("{message}: {unknown}")));
        }
        errors.push((message, pick));
    }
    let mut findings = Vec::with_capacity(errors.len());
    let mut detail = None;
    for (message, place) in errors.into_iter().rev() {
        findings.push(match place {
            Some((file, row, column)) => finding(
                TOOL,
                file,
                String::new(),
                message,
                ToolSeverity::Error,
                within_file(file, row, column),
                ColumnEncoding::Scalars,
            ),
            None => {
                let file = vet_blamed(&message, detail, files);
                unlocated(&[file], message)?
            }
        });
        detail = place.map(|(file, _, _)| file);
    }
    findings.reverse();
    Ok(findings)
}

fn vet_blamed<'run>(message: &str, detail: Option<&'run str>, files: &VetFiles<'run>) -> &'run str {
    if blames_the_module(message) {
        return files.module;
    }
    detail
        .filter(|file| message.ends_with(DISJUNCTION) && files.owned.contains(file))
        .unwrap_or(files.package)
}

fn within_file(file: &str, row: u64, column: u64) -> TextPosition {
    let Ok(text) = std::fs::read_to_string(file) else {
        return TextPosition { column, line: row };
    };
    let rows: Vec<&str> = text.lines().collect();
    let last = rows.len().max(1) as u64;
    let line = row.min(last);
    let width = rows
        .get(usize::try_from(line.saturating_sub(1)).unwrap_or(0))
        .map_or(0, |text_line| text_line.len()) as u64;
    TextPosition {
        column: column.min(width.saturating_add(1)),
        line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIRTY: &str = "diff other/o.cue.orig other/o.cue\n--- other/o.cue.orig\n+++ other/o.cue\n@@ -1,3 +1,3 @@\n package other\n \n-x:   1\n+x: 1\n\n";
    const BROKEN: &str = "expected '}', found 'EOF':\n    ./pkg/bad.cue:2:8\nexpected operand, found 'EOF':\n    ./pkg/c.cue:2:8\n";
    const VET: &str = "greeting.name: conflicting values 1 and string (mismatched types int and string):\n    ./lib/g.cue:4:11\n    ./main.cue:5:11\n    ./main.cue:6:8\n";

    fn scratch() -> &'static Path {
        Path::new("/tmp/dx-scratch")
    }

    fn files() -> [&'static str; 3] {
        [
            "/tmp/dx-scratch/other/o.cue",
            "/tmp/dx-scratch/pkg/bad.cue",
            "/tmp/dx-scratch/pkg/c.cue",
        ]
    }

    #[test]
    fn cue_names_unformatted_files_from_its_working_directory() {
        let findings =
            parse_cue(DIRTY.as_bytes(), b"", Some(1i32), &files(), scratch()).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "/tmp/dx-scratch/other/o.cue");
        assert_eq!(findings[0].finding.message, "file is not formatted");
        let clean = parse_cue(b"", b"", Some(0i32), &files(), scratch()).expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
    }

    #[test]
    fn cue_locates_syntax_errors_in_every_file() {
        let findings =
            parse_cue(b"", BROKEN.as_bytes(), Some(1i32), &files(), scratch()).expect("parsed");
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].file, "/tmp/dx-scratch/pkg/bad.cue");
        assert_eq!(findings[0].finding.message, "expected '}', found 'EOF'");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
        assert_eq!(findings[0].finding.start.line, 2);
        assert_eq!(findings[0].finding.start.column, 8);
        assert_eq!(findings[1].file, "/tmp/dx-scratch/pkg/c.cue");
        assert_eq!(findings[1].finding.message, "expected operand, found 'EOF'");
    }

    #[test]
    fn cue_never_reports_a_process_failure_as_clean() {
        assert!(
            parse_cue(b"", b"", Some(1i32), &files(), scratch())
                .err()
                .is_some()
        );
        assert!(
            parse_cue(b"", b"", Some(2i32), &files(), scratch())
                .err()
                .is_some()
        );
        assert!(
            parse_cue(b"", b"", None, &files(), scratch())
                .err()
                .is_some()
        );
        assert!(
            parse_cue(DIRTY.as_bytes(), b"", Some(0i32), &files(), scratch())
                .err()
                .is_some()
        );
        assert!(
            parse_cue(&[0xff], b"", Some(0i32), &files(), scratch())
                .err()
                .is_some()
        );
    }

    #[test]
    fn cue_cannot_report_a_file_outside_the_run() {
        let err = parse_cue(
            b"--- elsewhere.cue.orig\n+++ elsewhere.cue\n@@ -1 +1 @@\n-a\n+b\n",
            b"",
            Some(1i32),
            &files(),
            scratch(),
        )
        .expect_err("unchecked file fails");
        assert!(matches!(err, ParseError::UnknownFile { .. }));
        let second = parse_cue(
            b"",
            b"expected '}', found 'EOF':\n    ./elsewhere.cue:2:8\n",
            Some(1i32),
            &files(),
            scratch(),
        )
        .expect_err("unchecked file fails");
        assert!(matches!(second, ParseError::UnknownFile { .. }));
    }

    const VET_FILES: VetFiles<'_> = VetFiles {
        known: &["/tmp/dx-scratch/lib/g.cue", "/tmp/dx-scratch/main.cue"],
        module: "/tmp/dx-scratch/main.cue",
        owned: &["/tmp/dx-scratch/main.cue"],
        package: "/tmp/dx-scratch/main.cue",
    };

    const PACKAGE_B: VetFiles<'_> = VetFiles {
        known: &[
            "/tmp/dx-scratch/a/a.cue",
            "/tmp/dx-scratch/b/b.cue",
            "/tmp/dx-scratch/cue.mod/module.cue",
        ],
        module: "/tmp/dx-scratch/cue.mod/module.cue",
        owned: &[
            "/tmp/dx-scratch/a/a.cue",
            "/tmp/dx-scratch/b/b.cue",
            "/tmp/dx-scratch/cue.mod/module.cue",
        ],
        package: "/tmp/dx-scratch/b/b.cue",
    };

    #[test]
    fn vet_places_an_error_without_a_location_on_what_it_is_about() {
        const MODULE: &str = "/tmp/dx-scratch/cue.mod/module.cue";
        for (stderr, expected) in [
            (
                "#T.l: structural cycle\n",
                vec![(
                    PACKAGE_B.package,
                    "#T.l: structural cycle",
                    TextPosition::FILE,
                )],
            ),
            (
                "bar: 2 errors in empty disjunction:\nbar.a: conflicting values 1 and 3:\n    ./a/a.cue:3:10\n    ./a/a.cue:4:9\n",
                vec![
                    (
                        "/tmp/dx-scratch/a/a.cue",
                        "bar: 2 errors in empty disjunction",
                        TextPosition::FILE,
                    ),
                    (
                        "/tmp/dx-scratch/a/a.cue",
                        "bar.a: conflicting values 1 and 3",
                        TextPosition {
                            column: 10,
                            line: 3,
                        },
                    ),
                ],
            ),
            (
                "module: 2 errors in empty disjunction:\nmodule: conflicting values 3 and \"\" (mismatched types int and string):\n    ./cue.mod/module.cue:1:9\n    cuelang.org/go/mod/modfile/schema.cue:72:22\n",
                vec![
                    (
                        MODULE,
                        "module: 2 errors in empty disjunction",
                        TextPosition::FILE,
                    ),
                    (
                        MODULE,
                        "module: conflicting values 3 and \"\" (mismatched types int and string)",
                        TextPosition { column: 9, line: 1 },
                    ),
                ],
            ),
            (
                "invalid module file /tmp/dx-scratch/cue.mod/module.cue: malformed module path \"example.com/A B@v0\": invalid char 'A'\n",
                vec![(
                    MODULE,
                    "invalid module file cue.mod/module.cue: malformed module path \"example.com/A B@v0\": invalid char 'A'",
                    TextPosition::FILE,
                )],
            ),
            (
                "no language version declared in module.cue; run 'cue mod fix'\n",
                vec![(
                    MODULE,
                    "no language version declared in module.cue; run 'cue mod fix'",
                    TextPosition::FILE,
                )],
            ),
        ] {
            let found = parse_cue_vet(b"", stderr.as_bytes(), Some(1i32), &PACKAGE_B, scratch())
                .expect("parsed");
            let shown: Vec<(&str, &str, TextPosition)> = found
                .iter()
                .map(|item| {
                    (
                        item.file.as_str(),
                        item.finding.message.as_str(),
                        item.finding.start,
                    )
                })
                .collect();
            assert_eq!(shown, expected, "{stderr}");
        }
    }

    #[test]
    fn vet_is_clean_only_on_silent_exit_zero() {
        let ok = parse_cue_vet(b"", b"", Some(0i32), &VET_FILES, scratch());
        let actual = ok.expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
        assert!(
            parse_cue_vet(b"", b"x\n", Some(0i32), &VET_FILES, scratch())
                .err()
                .is_some()
        );
        assert!(
            parse_cue_vet(b"", b"", Some(1i32), &VET_FILES, scratch())
                .err()
                .is_some()
        );
        assert!(
            parse_cue_vet(b"", VET.as_bytes(), Some(2i32), &VET_FILES, scratch())
                .err()
                .is_some()
        );
        assert!(
            parse_cue_vet(b"", VET.as_bytes(), None, &VET_FILES, scratch())
                .err()
                .is_some()
        );
    }

    #[test]
    fn only_value_and_module_errors_are_findings_without_a_position() {
        let checked = ["/tmp/dx-scratch/main.cue"];
        let summary = "bar: 2 errors in empty disjunction";
        for (stderr, expected) in [
            (
                "stat /tmp/dx-scratch/gone.cue: no such file or directory\n",
                None,
            ),
            ("open main.cue: permission denied\n", None),
            ("unknown shorthand flag: 'z' in -z\n", None),
            ("boom\n", None),
            (
                "add failed: open main.cue: permission denied\nexpected '}', found 'EOF':\n    ./main.cue:2:6\n",
                None,
            ),
            (
                "#T.l: structural cycle\n",
                Some(vec![("#T.l: structural cycle", TextPosition::FILE)]),
            ),
            (
                "invalid module file /tmp/dx-scratch/cue.mod/module.cue: malformed module path \"example.com/A B@v0\": invalid char 'A'\n",
                Some(vec![(
                    "invalid module file cue.mod/module.cue: malformed module path \"example.com/A B@v0\": invalid char 'A'",
                    TextPosition::FILE,
                )]),
            ),
            (
                "language version \"x\" in module.cue is not valid semantic version\n",
                Some(vec![(
                    "language version \"x\" in module.cue is not valid semantic version",
                    TextPosition::FILE,
                )]),
            ),
            (
                "module replace for \"example.com/b@v0\" is not allowed in module.cue; move it to cue.mod/local-module.cue\n",
                Some(vec![(
                    "module replace for \"example.com/b@v0\" is not allowed in module.cue; move it to cue.mod/local-module.cue",
                    TextPosition::FILE,
                )]),
            ),
            (
                "no language version declared in module.cue; run 'cue mod fix'\n",
                Some(vec![(
                    "no language version declared in module.cue; run 'cue mod fix'",
                    TextPosition::FILE,
                )]),
            ),
            (
                "bar: 2 errors in empty disjunction:\nbar: conflicting values 1 and 2:\n    ./main.cue:5:11\n",
                Some(vec![
                    (summary, TextPosition::FILE),
                    (
                        "bar: conflicting values 1 and 2",
                        TextPosition {
                            column: 11,
                            line: 5,
                        },
                    ),
                ]),
            ),
        ] {
            for (command, result) in [
                (
                    "fmt",
                    parse_cue(b"", stderr.as_bytes(), Some(1i32), &checked, scratch()),
                ),
                (
                    "vet",
                    parse_cue_vet(b"", stderr.as_bytes(), Some(1i32), &VET_FILES, scratch()),
                ),
            ] {
                let found = result.ok();
                let shown = found.as_ref().map(|findings| {
                    findings
                        .iter()
                        .map(|item| (item.finding.message.as_str(), item.finding.start))
                        .collect::<Vec<_>>()
                });
                assert_eq!(shown, expected, "{command}: {stderr}");
            }
        }
    }

    #[test]
    fn vet_reports_a_conflict_at_the_first_owned_position() {
        let found =
            parse_cue_vet(b"", VET.as_bytes(), Some(1i32), &VET_FILES, scratch()).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, "/tmp/dx-scratch/main.cue");
        assert_eq!(found[0].finding.start.line, 5);
        assert!(
            found[0]
                .finding
                .message
                .starts_with("greeting.name: conflicting values")
        );
    }

    #[test]
    fn vet_keeps_a_dependency_only_error_on_the_dependency() {
        let text = "import failed: expected '}', found 'EOF':\n    ./lib/g.cue:2:54\n";
        let found =
            parse_cue_vet(b"", text.as_bytes(), Some(1i32), &VET_FILES, scratch()).expect("parsed");
        assert_eq!(found[0].file, "/tmp/dx-scratch/lib/g.cue");
    }

    #[test]
    fn vet_reports_unresolved_imports_and_syntax_errors() {
        let text = "import failed: cannot find package \"example.com/o/x\": cannot find module:\n    ./main.cue:2:8\nexpected '}', found 'EOF':\n    ./main.cue:3:1\n";
        let found =
            parse_cue_vet(b"", text.as_bytes(), Some(1i32), &VET_FILES, scratch()).expect("parsed");
        assert_eq!(found.len(), 2);
        let stray = "oops:\n    ./other.cue:1:1\n";
        assert!(
            parse_cue_vet(b"", stray.as_bytes(), Some(1i32), &VET_FILES, scratch())
                .err()
                .is_some()
        );
    }
}
