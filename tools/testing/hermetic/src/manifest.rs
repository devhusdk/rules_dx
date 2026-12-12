use crate::constants::{IP_CANDIDATES, NULL};
use crate::paths::{sdk_candidates, tool_dirs};
use dx_path::host::Os;
use serde_json::Value;
use std::path::Path;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct HostPaths {
    pub ip_candidates: Vec<PathBuf>,
    pub sdk_candidates: Vec<PathBuf>,
    pub tool_dirs: Vec<PathBuf>,
}

impl HostPaths {
    #[inline]
    pub fn detect(os: Os) -> Self {
        Self {
            ip_candidates: IP_CANDIDATES.iter().map(PathBuf::from).collect(),
            sdk_candidates: sdk_candidates(os),
            tool_dirs: tool_dirs(os),
        }
    }
}

#[derive(Debug)]
pub struct WindowsRun {
    pub env: Vec<(String, String)>,
    pub output_base: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub bazelversion: PathBuf,
    pub compiler: Option<(String, String)>,
    pub coverage: Vec<String>,
    pub covered: Vec<String>,
    pub dx: PathBuf,
    pub failures: Vec<(String, String)>,
    pub fetch_fails: bool,
    pub files: Vec<(PathBuf, String)>,
    pub generate: bool,
    pub label: String,
    pub languages: Vec<String>,
    pub lint_findings: Vec<(String, u64)>,
    pub module: String,
    pub module_file: PathBuf,
    pub module_fragment: Option<PathBuf>,
    pub patterns: Vec<String>,
    pub platform: String,
    pub repo_name: String,
    pub workspace_dir: String,
}

impl Manifest {
    #[must_use]
    #[inline]
    pub fn is_msvc(&self) -> bool {
        self.compiler.as_ref().is_some_and(|entry| {
            let name = &entry.0;
            name == "msvc"
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expect {
    Fail(String),
    Findings,
    Pass,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Net {
    Allowed,
    Denied,
}

pub(crate) fn at<'a>(value: &'a Value, pointer: &str) -> &'a Value {
    value.pointer(pointer).unwrap_or(&NULL)
}

pub(crate) fn set(value: &mut Value, key: &str, field: Value) {
    if let Some(object) = value.as_object_mut() {
        let _unused1 = object.insert(key.to_owned(), field);
    }
}

fn strings(value: &Value, key: &str) -> Result<Vec<String>, String> {
    value
        .get(key)
        .unwrap_or(&NULL)
        .as_array()
        .ok_or_else(|| format!("manifest field {key} must be a list"))?
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("manifest field {key} holds a non-string"))
        })
        .collect()
}

fn string(value: &Value, key: &str) -> Result<String, String> {
    match value.get(key).and_then(Value::as_str) {
        Some(text) if !text.is_empty() => Ok(text.to_owned()),
        _ => Err(format!("manifest field {key} must be a non-empty string")),
    }
}

#[inline]
pub fn checked_dest(dest: &str) -> Result<String, String> {
    let bad = dest.is_empty()
        || dest.starts_with('/')
        || dest.contains('\\')
        || dest
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..");
    if bad {
        return Err(format!(
            "consumer path {dest:?} must stay inside the workspace"
        ));
    }
    Ok(dest.to_owned())
}

#[must_use]
#[inline]
pub fn failure_probe_name(label: &str) -> String {
    let body: String = label
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    format!("fails_{body}")
}

fn parse_failures(value: &Value) -> Result<Vec<(String, String)>, String> {
    let mut failures = Vec::new();
    for (label, marker) in at(value, "/failures")
        .as_object()
        .ok_or_else(|| "manifest field failures must be a map".to_owned())?
    {
        if !label.starts_with("//") {
            return Err(format!("failure target {label} must be a //label"));
        }
        let text = marker
            .as_str()
            .filter(|text| !text.is_empty())
            .ok_or_else(|| format!("failure target {label} needs a non-empty marker"))?;
        failures.push((label.clone(), text.to_owned()));
    }
    failures.sort();
    let mut names: Vec<String> = failures
        .iter()
        .map(|entry| {
            let label = &entry.0;
            failure_probe_name(label)
        })
        .collect();
    names.sort();
    if let Some(pair) = names
        .iter()
        .zip(names.iter().skip(1))
        .find(|&(left, right)| left == right)
    {
        return Err(format!(
            "two failure targets share the probe name {}",
            pair.0
        ));
    }
    Ok(failures)
}

fn parse_coverage(
    value: &Value,
    files: &[(PathBuf, String)],
) -> Result<(Vec<String>, Vec<String>), String> {
    let coverage = strings(value, "coverage")?;
    if let Some(bad) = coverage.iter().find(|pattern| !pattern.starts_with("//")) {
        return Err(format!(
            "coverage pattern {bad} must be a positive //pattern"
        ));
    }
    let covered = strings(value, "covered")?;
    if coverage.is_empty() != covered.is_empty() {
        return Err("manifest fields coverage and covered must be set together".to_owned());
    }
    for path in &covered {
        let _unused2 = checked_dest(path)?;
        if !files.iter().any(|entry| {
            let dest = &entry.1;
            dest == path
        }) {
            return Err(format!("covered path {path} is not a consumer file"));
        }
    }
    Ok((coverage, covered))
}

fn parse_lint_findings(value: &Value) -> Result<Vec<(String, u64)>, String> {
    let Some(map) = at(value, "/lint_findings").as_object() else {
        return Ok(Vec::new());
    };
    let mut findings = Vec::new();
    for (key, count) in map {
        if !key.contains(':') {
            return Err(format!("lint_findings key {key} must be tool:rule"));
        }
        let parsed = count
            .as_str()
            .and_then(|text| text.parse::<u64>().ok())
            .ok_or_else(|| format!("lint_findings count for {key} must be a whole number"))?;
        findings.push((key.clone(), parsed));
    }
    findings.sort();
    Ok(findings)
}

#[inline]
pub fn parse_manifest(text: &str, base: &Path) -> Result<Manifest, String> {
    let value: Value =
        serde_json::from_str(text).map_err(|err| format!("manifest is not JSON: {err}"))?;
    let mut files = Vec::new();
    for entry in at(&value, "/files")
        .as_array()
        .ok_or_else(|| "manifest field files must be a list".to_owned())?
    {
        let src = at(entry, "/src")
            .as_str()
            .ok_or_else(|| "manifest file entry needs src".to_owned())?;
        let dest = at(entry, "/dest")
            .as_str()
            .ok_or_else(|| "manifest file entry needs dest".to_owned())?;
        files.push((base.join(src), checked_dest(dest)?));
    }
    let patterns = strings(&value, "patterns")?;
    if patterns.is_empty() {
        return Err("manifest names no consumer target patterns".to_owned());
    }
    if let Some(negative) = patterns.iter().find(|pattern| pattern.starts_with('-')) {
        return Err(format!(
            "manifest pattern {negative} is negative; list only the targets to qualify"
        ));
    }
    let languages = strings(&value, "languages")?;
    if languages.is_empty() {
        return Err("manifest names no languages".to_owned());
    }
    let failures = parse_failures(&value)?;
    let (coverage, covered) = parse_coverage(&value, &files)?;
    let fragment = at(&value, "/module_fragment").as_str().unwrap_or("");
    let compiler = match at(&value, "/compiler/name")
        .as_str()
        .filter(|name| !name.is_empty())
    {
        Some(name) => Some((
            name.to_owned(),
            string(at(&value, "/compiler"), "producer")?,
        )),
        None => None,
    };
    let repo_name = string(&value, "repo_name")?;
    let module_fragment = if fragment.is_empty() {
        None
    } else {
        Some(base.join(fragment))
    };
    Ok(Manifest {
        bazelversion: base.join(string(&value, "bazelversion")?),
        compiler,
        coverage,
        covered,
        dx: base.join(string(&value, "dx")?),
        failures,
        fetch_fails: at(&value, "/fetch_fails").as_bool().unwrap_or(false),
        files,
        generate: at(&value, "/generate").as_bool().unwrap_or(false),
        label: string(&value, "label")?,
        languages,
        lint_findings: parse_lint_findings(&value)?,
        module: string(&value, "module")?,
        module_file: base.join(string(&value, "module_file")?),
        module_fragment,
        patterns,
        platform: at(&value, "/platform").as_str().unwrap_or("").to_owned(),
        repo_name,
        workspace_dir: checked_dest(&string(&value, "workspace_dir")?)?,
    })
}
