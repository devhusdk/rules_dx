use alloc::collections::BTreeMap;
use dx_digest::blake3 as digest;
use quality_result::proto::{
    Capability, Convergence, Diagnostic, Edit, FileEdits, FileSnapshot, QualityResult, Stage,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageSpec {
    pub class_ids: Vec<String>,
    pub source_paths: Vec<String>,
    pub tool_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileInput {
    pub bytes: Vec<u8>,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RunnerError {
    #[error("duplicate file {path:?}")]
    DuplicateFile { path: String },
    #[error("empty class ids at stage {stage}")]
    EmptyClassIds { stage: usize },
    #[error("empty producer: want a non-empty producer")]
    EmptyProducer,
    #[error("empty stage sources at stage {stage}")]
    EmptyStageSources { stage: usize },
    #[error("empty stages: want at least one stage")]
    EmptyStages,
    #[error("empty tool id at stage {stage}")]
    EmptyToolId { stage: usize },
    #[error("invalid UTF-8 for {path:?}: {reason}")]
    InvalidUtf8 { path: String, reason: String },
    #[error("missing file {path:?}")]
    MissingFile { path: String },
    #[error("tool execution failed for {tool_id}: {detail}")]
    ToolExecution { detail: String, tool_id: String },
    #[error("invalid tool output for {tool_id}: {detail}")]
    ToolOutput { detail: String, tool_id: String },
    #[error("unknown capability {capability:?}: want lint, typecheck, format, or audit")]
    UnknownCapability { capability: String },
    #[error("unknown tool {tool_id:?}")]
    UnknownTool { tool_id: String },
    #[error("unplaceable finding for {tool_id}: {detail}")]
    UnplaceableFinding { detail: String, tool_id: String },
}

fn parse_capability(capability: &str) -> Result<i32, RunnerError> {
    match capability {
        "lint" => Ok(Capability::Lint as i32),
        "typecheck" => Ok(Capability::Typecheck as i32),
        "format" => Ok(Capability::Format as i32),
        "audit" => Ok(Capability::Audit as i32),
        _ => Err(RunnerError::UnknownCapability {
            capability: capability.to_owned(),
        }),
    }
}

fn snapshot(files: &BTreeMap<String, String>) -> Vec<FileSnapshot> {
    files
        .iter()
        .map(|(path, body)| FileSnapshot {
            path: path.clone(),
            digest: digest(body.as_bytes()).to_vec(),
        })
        .collect()
}

fn minimal_edit(original: &str, terminal: &str) -> Edit {
    let orig = original.as_bytes();
    let term = terminal.as_bytes();
    let mut prefix = 0;
    while prefix < orig.len() && prefix < term.len() && orig.get(prefix) == term.get(prefix) {
        prefix += 1;
    }
    while prefix > 0 && !original.is_char_boundary(prefix) {
        prefix -= 1;
    }
    let mut suffix = 0;
    while suffix < orig.len() - prefix
        && suffix < term.len() - prefix
        && orig.get(orig.len() - 1 - suffix) == term.get(term.len() - 1 - suffix)
    {
        suffix += 1;
    }
    while suffix > 0
        && (!original.is_char_boundary(orig.len() - suffix)
            || !terminal.is_char_boundary(term.len() - suffix))
    {
        suffix -= 1;
    }
    Edit {
        start_byte: prefix as u64,
        end_byte: (orig.len() - suffix) as u64,
        replacement: term
            .get(prefix..term.len() - suffix)
            .unwrap_or_default()
            .to_vec(),
    }
}

fn sort_diagnostics(diagnostics: &mut [Diagnostic]) {
    diagnostics.sort_by(|item, right| {
        (
            &item.path,
            item.start_byte,
            item.end_byte,
            item.severity,
            &item.tool_id,
            &item.rule_id,
            &item.message,
        )
            .cmp(&(
                &right.path,
                right.start_byte,
                right.end_byte,
                right.severity,
                &right.tool_id,
                &right.rule_id,
                &right.message,
            ))
    });
}

#[inline]
pub fn validate_request<F>(
    producer: &str,
    capability: &str,
    stages: &[StageSpec],
    files: &[FileInput],
    tool_known: F,
) -> Result<(i32, BTreeMap<String, String>), RunnerError>
where
    F: Fn(&str) -> bool,
{
    if producer.is_empty() {
        return Err(RunnerError::EmptyProducer);
    }
    let capability_value = parse_capability(capability)?;
    if stages.is_empty() {
        return Err(RunnerError::EmptyStages);
    }
    for (index, stage) in stages.iter().enumerate() {
        if stage.tool_id.is_empty() {
            return Err(RunnerError::EmptyToolId { stage: index });
        }
        if !tool_known(&stage.tool_id) {
            return Err(RunnerError::UnknownTool {
                tool_id: stage.tool_id.clone(),
            });
        }
        if stage.class_ids.is_empty() {
            return Err(RunnerError::EmptyClassIds { stage: index });
        }
        if stage.source_paths.is_empty() {
            return Err(RunnerError::EmptyStageSources { stage: index });
        }
    }
    let mut initial: BTreeMap<String, String> = BTreeMap::new();
    for file in files {
        if initial.contains_key(&file.path) {
            return Err(RunnerError::DuplicateFile {
                path: file.path.clone(),
            });
        }
        let text = core::str::from_utf8(&file.bytes).map_err(|error| RunnerError::InvalidUtf8 {
            path: file.path.clone(),
            reason: error.to_string(),
        })?;
        let _unused = initial.insert(file.path.clone(), text.to_owned());
    }
    for stage in stages {
        for path in &stage.source_paths {
            if !initial.contains_key(path) {
                return Err(RunnerError::MissingFile { path: path.clone() });
            }
        }
    }
    Ok((capability_value, initial))
}

#[inline]
pub fn assemble(
    producer: &str,
    capability_value: i32,
    stages: &[StageSpec],
    initial: &BTreeMap<String, String>,
    terminal: &BTreeMap<String, String>,
    diagnostics: (Vec<Diagnostic>, Vec<Diagnostic>),
    outcome: (u32, Convergence),
) -> Result<QualityResult, RunnerError> {
    let (mut initial_diagnostics, mut terminal_diagnostics) = diagnostics;
    let (completed_rounds, convergence) = outcome;
    sort_diagnostics(&mut initial_diagnostics);
    sort_diagnostics(&mut terminal_diagnostics);
    let stable = convergence == Convergence::Stable;
    let mut replacements = Vec::new();
    for (path, original) in initial {
        let terminal_body = terminal
            .get(path)
            .ok_or_else(|| RunnerError::MissingFile { path: path.clone() })?;
        if stable && terminal_body != original {
            replacements.push(FileEdits {
                path: path.clone(),
                original_digest: digest(original.as_bytes()).to_vec(),
                edits: vec![minimal_edit(original, terminal_body)],
            });
        }
    }
    for diagnostic in &mut initial_diagnostics {
        let resolved = replacements
            .iter()
            .any(|edits| edits.path == diagnostic.path);
        let persists = terminal_diagnostics.iter().any(|terminal_diagnostic| {
            terminal_diagnostic.tool_id == diagnostic.tool_id
                && terminal_diagnostic.message == diagnostic.message
                && terminal_diagnostic.path == diagnostic.path
        });
        diagnostic.fixable = stable && resolved && !persists;
        diagnostic.unfixable_reason = if diagnostic.fixable || diagnostic.path.is_empty() {
            String::new()
        } else if !stable {
            "unstable".to_owned()
        } else if !resolved {
            "no_change".to_owned()
        } else {
            "persists".to_owned()
        };
    }
    let stages_proto = stages
        .iter()
        .map(|stage| Stage {
            tool_id: stage.tool_id.clone(),
            class_ids: stage.class_ids.clone(),
            source_paths: stage.source_paths.clone(),
        })
        .collect();
    Ok(QualityResult {
        producer: producer.to_owned(),
        capability: capability_value,
        stages: stages_proto,
        completed_rounds,
        convergence: convergence as i32,
        original_snapshot: snapshot(initial),
        terminal_snapshot: snapshot(terminal),
        initial_diagnostics,
        terminal_diagnostics,
        replacements,
    })
}

pub(crate) fn stage_subset(
    stage: &StageSpec,
    files: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, RunnerError> {
    let mut out = BTreeMap::new();
    for path in &stage.source_paths {
        let body = files
            .get(path)
            .ok_or_else(|| RunnerError::MissingFile { path: path.clone() })?;
        let _unused = out.insert(path.clone(), body.clone());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{RunnerError, StageSpec, minimal_edit, sort_diagnostics, stage_subset};
    use alloc::collections::BTreeMap;
    use quality_result::proto::{Diagnostic, Severity};

    #[test]
    fn stage_subset_reports_missing_path_without_panicking() {
        let stage = StageSpec {
            class_ids: vec!["rust".to_owned()],
            source_paths: vec!["src/missing.rs".to_owned()],
            tool_id: "lint-a".to_owned(),
        };
        let files = BTreeMap::new();
        assert_eq!(
            stage_subset(&stage, &files),
            Err(RunnerError::MissingFile {
                path: "src/missing.rs".to_owned(),
            })
        );
    }

    #[test]
    fn diagnostics_sort_deterministically_under_shuffled_arrival() {
        fn diag(path: &str, start: u64, tool: &str, message: &str) -> Diagnostic {
            Diagnostic {
                severity: i32::from(Severity::Warning),
                message: message.to_owned(),
                tool_id: tool.to_owned(),
                path: path.to_owned(),
                start_byte: Some(start),
                end_byte: Some(start + 1),
                fixable: false,
                related: Vec::new(),
                unfixable_reason: String::new(),
                build_dep: None,
                ..Diagnostic::default()
            }
        }
        let canonical = vec![
            diag("src/a.rs", 0, "lint-a", "first"),
            diag("src/a.rs", 5, "lint-a", "second"),
            diag("src/b.rs", 0, "lint-b", "third"),
        ];
        let mut reversed = canonical.clone();
        reversed.reverse();
        sort_diagnostics(&mut reversed);
        assert_eq!(reversed, canonical);
        let mut rotated = canonical.clone();
        rotated.rotate_left(1);
        sort_diagnostics(&mut rotated);
        assert_eq!(rotated, canonical);
    }

    #[test]
    fn diagnostics_tiebreak_deterministically_across_tool_and_message() {
        fn diag(tool: &str, message: &str) -> Diagnostic {
            Diagnostic {
                severity: i32::from(Severity::Warning),
                message: message.to_owned(),
                tool_id: tool.to_owned(),
                path: "src/same.rs".to_owned(),
                start_byte: Some(3),
                end_byte: Some(4),
                fixable: false,
                related: Vec::new(),
                unfixable_reason: String::new(),
                build_dep: None,
                ..Diagnostic::default()
            }
        }
        let canonical = vec![
            diag("lint-a", "alpha"),
            diag("lint-a", "beta"),
            diag("lint-b", "alpha"),
        ];
        let mut reversed = canonical.clone();
        reversed.reverse();
        sort_diagnostics(&mut reversed);
        assert_eq!(reversed, canonical);
        let mut rotated = canonical.clone();
        rotated.rotate_left(2);
        sort_diagnostics(&mut rotated);
        assert_eq!(rotated, canonical);
    }

    #[test]
    fn diagnostics_sort_includes_severity_and_rule() {
        fn diag(severity: i32, tool: &str, rule: &str, message: &str) -> Diagnostic {
            Diagnostic {
                severity,
                message: message.to_owned(),
                tool_id: tool.to_owned(),
                rule_id: rule.to_owned(),
                path: "src/same.rs".to_owned(),
                start_byte: Some(3),
                end_byte: Some(4),
                fixable: false,
                related: Vec::new(),
                unfixable_reason: String::new(),
                build_dep: None,
            }
        }
        let canonical = vec![
            diag(i32::from(Severity::Info), "lint-a", "a-rule", "alpha"),
            diag(i32::from(Severity::Warning), "lint-a", "a-rule", "alpha"),
            diag(i32::from(Severity::Warning), "lint-a", "b-rule", "alpha"),
            diag(i32::from(Severity::Warning), "lint-b", "a-rule", "alpha"),
            diag(i32::from(Severity::Error), "lint-a", "a-rule", "alpha"),
        ];
        let mut reversed = canonical.clone();
        reversed.reverse();
        sort_diagnostics(&mut reversed);
        assert_eq!(reversed, canonical);
        let mut rotated = canonical.clone();
        rotated.rotate_left(2);
        sort_diagnostics(&mut rotated);
        assert_eq!(rotated, canonical);
    }

    #[test]
    fn minimal_edits_trim_common_prefix_and_suffix() {
        let cases = vec![
            ("BAD\n", "GOOD\n", 0, 2, "GOO"),
            ("BAD BAD\n", "GOOD GOOD\n", 0, 6, "GOOD GOO"),
            ("x  \n", "x\n", 1, 3, ""),
            ("", "GOOD\n", 0, 0, "GOOD\n"),
            ("BAD\n", "", 0, 4, ""),
        ];
        for (original, terminal_body, start, end, replacement) in cases {
            let edit = minimal_edit(original, terminal_body);
            assert_eq!(edit.start_byte, start, "{original:?}");
            assert_eq!(edit.end_byte, end, "{original:?}");
            assert_eq!(edit.replacement, replacement.as_bytes(), "{original:?}");
            let mut spliced = Vec::new();
            spliced.extend_from_slice(
                &original.as_bytes()[..usize::try_from(edit.start_byte).unwrap()],
            );
            spliced.extend_from_slice(&edit.replacement);
            spliced
                .extend_from_slice(&original.as_bytes()[usize::try_from(edit.end_byte).unwrap()..]);
            assert_eq!(&spliced, terminal_body.as_bytes(), "{original:?}");
        }
        let edit = minimal_edit("h\u{e9}llo BAD \u{1f30d}\n", "h\u{e9}llo GOOD \u{1f30d}\n");
        assert!(
            "h\u{e9}llo BAD \u{1f30d}\n"
                .is_char_boundary(usize::try_from(edit.start_byte).unwrap())
        );
        assert!(
            "h\u{e9}llo BAD \u{1f30d}\n".is_char_boundary(usize::try_from(edit.end_byte).unwrap())
        );
        let mut spliced = Vec::new();
        spliced.extend_from_slice(
            &"h\u{e9}llo BAD \u{1f30d}\n".as_bytes()[..usize::try_from(edit.start_byte).unwrap()],
        );
        spliced.extend_from_slice(&edit.replacement);
        spliced.extend_from_slice(
            &"h\u{e9}llo BAD \u{1f30d}\n".as_bytes()[usize::try_from(edit.end_byte).unwrap()..],
        );
        assert_eq!(&spliced, "h\u{e9}llo GOOD \u{1f30d}\n".as_bytes());
    }
}
