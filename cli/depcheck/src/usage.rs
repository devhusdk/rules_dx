use crate::DepcheckError;
use crate::consistency;
use crate::consistency::reported;
use crate::ecosystem::haskell;
use crate::mdx;
use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write;
use dx_ecosystems::{Ecosystem, Language};
use dx_error::DxError;
use dx_error::stdio::counted;
use std::fs;
use std::fs::DirEntry;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
enum FileKind {
    Build,
    Src,
    Test,
}

struct DepPatterns {
    shadow: Option<regex::Regex>,
    strong: Vec<regex::Regex>,
    weak: Vec<regex::Regex>,
}

impl DepPatterns {
    fn first_match(&self, text: &str) -> Option<usize> {
        let first = |patterns: &[regex::Regex]| {
            patterns
                .iter()
                .filter_map(|re| re.find(text))
                .map(|found| {
                    let lead = found.as_str().len() - found.as_str().trim_start().len();
                    found.start() + lead
                })
                .min()
        };
        if let Some(at) = first(&self.strong) {
            return Some(at);
        }
        if self.shadow.as_ref().is_some_and(|re| re.is_match(text)) {
            return None;
        }
        first(&self.weak)
    }

    fn is_match(&self, text: &str) -> bool {
        if self.strong.iter().any(|re| re.is_match(text)) {
            return true;
        }
        if self.shadow.as_ref().is_some_and(|re| re.is_match(text)) {
            return false;
        }
        self.weak.iter().any(|re| re.is_match(text))
    }
}

#[inline]
pub fn cmd_usage(
    eco: Language,
    manifest: &Path,
    sources: &Path,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<(), DxError> {
    if !manifest.exists() {
        return Err(reported(
            stderr,
            DxError::usage(format!("manifest missing: {}", manifest.display())),
        ));
    }
    if !sources.exists() {
        return Err(reported(
            stderr,
            DxError::usage(format!("sources missing: {}", sources.display())),
        ));
    }
    let mut deps =
        consistency::load_manifest(eco, manifest).map_err(|err| reported(stderr, err.into()))?;
    if matches!(eco, Language::Js | Language::Ts) {
        deps.retain(|_, value| !value.peer);
    }
    let dep_names: Vec<String> = deps.keys().cloned().collect();
    let usages =
        find_usages(eco, sources, &dep_names).map_err(|err| reported(stderr, err.into()))?;
    let mut failures = Vec::new();
    for (name, info) in &deps {
        let usage = usages.get(name).copied().unwrap_or_default();
        let used_any = usage.src || usage.test || usage.build;
        if used_any {
            if info.category == "prod" && !usage.src && !usage.build && usage.test {
                failures.push(format!(
                    "category error: production declaration '{}' used only by tests (move to dev)",
                    info.raw
                ));
                continue;
            }
            if eco == Language::Rust
                && info.category == "prod"
                && !usage.src
                && usage.build
                && !usage.test
            {
                failures.push(format!(
                    "category error: production declaration '{}' used only by build tooling (move to build-dependencies)",
                    info.raw
                ));
                continue;
            }
            continue;
        }
        if info.optional || info.platform {
            let kind = if info.optional {
                "optional"
            } else {
                "platform-specific"
            };
            failures.push(format!(
                "unused {kind} declaration '{}' (optional/platform is not proof of usage)",
                info.raw
            ));
        } else {
            failures.push(format!("unused declaration '{}'", info.raw));
        }
    }
    if !failures.is_empty() {
        for failure in &failures {
            writeln!(stderr, "depcheck: FAIL: usage: {failure}").unwrap_or_default();
        }
        return Err(DxError::failure(format!(
            "{} usage failures ({})",
            failures.len(),
            eco.name()
        )));
    }
    writeln!(
        stdout,
        "depcheck: OK: usage: {} used in owning scope ({})",
        counted(deps.len(), "declaration", "declarations"),
        eco.name()
    )
    .unwrap_or_default();
    Ok(())
}

pub(crate) fn collect_sources(
    root: &Path,
    nested: Option<&str>,
) -> Result<Vec<PathBuf>, DepcheckError> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let mut children: Vec<(PathBuf, EntryKind)> = list_dir(&dir)?
            .iter()
            .map(|entry| (entry.path(), entry_kind(entry)))
            .collect();
        children.sort_unstable_by(|left, right| left.0.cmp(&right.0));
        for (child, kind) in children.into_iter().rev() {
            match kind {
                EntryKind::Dir => {
                    let owned = child
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let name = owned.as_str();
                    if !matches!(name, ".git" | "node_modules" | "target" | ".dart_tool")
                        && !name.starts_with("bazel-")
                        && !nested.is_some_and(|file| holds(&child, file))
                    {
                        stack.push(child);
                    }
                }
                EntryKind::File => out.push(child),
                EntryKind::LinkedDir | EntryKind::Other => {}
            }
        }
    }
    out.sort();
    Ok(out)
}

fn compile(eco: Language, patterns: Vec<String>) -> Result<Vec<regex::Regex>, DepcheckError> {
    patterns
        .into_iter()
        .map(|pat| {
            if matches!(eco, Language::Csharp | Language::Fsharp) {
                regex::Regex::new(&format!("(?i){pat}"))
            } else {
                regex::Regex::new(&pat)
            }
            .map_err(DepcheckError::SourcesRegex)
        })
        .collect()
}

fn dep_patterns(eco: Language, dep: &str) -> Result<DepPatterns, DepcheckError> {
    let mut weak = Vec::new();
    let mut shadow = None;
    let strong: Vec<String> = match eco {
        Language::Rust => {
            let ch = regex_escape(&dep.replace('-', "_"));
            weak = vec![
                format!(r"\buse\s+{ch}\b"),
                format!(r"(?:^|[^\w:]){ch}\s*::"),
            ];
            shadow = Some(format!(
                r"(?m)^\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?(?:mod\s+{ch}\s*[;{{]|use\s+(?:crate|self|super)(?:::\w+)*::{ch}\s*;)"
            ));
            vec![
                format!(r"\bextern\s+crate\s+{ch}\b"),
                format!(r"(?:^|[^\w:])::{ch}\s*::"),
                format!(r"\buse\s+::{ch}\b"),
            ]
        }
        Language::Python => {
            let raw_dash = dep.replace('_', "-");
            vec![
                format!(r"(?m)^\s*import\s+{}\b", regex_escape(dep)),
                format!(r"(?m)^\s*from\s+{}\b", regex_escape(dep)),
                format!(r"(?m)^\s*import\s+{}\b", regex_escape(&raw_dash)),
                format!(r"(?m)^\s*from\s+{}\b", regex_escape(&raw_dash)),
            ]
        }
        Language::Go => vec![
            format!(r#"import\s+(?:\(\s*)?["']{}["']"#, regex_escape(dep)),
            format!(r#"["']{}(?:/[^"']*)?["']"#, regex_escape(dep)),
        ],
        Language::Java | Language::Kotlin | Language::Scala => jvm_patterns(dep),
        Language::Csharp | Language::Fsharp => {
            let base = dep.split('.').next_back().unwrap_or(dep).to_owned();
            vec![
                format!(r"(?m)^\s*(using|open)\s+.*{}\b", regex_escape(dep)),
                format!(r"(?m)^\s*(using|open)\s+.*{}\b", regex_escape(&base)),
            ]
        }
        Language::Cc => {
            let cname = dep.replace('-', "_");
            [dep, cname.as_str()]
                .iter()
                .map(|item| {
                    format!(
                        r#"#\s*include\s*[<"](?:[^>"]*/)?{}(?:/[^>"]*|\.(?:h|hh|hpp|hxx|inc))?[>"]"#,
                        regex_escape(item)
                    )
                })
                .collect()
        }
        Language::Js | Language::Ts => {
            let spec = format!(r#"['"]{}(?:/[^'"]*)?['"]"#, regex_escape(dep));
            vec![
                format!(r"from\s+{spec}"),
                format!(r"require\(\s*{spec}\s*\)"),
                format!(r"import\(\s*{spec}\s*\)"),
                format!(r"(?m)^\s*import\s+{spec}"),
            ]
        }
        Language::Powershell => {
            let module = regex_escape(dep);
            let end = r#"(?:['"\s,;)]|$)"#;
            vec![
                format!(r#"(?mi)^\s*Import-Module\s+(?:-Name\s+)?['"]?{module}{end}"#),
                format!(r#"(?mi)^\s*using\s+module\s+['"]?{module}{end}"#),
                format!(
                    r#"(?mi)^\s*#requires\s+.*-modules\s+(?:[\w.-]+\s*,\s*)*['"]?{module}{end}"#
                ),
            ]
        }
        Language::Julia => {
            let name = regex_escape(dep);
            vec![format!(
                r"(?m)^\s*(?:using|import)\s+(?:[^\n#:]*,\s*)?{name}\b(?:\s*[:,]|\s*(?:#.*)?$|\.)"
            )]
        }
        Language::Lua => {
            let mut names = vec![dep.to_owned()];
            let stripped = dep.strip_suffix(".lua").unwrap_or(dep);
            let trimmed = stripped.strip_prefix("lua-").unwrap_or(stripped);
            names.push(trimmed.to_owned());
            names.push(trimmed.replace('-', "_"));
            names.push(trimmed.strip_prefix("lua").unwrap_or(trimmed).to_owned());
            names.extend(lua_module_alias(dep).map(str::to_owned));
            names.sort();
            names.dedup();
            let escaped: Vec<String> = names.iter().map(|name| regex_escape(name)).collect();
            vec![format!(
                r#"\brequire\s*\(?\s*['"](?:{})(?:\.[^'"]*)?['"]"#,
                escaped.join("|")
            )]
        }
        Language::Ocaml => {
            let name = regex_escape(dep);
            vec![format!(
                r"\((?:libraries|pps|preprocess_deps)\b[^()]*?[\s(]{name}(?:\.[\w.]+)?[\s)]"
            )]
        }
        Language::Ansible => {
            let name = regex_escape(dep);
            vec![format!(r"(?m)\b{name}\.\w|^\s*-\s*{name}\s*$")]
        }
        Language::Zig => {
            let name = regex_escape(dep);
            vec![
                format!(r#"\b(?:lazyDependency|dependency)\(\s*"{name}""#),
                format!(r#"@import\(\s*"{name}"\s*\)"#),
            ]
        }
        Language::Swift => {
            let module = regex_escape(dep);
            vec![format!(
                r"(?m)^\s*(?:@\w+(?:\([^)]*\))?\s+)*import\s+(?:(?:struct|class|enum|protocol|typealias|func|var|let)\s+)?{module}\b"
            )]
        }
        Language::Perl => {
            let module = regex_escape(dep);
            vec![
                format!(r"(?m)^\s*(?:use|require|no)\s+{module}\b"),
                format!(
                    r#"(?m)^\s*use\s+(?:parent|base)\s+(?:-norequire\s*,\s*)?(?:qw\s*[(/\[{{]\s*(?:[\w:]+\s+)*|['"](?:[\w:]+['"]\s*,\s*['"])*){module}\b"#
                ),
            ]
        }
        Language::Dart => {
            let escaped = regex_escape(dep);
            vec![
                format!(r#"(?m)^\s*(?:import|export|part)\s+['"]package:{escaped}/"#),
                format!(r#"(?m)^\s*include:\s*['"]?package:{escaped}/"#),
            ]
        }
        Language::Php => php_patterns(dep),
        Language::Elixir => {
            let mut patterns = vec![format!(r"(?:^|[^\w:]):{}\b", regex_escape(dep))];
            for name in elixir_modules(dep) {
                let module = regex_escape(&name);
                patterns.push(format!(
                    r"(?m)^\s*(?:alias|import|use|require)\s+{module}\b"
                ));
                patterns.push(format!(r"\b{module}\.\w"));
            }
            patterns
        }
        Language::Erlang => vec![
            format!(r#"(?m)^\s*-include(?:_lib)?\(\s*"{}/"#, regex_escape(dep)),
            format!(
                r"(?m)^\s*-(?:behaviour|behavior)\(\s*{}\s*\)",
                regex_escape(dep)
            ),
            format!(r"(?:^|[^\w:]){}:[a-z_]\w*\(", regex_escape(dep)),
        ],
        Language::Fortran => {
            let module = regex_escape(&dep.replace('-', "_"));
            vec![format!(
                r"(?mi)^\s*use\s*(?:,\s*(?:non_)?intrinsic\s*)?(?:::\s*)?{module}(?:_\w+)?\b"
            )]
        }
        Language::Dlang => {
            let roots: Vec<String> = module_forms(eco, dep)
                .iter()
                .map(|root| regex_escape(root))
                .collect();
            vec![format!(
                r"(?m)^\s*(?:(?:public|private|static)\s+)*import\s+(?:[^;]*?[,=]\s*)?(?:{})(?:\.|\s*[;,:])",
                roots.join("|")
            )]
        }
        Language::Haskell => {
            let head = r"(?m)^\s*import\s+(?:safe\s+)?(?:qualified\s+)?";
            let package = format!(r#"(?:"{}"\s+(?:qualified\s+)?)?"#, regex_escape(dep));
            haskell::module_prefixes(dep)
                .iter()
                .map(|module| format!(r"{head}(?:{package}){}(?:[.\s(]|$)", regex_escape(module)))
                .chain([format!(r#"{head}"{}"\s+[A-Z]"#, regex_escape(dep))])
                .collect()
        }
        Language::Ruby => vec![
            format!(r#"(?m)^\s*require\s+['"]{}['"]"#, regex_escape(dep)),
            format!(
                r#"(?m)^\s*require\s+['"]{}(?:/[^'"]*)?['"]"#,
                regex_escape(dep)
            ),
        ],
    };
    Ok(DepPatterns {
        strong: compile(eco, strong)?,
        weak: compile(eco, weak)?,
        shadow: compile(eco, shadow.into_iter().collect())?.pop(),
    })
}

fn elixir_modules(dep: &str) -> Vec<String> {
    let camel = |part: &str| {
        let mut chars = part.chars();
        chars
            .next()
            .map(|first| first.to_uppercase().chain(chars).collect::<String>())
            .unwrap_or_default()
    };
    let mut modules = vec![dep.split('_').map(camel).collect::<String>()];
    let head = camel(dep.split('_').next().unwrap_or(dep));
    if !modules.contains(&head) {
        modules.push(head);
    }
    modules
}

pub(crate) fn find_first_imports(
    eco: Language,
    root: &Path,
    nested: &str,
    names: &[String],
) -> Result<BTreeMap<String, (String, usize)>, DepcheckError> {
    let skips = skip_names();
    let suffixes = source_suffixes(eco);
    let mut texts: Vec<(String, String, Option<String>)> = Vec::new();
    for file in collect_sources(root, Some(nested))? {
        let Some(owned) = file.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        let fname = owned.as_str();
        if skips.contains(fname)
            || !suffixes
                .iter()
                .any(|text_value| fname.ends_with(text_value))
        {
            continue;
        }
        let Some(bytes) = read_source(&file)? else {
            continue;
        };
        let rel = file.strip_prefix(root).unwrap_or(&file);
        let text = source_text(fname, &bytes);
        let folded = (eco == Language::Powershell).then(|| text.to_lowercase());
        texts.push((dx_path::posix(rel), text, folded));
    }
    let mut out = BTreeMap::new();
    for name in names {
        let mut forms = vec![name.clone(), name.replace('-', "_"), name.replace('_', "-")];
        forms.extend(elixir_modules(name));
        forms.extend(module_forms(eco, name));
        if eco == Language::Haskell {
            forms.extend(haskell::module_prefixes(name));
        }
        let hits: Vec<&(String, String, Option<String>)> = texts
            .iter()
            .filter(|entry| {
                if eco == Language::Php {
                    return true;
                }
                let haystack = entry.2.as_ref().unwrap_or(&entry.1);
                forms.iter().any(|form| haystack.contains(form.as_str()))
            })
            .collect();
        if hits.is_empty() {
            continue;
        }
        let patterns = dep_patterns(eco, name)?;
        for entry in hits {
            let (rel, text) = (&entry.0, &entry.1);
            if let Some(at) = patterns.first_match(text) {
                let line = text.get(..at).unwrap_or_default().matches('\n').count() + 1;
                let _unused = out.insert(name.clone(), (rel.clone(), line));
                break;
            }
        }
    }
    Ok(out)
}

#[inline]
pub fn find_usages(
    eco: Language,
    sources_root: &Path,
    dep_names: &[String],
) -> Result<BTreeMap<String, crate::Usage>, DepcheckError> {
    let mut out: BTreeMap<String, crate::Usage> = dep_names
        .iter()
        .map(|key| (key.clone(), crate::Usage::default()))
        .collect();
    let files = collect_sources(sources_root, None)?;
    let skips = skip_names();
    let suffixes = source_suffixes(eco);
    let cfg_test =
        regex::Regex::new(r"(?m)^\s*#!\[cfg\(test\)\]").map_err(DepcheckError::SourcesRegex)?;
    let mut texts: Vec<(FileKind, String)> = Vec::new();
    for file in files {
        let Some(owned) = file.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        let fname = owned.as_str();
        if skips.contains(fname) {
            continue;
        }
        let has_suffix = suffixes
            .iter()
            .any(|text_value| fname.ends_with(text_value));
        if !has_suffix {
            continue;
        }
        let Some(raw) = read_source(&file)? else {
            continue;
        };
        let text = source_text(fname, &raw);
        let rel = file.strip_prefix(sources_root).unwrap_or(&file);
        let kind = if fname == "build.rs" {
            FileKind::Build
        } else if is_test_file(eco, rel) || (eco == Language::Rust && cfg_test.is_match(&text)) {
            FileKind::Test
        } else {
            FileKind::Src
        };
        texts.push((kind, text));
    }
    for dep in dep_names {
        let patterns = dep_patterns(eco, dep)?;
        let Some(entry) = out.get_mut(dep) else {
            continue;
        };
        for item in &texts {
            let (kind, text) = (&item.0, &item.1);
            if !patterns.is_match(text) {
                continue;
            }
            match *kind {
                FileKind::Build => entry.build = true,
                FileKind::Test => entry.test = true,
                FileKind::Src => entry.src = true,
            }
        }
    }
    Ok(out)
}

pub(crate) fn holds(dir: &Path, manifest: &str) -> bool {
    let Some(suffix) = manifest.strip_prefix('*') else {
        return dir.join(manifest).is_file();
    };
    fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            entry.path().is_file()
                && entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.ends_with(suffix))
        })
    })
}

#[must_use]
#[inline]
pub fn is_test_file(eco: Language, path: &Path) -> bool {
    let text = format!("/{}", dx_path::posix(path).trim_start_matches('/'));
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_owned();
    match eco {
        Language::Rust => {
            let stem = name.strip_suffix(".rs").unwrap_or(&name);
            text.contains("/tests/")
                || text.contains("/benches/")
                || name.ends_with("_test.rs")
                || name.ends_with("_tests.rs")
                || stem == "test"
                || stem == "tests"
        }
        Language::Python => {
            name.starts_with("test_") || name.ends_with("_test.py") || text.contains("/tests/")
        }
        Language::Go => {
            name.ends_with("_test.go") || text.contains("/tests/") || text.contains("/test/")
        }
        Language::Java
        | Language::Kotlin
        | Language::Scala
        | Language::Csharp
        | Language::Fsharp => {
            name.contains("Test")
                || text.to_lowercase().contains("/test/")
                || text.contains("/tests/")
        }
        Language::Cc => {
            name.to_lowercase().contains("test")
                || text.to_lowercase().contains("/test/")
                || text.contains("/tests/")
        }
        Language::Js | Language::Ts => {
            Path::new(&name)
                .file_stem()
                .and_then(|stem| Path::new(stem).extension())
                .is_some_and(|inner| inner == "test")
                || text.contains("/__tests__/")
                || text.contains("/tests/")
        }
        Language::Dart => {
            name.ends_with("_test.dart")
                || text.contains("/test/")
                || text.contains("/integration_test/")
        }
        Language::Ruby => {
            name.ends_with("_spec.rb") || name.ends_with("_test.rb") || text.contains("/tests/")
        }
        Language::Julia => {
            name == "runtests.jl" || text.contains("/test/") || text.contains("/tests/")
        }
        Language::Zig => {
            name.ends_with("_test.zig") || text.contains("/test/") || text.contains("/tests/")
        }
        Language::Php => {
            name.ends_with("Test.php") || text.contains("/tests/") || text.contains("/Tests/")
        }
        Language::Fortran | Language::Dlang => {
            text.contains("/test/") || text.contains("/tests/") || name.contains("_test.")
        }
        Language::Haskell => {
            name.ends_with("Spec.hs")
                || name.ends_with("Test.hs")
                || name.ends_with("Tests.hs")
                || text.contains("/test/")
                || text.contains("/tests/")
        }
        Language::Swift => text.contains("/Tests/") || name.ends_with("Tests.swift"),
        Language::Powershell => name.ends_with(".Tests.ps1") || text.contains("/tests/"),
        Language::Lua => {
            name.ends_with("_spec.lua") || text.contains("/spec/") || text.contains("/tests/")
        }
        Language::Ocaml | Language::Ansible => text.contains("/test/") || text.contains("/tests/"),
        Language::Perl => {
            Path::new(&name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("t"))
                || text.contains("/t/")
                || text.contains("/xt/")
        }
        Language::Elixir => name.ends_with("_test.exs") || text.contains("/test/"),
        Language::Erlang => name.ends_with("_SUITE.erl") || text.contains("/test/"),
    }
}

fn jvm_patterns(dep: &str) -> Vec<String> {
    let (group, art) = dep.rsplit_once(':').unwrap_or(("", dep));
    let art_dash = art.replace(['-', '.'], "_");
    let head = r"(?m)^\s*import\s+(?:static\s+)?";
    let prefix = match group.split_once('.') {
        Some((first, _)) => format!(r"(?:{}\.(?:\w+\.)*)?", regex_escape(first)),
        None => r"(?:\w+\.)*".to_owned(),
    };
    [art, art_dash.as_str()]
        .iter()
        .map(|name| format!(r"{head}{prefix}{}(?:\.|\b)", regex_escape(name)))
        .collect()
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum EntryKind {
    Dir,
    File,
    LinkedDir,
    Other,
}

pub(crate) fn entry_kind(entry: &DirEntry) -> EntryKind {
    match entry.file_type() {
        Ok(kind) if kind.is_dir() => EntryKind::Dir,
        Ok(kind) if kind.is_file() => EntryKind::File,
        Ok(kind) if kind.is_symlink() => {
            let target = entry.path();
            if target.is_dir() {
                EntryKind::LinkedDir
            } else if target.is_file() {
                EntryKind::File
            } else {
                EntryKind::Other
            }
        }
        Ok(_) | Err(_) => EntryKind::Other,
    }
}

pub(crate) fn list_dir(dir: &Path) -> Result<Vec<DirEntry>, DepcheckError> {
    let unreadable = |source| DepcheckError::SourcesIo {
        path: dir.to_path_buf(),
        source,
    };
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(unreadable(error)),
    };
    entries.map(|entry| entry.map_err(unreadable)).collect()
}

fn lua_module_alias(rock: &str) -> Option<&'static str> {
    match rock {
        "penlight" => Some("pl"),
        "luafilesystem" => Some("lfs"),
        "luaposix" => Some("posix"),
        _ => None,
    }
}

fn module_forms(eco: Language, dep: &str) -> Vec<String> {
    if eco != Language::Dlang {
        return Vec::new();
    }
    let root = dep.replace('-', "_");
    let mut forms = vec![root.clone()];
    if let Some(bare) = root.strip_suffix("_d").filter(|bare| !bare.is_empty()) {
        forms.push(bare.to_owned());
    }
    forms
}

fn php_patterns(dep: &str) -> Vec<String> {
    let (vendor, package) = dep.split_once('/').unwrap_or((dep, dep));
    let separators = |name: &str| {
        name.split(['-', '_', '.'])
            .map(regex_escape)
            .collect::<Vec<_>>()
            .join("[-_.]?")
    };
    let vendor_ns = separators(vendor);
    let package_ns = package
        .split(['-', '_', '.'])
        .map(regex_escape)
        .collect::<String>();
    let head = r"(?mi)(?:^\s*use\s+(?:function\s+|const\s+)?\\?|[\s(,=!]\\)";
    let mut patterns = vec![format!(r"{head}{vendor_ns}\\(?:\w+\\)*{package_ns}\b")];
    let near = vendor == package || vendor.starts_with(package) || package.starts_with(vendor);
    if near {
        patterns.push(format!(r"{head}{vendor_ns}\\"));
    }
    patterns
}

pub(crate) fn read_source(path: &Path) -> Result<Option<Vec<u8>>, DepcheckError> {
    match fs::read(path) {
        Ok(bytes) => Ok((!dx_families::is_qt_translation(path, &bytes)).then_some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(source) => Err(DepcheckError::SourcesIo {
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn regex_escape(text: &str) -> String {
    regex::escape(text)
}

fn skip_names() -> BTreeSet<&'static str> {
    [
        "jvm_deps.toml",
        "cc_deps.toml",
        "cc_lock.json",
        "JuliaProject.toml",
        "JuliaManifest.toml",
        "opam.locked",
    ]
    .into_iter()
    .chain(
        Ecosystem::ALL
            .into_iter()
            .flat_map(Ecosystem::registry_names),
    )
    .chain(dx_ecosystems::lock_files().iter().map(String::as_str))
    .collect()
}

fn source_suffixes(eco: Language) -> BTreeSet<String> {
    let mut suffixes: BTreeSet<String> = core::iter::once(eco)
        .chain(languages_naming_packages_of(eco).iter().copied())
        .flat_map(|language| dx_families::source_extensions(language.directory()))
        .collect();
    suffixes.extend(
        suffixes_without_quality(eco)
            .iter()
            .map(|&suffix| suffix.to_owned()),
    );
    suffixes
}

const fn languages_naming_packages_of(eco: Language) -> &'static [Language] {
    match eco {
        Language::Ansible => &[Language::Csharp, Language::Powershell, Language::Python],
        Language::Cc => &[Language::Go],
        Language::Csharp
        | Language::Dart
        | Language::Dlang
        | Language::Elixir
        | Language::Erlang
        | Language::Fortran
        | Language::Fsharp
        | Language::Go
        | Language::Haskell
        | Language::Java
        | Language::Js
        | Language::Julia
        | Language::Kotlin
        | Language::Lua
        | Language::Ocaml
        | Language::Perl
        | Language::Php
        | Language::Powershell
        | Language::Python
        | Language::Ruby
        | Language::Rust
        | Language::Scala
        | Language::Swift
        | Language::Ts
        | Language::Zig => &[],
    }
}

const fn suffixes_without_quality(eco: Language) -> &'static [&'static str] {
    match eco {
        Language::Csharp | Language::Fsharp => &[".fsi"],
        Language::Dart => &["analysis_options.yaml"],
        Language::Dlang => &[".di"],
        Language::Fortran => &[".F90"],
        Language::Haskell => &[".lhs"],
        Language::Ocaml => &["dune"],
        Language::Perl => &[".psgi", ".t"],
        Language::Ansible
        | Language::Cc
        | Language::Elixir
        | Language::Erlang
        | Language::Go
        | Language::Java
        | Language::Js
        | Language::Julia
        | Language::Kotlin
        | Language::Lua
        | Language::Php
        | Language::Powershell
        | Language::Python
        | Language::Ruby
        | Language::Rust
        | Language::Scala
        | Language::Swift
        | Language::Ts
        | Language::Zig => &[],
    }
}

fn source_text(name: &str, bytes: &[u8]) -> String {
    let decoded = String::from_utf8_lossy(bytes);
    let text = decoded.strip_prefix('\u{feff}').unwrap_or(&decoded);
    if Path::new(name)
        .extension()
        .is_some_and(|extension| extension == "mdx")
    {
        return mdx::without_fenced_code(text);
    }
    text.to_owned()
}
