use clap::Parser as ClapParser;
use quality_file_list::FileList;
use serde::Serialize;

use super::frontmatter::{check_headings, code_regions, headings, line_starts};
use core::iter;

const ALL_KINDS: [FindingKind; 3] = [
    FindingKind::HeadingHierarchy,
    FindingKind::MissingCodeFenceLanguage,
    FindingKind::UnclosedCodeFence,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FindingKind {
    HeadingHierarchy,
    MissingCodeFenceLanguage,
    UnclosedCodeFence,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub kind: FindingKind,
    pub line: u32,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CheckOutcome {
    pub findings: Vec<Finding>,
}

#[derive(Serialize)]
pub(crate) struct FindingLine<'a> {
    pub kind: &'static str,
    pub line: u32,
    pub message: &'a str,
    pub path: &'a str,
}

#[derive(ClapParser)]
#[command(disable_help_flag = true)]
struct Cli {
    #[command(flatten)]
    files: FileList,
    #[arg(long)]
    kind: Vec<String>,
}

#[must_use]
#[inline]
pub fn check_markdown(text: &str) -> CheckOutcome {
    let mut outcome = CheckOutcome::default();

    let starts = line_starts(text);
    let regions = code_regions(text, &starts);
    for region in &regions {
        let Some(info) = region.fence_info.as_deref() else {
            continue;
        };
        if info.trim().is_empty() {
            push_finding(
                &mut outcome,
                region.start_line,
                FindingKind::MissingCodeFenceLanguage,
                "fenced code block without a language tag",
            );
        }
        if region.unclosed {
            push_finding(
                &mut outcome,
                region.start_line,
                FindingKind::UnclosedCodeFence,
                "fenced code block opened here is never closed",
            );
        }
    }

    check_headings(&headings(text, &starts), &mut outcome);
    outcome.findings.sort_by_key(|item| (item.line, item.kind));
    outcome
}

pub(crate) fn push_finding(
    outcome: &mut CheckOutcome,
    line: u32,
    kind: FindingKind,
    message: &str,
) {
    outcome.findings.push(Finding {
        kind,
        line,
        message: message.to_owned(),
    });
}

#[must_use]
#[inline]
pub const fn kind_id(kind: FindingKind) -> &'static str {
    match kind {
        FindingKind::HeadingHierarchy => "heading-hierarchy",
        FindingKind::MissingCodeFenceLanguage => "missing-code-fence-language",
        FindingKind::UnclosedCodeFence => "unclosed-code-fence",
    }
}

fn usage() -> String {
    format!(
        "usage: quality_markdown {} [--kind KIND ...]",
        quality_file_list::USAGE
    )
}

fn parse_kinds(raw: &[String]) -> Result<Vec<FindingKind>, String> {
    if raw.is_empty() {
        return Ok(ALL_KINDS.to_vec());
    }
    raw.iter()
        .map(|name| {
            ALL_KINDS
                .into_iter()
                .find(|kind| kind_id(*kind) == name)
                .ok_or_else(|| format!("unknown kind {name:?}\n{}", usage()))
        })
        .collect()
}

pub(crate) fn run(args: &[String]) -> Result<Vec<String>, String> {
    let cli =
        Cli::try_parse_from(iter::once("quality_markdown").chain(args.iter().map(String::as_str)))
            .map_err(|err| format!("{}\n{}", dx_clap_errors::first_line(&err), usage()))?;
    let kinds = parse_kinds(&cli.kind)?;
    let mut lines = Vec::new();
    for (path, bytes) in cli.files.read("sources")? {
        let text = String::from_utf8(bytes).map_err(|err| format!("not UTF-8: {path}: {err}"))?;
        for finding in check_markdown(&text).findings {
            if !kinds.contains(&finding.kind) {
                continue;
            }
            let line = FindingLine {
                kind: kind_id(finding.kind),
                line: finding.line,
                message: &finding.message,
                path: &path,
            };
            lines.push(serde_json::to_string(&line).map_err(|err| err.to_string())?);
        }
    }
    Ok(lines)
}
