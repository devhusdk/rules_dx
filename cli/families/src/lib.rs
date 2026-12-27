extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use serde::Deserialize;
use std::fs::File;
use std::io::{self, ErrorKind, Read as _};
use std::path::Path;
use std::sync::OnceLock;

pub const CODEGEN: &str = "@rules_dx//dx:codegen";
pub const COMMAND_TARGETS: &[&str] = &[
    GENERATE,
    GENERATE_CHECK,
    COSIGN,
    GITLEAKS,
    TRIVY,
    UV,
    DX,
    ENV,
    CODEGEN,
    DOCS_SCOPE_TOOLS,
];
pub const COSIGN: &str = "@rules_dx//deploy/private/release/cosign:cosign";
pub const DOCS_SCOPE_TOOLS: &str = "@rules_dx//tools/docs/site/mdbook:scope_tools";
pub const DX: &str = "@rules_dx//dx/launch:dx";
pub const ENV: &str = "@rules_dx//dx:env";
pub const GENERATE: &str = "@rules_dx//dx:generate";
pub const GENERATE_CHECK: &str = "@rules_dx//dx:generate_check";
pub const GITLEAKS: &str = "@rules_dx//core/quality/artifacts:gitleaks";
const LANGUAGES: &str = include_str!("../languages.json");
const QT_TRANSLATION_HEAD_BYTES: u64 = 512;
pub const TRIVY: &str = "@rules_dx//core/quality/artifacts:trivy";
pub const UV: &str = "@rules_dx//core/quality/artifacts:uv";

#[derive(Default)]
struct Core {
    attr_aspects: BTreeSet<String>,
    docs: Vec<DocsFiles>,
    families: Vec<FamilyMarks>,
    family_files: Vec<(String, String)>,
    inert: InertRules,
    quality: Vec<QualityFiles>,
    scoped: Vec<QualityFiles>,
}

impl From<CoreTable> for Core {
    #[inline]
    fn from(table: CoreTable) -> Self {
        let mut families = Vec::new();
        let mut quality = Vec::new();
        let mut scoped = Vec::new();
        let mut family_files = Vec::new();
        for row in table.quality {
            if let Some(family) = row.family {
                family_files.push((family.clone(), row.files.bzl.clone()));
                families.push(FamilyMarks {
                    family,
                    marks: [
                        row.files.file_extensions.clone(),
                        row.files.file_names.clone(),
                    ]
                    .concat(),
                    rules: row.rules,
                });
                if row.aspect_file_extensions.is_some() || !row.files.aspect_rule_kinds.is_empty() {
                    scoped.push(QualityFiles {
                        aspect_rule_kinds: row.files.aspect_rule_kinds.clone(),
                        bzl: row.files.bzl.clone(),
                        file_extensions: row.aspect_file_extensions.unwrap_or_default(),
                        aspects: row.files.aspects.clone(),
                        ..QualityFiles::default()
                    });
                }
            } else {
                scoped.push(row.files.clone());
            }
            quality.push(row.files);
        }
        Self {
            attr_aspects: table.attr_aspects.into_values().flatten().collect(),
            docs: table.docs,
            families,
            family_files,
            inert: table.inert,
            quality,
            scoped,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct CoreTable {
    attr_aspects: BTreeMap<String, Vec<String>>,
    docs: Vec<DocsFiles>,
    inert: InertRules,
    quality: Vec<ManifestQuality>,
}

#[derive(Debug, Clone, Default, Eq, PartialEq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct DocsFiles {
    pub aspects: Vec<String>,
    pub bzl: String,
    #[serde(skip)]
    pub languages: Vec<String>,
}

impl DocsFiles {
    #[inline]
    #[must_use]
    pub fn labels(&self) -> Vec<String> {
        self.aspects
            .iter()
            .map(|name| format!("{}%{name}", self.bzl))
            .collect()
    }
}

#[derive(Debug, Clone, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct FamilyMarks {
    pub family: String,
    pub marks: Vec<String>,
    pub rules: Vec<String>,
}

#[derive(Debug, Clone, Default, Eq, PartialEq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct Hub {
    pub ecosystem: String,
    pub extension: String,
    pub hub: String,
    pub import: Option<Import>,
    pub imports: String,
    pub lock: Option<String>,
    pub manifest: String,
    pub resolver: Option<String>,
    pub sources: Vec<String>,
    pub state: Option<String>,
    pub tag: Option<String>,
}

#[derive(Debug, Clone, Default, Eq, PartialEq, Deserialize)]
#[serde(default)]
pub struct Import {
    pub files: Vec<String>,
    pub locks: bool,
    pub together: bool,
    pub tool: String,
    pub unlocked: Option<Unlocked>,
}

#[derive(Debug, Clone, Default, Eq, PartialEq, Deserialize)]
#[serde(default)]
pub struct Unlocked {
    pub key: String,
    pub not_beside: String,
}

#[derive(Debug, Clone, Default, Eq, PartialEq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct InertRules {
    pub kinds: BTreeSet<String>,
    pub rule_files: BTreeSet<String>,
}

#[derive(Debug, Clone, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct LanguageLicenses {
    pub language: String,
    pub licenses: Vec<License>,
    pub marks: Vec<String>,
}

#[derive(Debug, Clone, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct LanguageMarks {
    pub content: Vec<String>,
    pub family: String,
    pub language: String,
    pub marks: Vec<String>,
}

#[derive(Deserialize)]
struct Languages {
    #[serde(default)]
    core: CoreTable,
    languages: Vec<Manifest>,
}

#[derive(Debug, Clone, Default, Eq, PartialEq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct License {
    pub id: String,
    pub platforms: Vec<String>,
}

#[derive(Deserialize)]
struct Manifest {
    #[serde(default)]
    commands: BTreeMap<String, String>,
    docs: Option<DocsFiles>,
    #[serde(default)]
    ecosystems: Vec<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    platforms: Vec<String>,
    quality: Option<ManifestQuality>,
    #[serde(default)]
    rule_files: Vec<String>,
    setup: Option<Setup>,
    #[serde(default)]
    shared_rule_files: Vec<String>,
}

#[derive(Deserialize)]
struct ManifestQuality {
    #[serde(default)]
    aspect_file_extensions: Option<Vec<String>>,
    #[serde(default)]
    family: Option<String>,
    #[serde(flatten)]
    files: QualityFiles,
    #[serde(default)]
    rules: Vec<String>,
    #[serde(default)]
    source_edges: BTreeMap<String, BTreeSet<String>>,
}

#[derive(Debug, Clone, Default, Eq, PartialEq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct QualityFiles {
    pub aspect_rule_kinds: Vec<String>,
    pub aspect_yaml_keys: Vec<String>,
    pub aspects: BTreeMap<String, Vec<String>>,
    pub bzl: String,
    pub file_extensions: Vec<String>,
    pub file_names: Vec<String>,
    pub licenses: Vec<String>,
    #[serde(skip)]
    pub platforms: Vec<String>,
    pub tools: Vec<String>,
}

impl QualityFiles {
    #[inline]
    #[must_use]
    pub fn labels(&self, command: &str) -> Vec<String> {
        self.aspects
            .get(command)
            .into_iter()
            .flatten()
            .map(|name| format!("{}%{name}", self.bzl))
            .collect()
    }

    #[inline]
    #[must_use]
    pub fn requirements(&self) -> Vec<Vec<String>> {
        let content = self.yaml_keys_mark();
        let files = if content.is_some() {
            &[][..]
        } else {
            self.file_extensions.as_slice()
        };
        let present = files
            .iter()
            .chain(&self.file_names)
            .cloned()
            .chain(content)
            .chain(self.licenses.iter().map(|id| license_mark(id)))
            .chain(
                self.aspect_rule_kinds
                    .iter()
                    .map(|kind| rule_kind_mark(kind)),
            )
            .collect();
        let mut all = vec![present];
        if !self.tools.is_empty() {
            all.push(self.tools.iter().map(|id| tool_mark(id)).collect());
        }
        all
    }

    #[inline]
    #[must_use]
    pub fn yaml_keys_mark(&self) -> Option<String> {
        (!self.aspect_yaml_keys.is_empty()).then(|| yaml_keys_mark(&self.aspect_yaml_keys))
    }

    #[inline]
    #[must_use]
    pub fn runs_on(&self, platform: &str) -> bool {
        self.platforms.is_empty() || self.platforms.iter().any(|supported| supported == platform)
    }

    #[inline]
    #[must_use]
    pub fn wanted(&self, marks: &BTreeSet<String>) -> bool {
        self.requirements()
            .iter()
            .all(|any| any.iter().any(|mark| marks.contains(mark)))
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Setup {
    build_settings: bool,
    flags: Vec<String>,
    hubs: Vec<Hub>,
    import: Option<Import>,
    licenses: Vec<License>,
}

#[inline]
#[must_use]
pub fn build_settings_off<'names, I>(names: I) -> Vec<String>
where
    I: IntoIterator<Item = &'names str>,
{
    let wanted: BTreeSet<&str> = names.into_iter().collect();
    let (used, unused): (Vec<Manifest>, Vec<Manifest>) = shipped()
        .into_iter()
        .partition(|manifest| wanted.contains(manifest.name.as_str()));
    if used.is_empty() {
        return Vec::new();
    }
    let mut off: Vec<String> = unused
        .into_iter()
        .filter(|manifest| {
            manifest
                .setup
                .as_ref()
                .is_some_and(|setup| setup.build_settings)
        })
        .map(|manifest| manifest.name)
        .collect();
    off.sort_unstable();
    off
}

#[inline]
#[must_use]
pub fn command(lang: &str, tool: &str) -> Option<&'static str> {
    commands()
        .get(lang)
        .and_then(|table| table.get(tool))
        .map(String::as_str)
}

fn commands() -> &'static BTreeMap<String, BTreeMap<String, String>> {
    static ALL: OnceLock<BTreeMap<String, BTreeMap<String, String>>> = OnceLock::new();
    ALL.get_or_init(|| {
        shipped()
            .into_iter()
            .filter(|manifest| !manifest.commands.is_empty())
            .map(|manifest| (manifest.name, manifest.commands))
            .collect()
    })
}

#[inline]
#[must_use]
pub fn core_attr_aspects() -> &'static BTreeSet<String> {
    &shipped_core().attr_aspects
}

#[inline]
#[must_use]
pub fn core_docs() -> &'static [DocsFiles] {
    &shipped_core().docs
}

#[inline]
#[must_use]
pub fn core_families() -> &'static [FamilyMarks] {
    &shipped_core().families
}

#[inline]
#[must_use]
pub fn core_inert() -> &'static InertRules {
    &shipped_core().inert
}

#[inline]
#[must_use]
pub fn core_quality() -> &'static [QualityFiles] {
    &shipped_core().quality
}

#[inline]
#[must_use]
pub fn core_scoped_quality() -> &'static [QualityFiles] {
    &shipped_core().scoped
}

#[inline]
#[must_use]
pub fn disabled_mark(id: &str) -> String {
    format!("disabled:{id}")
}

#[inline]
pub fn docs_languages() -> &'static [DocsFiles] {
    static ALL: OnceLock<Vec<DocsFiles>> = OnceLock::new();
    ALL.get_or_init(|| merge_docs(shipped()))
}

fn dedupe(values: &mut Vec<String>) {
    let unique: BTreeSet<String> = values.drain(..).collect();
    *values = unique.into_iter().collect();
}

#[inline]
#[must_use]
pub fn hub(ecosystem: &str) -> Option<&'static Hub> {
    hubs()
        .iter()
        .find(|candidate| candidate.ecosystem == ecosystem)
}

#[inline]
pub fn hubs() -> &'static [Hub] {
    static ALL: OnceLock<Vec<Hub>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all: Vec<Hub> = shipped()
            .into_iter()
            .filter_map(|manifest| manifest.setup)
            .flat_map(|setup| setup.hubs)
            .collect();
        all.sort_by(|left, right| left.ecosystem.cmp(&right.ecosystem));
        all
    })
}

#[inline]
pub fn module_imports() -> &'static [Import] {
    static ALL: OnceLock<Vec<Import>> = OnceLock::new();
    ALL.get_or_init(|| {
        shipped()
            .into_iter()
            .filter_map(|manifest| manifest.setup?.import)
            .collect()
    })
}

#[inline]
pub fn installed<'labels, I>(labels: I) -> Vec<String>
where
    I: IntoIterator<Item = &'labels str>,
{
    let pairs: BTreeSet<(&str, &str)> = labels
        .into_iter()
        .map(|label| label.split_once('%').unwrap_or((label, "")))
        .collect();
    let files: BTreeSet<&str> = pairs.iter().map(|&(file, _)| file).collect();
    let languages = shipped().into_iter().filter_map(|manifest| {
        let quality = manifest.quality?;
        let bzl = quality.files.bzl;
        let ids = [Some(manifest.name), quality.family];
        Some(
            ids.into_iter()
                .flatten()
                .map(move |id| (id, bzl.clone()))
                .collect::<Vec<_>>(),
        )
    });
    let core = shipped_core()
        .family_files
        .iter()
        .cloned()
        .map(|row| vec![row]);
    let mut ids: BTreeSet<String> = languages
        .chain(core)
        .flatten()
        .filter(|entry| files.contains(entry.1.as_str()))
        .map(|(id, _)| id)
        .collect();
    for row in core_scoped_quality() {
        let Some(tool) = row.tools.first().filter(|_| row.tools.len() == 1usize) else {
            continue;
        };
        let runs = row
            .aspects
            .values()
            .flatten()
            .any(|name| pairs.contains(&(row.bzl.as_str(), name.as_str())));
        if runs {
            let _new = ids.insert(tool.clone());
        }
    }
    ids.into_iter().collect()
}

#[inline]
#[must_use]
pub fn language_commands(lang: &str) -> Vec<&'static str> {
    commands()
        .get(lang)
        .into_iter()
        .flat_map(|table| table.values().map(String::as_str))
        .collect()
}

#[inline]
#[must_use]
pub fn license_mark(id: &str) -> String {
    format!("license:{id}")
}

#[inline]
pub fn licenses() -> &'static [LanguageLicenses] {
    static ALL: OnceLock<Vec<LanguageLicenses>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all: Vec<LanguageLicenses> = shipped()
            .into_iter()
            .filter_map(|manifest| {
                let licenses = manifest.setup?.licenses;
                if licenses.is_empty() {
                    return None;
                }
                let marks = manifest
                    .quality
                    .map(|quality| {
                        [quality.files.file_extensions, quality.files.file_names].concat()
                    })
                    .unwrap_or_default();
                Some(LanguageLicenses {
                    language: manifest.name,
                    licenses,
                    marks,
                })
            })
            .collect();
        all.sort_by(|left, right| left.language.cmp(&right.language));
        all
    })
}

fn merge_docs(manifests: Vec<Manifest>) -> Vec<DocsFiles> {
    let mut merged: BTreeMap<String, DocsFiles> = BTreeMap::default();
    for manifest in manifests {
        if let Some(docs) = manifest.docs {
            let entry = merged.entry(docs.bzl.clone()).or_default();
            entry.bzl = docs.bzl;
            entry.languages.push(manifest.name);
            entry.aspects.extend(docs.aspects);
        }
    }
    merged
        .into_values()
        .map(|mut files| {
            dedupe(&mut files.languages);
            dedupe(&mut files.aspects);
            files
        })
        .collect()
}

fn merge_source_edges(manifests: Vec<Manifest>) -> BTreeMap<String, BTreeSet<String>> {
    let mut merged: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (attribute, kinds) in manifests
        .into_iter()
        .filter_map(|manifest| manifest.quality)
        .flat_map(|quality| quality.source_edges)
    {
        merged.entry(attribute).or_default().extend(kinds);
    }
    merged
}

fn merge_quality(manifests: Vec<Manifest>) -> Vec<QualityFiles> {
    let mut merged: BTreeMap<String, QualityFiles> = BTreeMap::default();
    for manifest in manifests {
        if let Some(quality) = manifest.quality.map(|wrapped| wrapped.files) {
            let entry = merged.entry(quality.bzl.clone()).or_default();
            entry.bzl = quality.bzl;
            entry.file_extensions.extend(quality.file_extensions);
            entry.file_names.extend(quality.file_names);
            entry.aspect_yaml_keys.extend(quality.aspect_yaml_keys);
            entry.licenses.extend(quality.licenses);
            entry.platforms.extend(manifest.platforms);
            for (command, names) in quality.aspects {
                entry.aspects.entry(command).or_default().extend(names);
            }
        }
    }
    merged
        .into_values()
        .map(|mut files| {
            dedupe(&mut files.file_extensions);
            dedupe(&mut files.file_names);
            dedupe(&mut files.aspect_yaml_keys);
            dedupe(&mut files.licenses);
            dedupe(&mut files.platforms);
            files
        })
        .collect()
}

#[inline]
#[must_use]
pub fn platforms(language: &str) -> Vec<String> {
    shipped()
        .into_iter()
        .filter(|manifest| manifest.name == language)
        .flat_map(|manifest| manifest.platforms)
        .collect()
}

#[inline]
pub fn quality_languages() -> &'static [QualityFiles] {
    static ALL: OnceLock<Vec<QualityFiles>> = OnceLock::new();
    ALL.get_or_init(|| merge_quality(shipped()))
}

#[inline]
pub fn quality_marks() -> &'static [LanguageMarks] {
    static ALL: OnceLock<Vec<LanguageMarks>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all: Vec<LanguageMarks> = shipped()
            .into_iter()
            .filter_map(|manifest| {
                let quality = manifest.quality?;
                Some(LanguageMarks {
                    content: quality.files.yaml_keys_mark().into_iter().collect(),
                    family: quality.family.unwrap_or_else(|| manifest.name.clone()),
                    language: manifest.name,
                    marks: [quality.files.file_extensions, quality.files.file_names].concat(),
                })
            })
            .collect();
        all.sort_by(|left, right| left.language.cmp(&right.language));
        all
    })
}

#[inline]
#[must_use]
pub fn repo_relative(label: &str) -> &str {
    label.strip_prefix("@rules_dx//").unwrap_or(label)
}

#[inline]
#[must_use]
pub fn resolvers(language: &str) -> Vec<String> {
    let mut labels: Vec<String> = shipped()
        .into_iter()
        .filter(|manifest| manifest.name == language)
        .filter_map(|manifest| manifest.setup)
        .flat_map(|setup| setup.hubs)
        .filter_map(|candidate| candidate.resolver)
        .collect();
    labels.sort();
    labels
}

#[inline]
pub fn setup_flags<'names, I>(names: I) -> Vec<(String, Vec<String>)>
where
    I: IntoIterator<Item = &'names str>,
{
    let wanted: BTreeSet<&str> = names.into_iter().collect();
    let mut found: Vec<(String, Vec<String>)> = shipped()
        .into_iter()
        .filter(|manifest| wanted.contains(manifest.name.as_str()))
        .filter_map(|manifest| Some((manifest.name, manifest.setup?.flags)))
        .filter(|entry| !entry.1.is_empty())
        .collect();
    found.sort();
    found
}

#[inline]
#[must_use]
pub fn source_edges() -> &'static BTreeMap<String, BTreeSet<String>> {
    static ALL: OnceLock<BTreeMap<String, BTreeSet<String>>> = OnceLock::new();
    ALL.get_or_init(|| merge_source_edges(shipped()))
}

#[inline]
#[must_use]
pub fn source_extensions(language: &str) -> BTreeSet<String> {
    extensions_sharing_ecosystem(shipped(), language)
}

fn extensions_sharing_ecosystem(manifests: Vec<Manifest>, language: &str) -> BTreeSet<String> {
    let ecosystems: BTreeSet<String> = manifests
        .iter()
        .filter(|manifest| manifest.name == language)
        .flat_map(|manifest| manifest.ecosystems.iter().cloned())
        .collect();
    manifests
        .into_iter()
        .filter(|manifest| {
            manifest.name == language
                || manifest
                    .ecosystems
                    .iter()
                    .any(|ecosystem| ecosystems.contains(ecosystem))
        })
        .filter_map(|manifest| manifest.quality)
        .flat_map(|quality| quality.files.file_extensions)
        .collect()
}

#[inline]
#[must_use]
pub fn has_ts_extension(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("ts"))
}

#[inline]
#[must_use]
pub fn is_qt_translation(path: &Path, head: &[u8]) -> bool {
    let text = head
        .strip_prefix(b"\xef\xbb\xbf")
        .unwrap_or(head)
        .trim_ascii_start();
    has_ts_extension(path) && (text.starts_with(b"<?xml") || text.starts_with(b"<!DOCTYPE TS"))
}

#[inline]
pub fn is_qt_translation_file(path: &Path) -> io::Result<Option<bool>> {
    if !has_ts_extension(path) {
        return Ok(Some(false));
    }
    let mut head = Vec::new();
    match File::open(path)
        .and_then(|file| file.take(QT_TRANSLATION_HEAD_BYTES).read_to_end(&mut head))
    {
        Ok(_) => Ok(Some(is_qt_translation(path, &head))),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Ok(None)
        }
        Err(_) if path.is_dir() => Ok(None),
        Err(error) => Err(error),
    }
}

fn shipped() -> Vec<Manifest> {
    shipped_table()
        .map(|table| table.languages)
        .unwrap_or_default()
}

fn shipped_core() -> &'static Core {
    static CORE: OnceLock<Core> = OnceLock::new();
    CORE.get_or_init(|| {
        shipped_table()
            .map(|table| Core::from(table.core))
            .unwrap_or_default()
    })
}

fn shipped_table() -> Option<Languages> {
    serde_json::from_str::<Languages>(LANGUAGES).ok()
}

#[derive(Debug, Clone, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct RuleOwners<'table> {
    language: Option<&'table str>,
    shared: Vec<(&'table str, &'table [String])>,
}

impl<'table> RuleOwners<'table> {
    #[inline]
    #[must_use]
    pub fn languages(&self, sources: &[String]) -> Vec<&'table str> {
        let shared = self.shared.iter().filter(|(_, extensions)| {
            sources.iter().any(|source| {
                extensions
                    .iter()
                    .any(|extension| source.ends_with(extension.as_str()))
            })
        });
        self.language
            .into_iter()
            .chain(shared.map(|(language, _)| *language))
            .collect()
    }
}

#[inline]
#[must_use]
pub fn rule_owners(file: &str) -> RuleOwners<'static> {
    static ALL: OnceLock<Vec<Manifest>> = OnceLock::new();
    owners_of(ALL.get_or_init(shipped), core_inert(), file)
}

fn owners_of<'table>(
    manifests: &'table [Manifest],
    inert: &InertRules,
    file: &str,
) -> RuleOwners<'table> {
    if inert.rule_files.contains(file) {
        return RuleOwners::default();
    }
    let lists = |files: &[String]| files.iter().any(|listed| listed == file);
    let folder = file
        .strip_prefix("//")
        .and_then(|path| path.split(['/', ':']).next());
    let language = manifests
        .iter()
        .find(|manifest| lists(&manifest.rule_files))
        .or_else(|| {
            manifests
                .iter()
                .find(|manifest| Some(manifest.name.as_str()) == folder)
        })
        .map(|manifest| manifest.name.as_str());
    let shared = manifests
        .iter()
        .filter(|manifest| lists(&manifest.shared_rule_files))
        .filter_map(|manifest| {
            let quality = manifest.quality.as_ref()?;
            Some((
                manifest.name.as_str(),
                quality.files.file_extensions.as_slice(),
            ))
        })
        .collect();
    RuleOwners { language, shared }
}

#[inline]
#[must_use]
pub fn rule_kind_mark(kind: &str) -> String {
    format!("rule:{kind}")
}

#[inline]
#[must_use]
pub fn rule_kind_marks() -> Vec<String> {
    let mut marks: Vec<String> = core_scoped_quality()
        .iter()
        .flat_map(|row| &row.aspect_rule_kinds)
        .map(|kind| rule_kind_mark(kind))
        .collect();
    marks.sort_unstable();
    marks.dedup();
    marks
}

#[inline]
#[must_use]
pub fn tool_mark(id: &str) -> String {
    format!("tool:{id}")
}

#[inline]
#[must_use]
pub fn yaml_keys_mark(keys: &[String]) -> String {
    format!("yaml_keys:{}", keys.join(","))
}

#[cfg(test)]
mod tests;
