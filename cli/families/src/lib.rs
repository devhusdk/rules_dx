//! The language and family tables shipped with the CLI: quality and docs aspect files, setup hubs,
//! licenses, flags and the tool commands each language contributes.

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use serde::Deserialize;
use std::sync::OnceLock;

/// Label of the `codegen` command target.
pub const CODEGEN: &str = "@rules_dx//dx:codegen";
/// Every command target that is not contributed by a language.
pub const COMMAND_TARGETS: &[&str] = &[
    GENERATE,
    GENERATE_CHECK,
    COSIGN,
    GITLEAKS,
    TRIVY,
    DX,
    ENV,
    CODEGEN,
    DOCS_SCOPE_TOOLS,
];
/// Label of the release signing tool.
pub const COSIGN: &str = "@rules_dx//deploy/private/release:cosign";
/// Label of the docs scope tools target.
pub const DOCS_SCOPE_TOOLS: &str = "@rules_dx//tools/docs/site:scope_tools";
/// Label of the `dx` launcher.
pub const DX: &str = "@rules_dx//dx/launch:dx";
/// Label of the environment printer.
pub const ENV: &str = "@rules_dx//dx:env";
/// Label of the `generate` command target.
pub const GENERATE: &str = "@rules_dx//dx:generate";
/// Label of the `generate_check` command target.
pub const GENERATE_CHECK: &str = "@rules_dx//dx:generate_check";
/// Label of the secret scanner.
pub const GITLEAKS: &str = "@rules_dx//core/quality/artifacts:gitleaks";
const LANGUAGES: &str = include_str!("../languages.json");
/// Label of the vulnerability scanner.
pub const TRIVY: &str = "@rules_dx//core/quality/artifacts:trivy";

#[derive(Default)]
struct Core {
    docs: Vec<DocsFiles>,
    families: Vec<FamilyMarks>,
    family_files: Vec<(String, String)>,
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
                });
                if let Some(file_extensions) = row.aspect_file_extensions {
                    scoped.push(QualityFiles {
                        bzl: row.files.bzl.clone(),
                        file_extensions,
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
            docs: table.docs,
            families,
            family_files,
            quality,
            scoped,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct CoreTable {
    docs: Vec<DocsFiles>,
    quality: Vec<ManifestQuality>,
}

/// The files a docs aspect file applies to.
#[derive(Debug, Clone, Default, Eq, PartialEq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct DocsFiles {
    /// Names of the aspects the file defines.
    pub aspects: Vec<String>,
    /// Label of the `.bzl` file defining the aspects.
    pub bzl: String,
    /// File extensions the aspects document.
    pub file_extensions: Vec<String>,
}

impl DocsFiles {
    /// Labels of every aspect of this file, as `bzl%aspect`.
    #[inline]
    #[must_use]
    pub fn labels(&self) -> Vec<String> {
        self.aspects
            .iter()
            .map(|name| format!("{}%{name}", self.bzl))
            .collect()
    }
}

/// The marks one core family contributes.
#[derive(Debug, Clone, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct FamilyMarks {
    /// Family name.
    pub family: String,
    /// File extensions and file names of the family.
    pub marks: Vec<String>,
}

/// A dependency hub a language sets up.
#[derive(Debug, Clone, Default, Eq, PartialEq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct Hub {
    /// Package ecosystem the hub belongs to.
    pub ecosystem: String,
    /// Module extension that creates the hub.
    pub extension: String,
    /// Name of the hub repository.
    pub hub: String,
    /// Label of the imports file.
    pub imports: String,
    /// Lock file name, when the ecosystem has one.
    pub lock: Option<String>,
    /// Manifest file name.
    pub manifest: String,
    /// Label of the lock resolver, when the ecosystem has one.
    pub resolver: Option<String>,
    /// State file name, when the hub keeps one.
    pub state: Option<String>,
    /// Module extension tag that declares the hub.
    pub tag: Option<String>,
}

/// The licenses one language needs accepted.
#[derive(Debug, Clone, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct LanguageLicenses {
    /// Language name.
    pub language: String,
    /// Licenses the language lists.
    pub licenses: Vec<License>,
    /// File extensions and file names of the language.
    pub marks: Vec<String>,
}

/// The marks one language contributes.
#[derive(Debug, Clone, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct LanguageMarks {
    /// Family the language belongs to.
    pub family: String,
    /// Language name.
    pub language: String,
    /// File extensions and file names of the language.
    pub marks: Vec<String>,
}

#[derive(Deserialize)]
struct Languages {
    #[serde(default)]
    core: CoreTable,
    languages: Vec<Manifest>,
}

/// A license a language needs accepted before its tools run.
#[derive(Debug, Clone, Default, Eq, PartialEq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct License {
    /// License id.
    pub id: String,
    /// Platforms the license applies to.
    pub platforms: Vec<String>,
}

#[derive(Deserialize)]
struct Manifest {
    #[serde(default)]
    commands: BTreeMap<String, String>,
    docs: Option<DocsFiles>,
    #[serde(default)]
    lockfiles: Vec<String>,
    #[serde(default)]
    manifests: Vec<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    pins: Vec<String>,
    #[serde(default)]
    platforms: Vec<String>,
    quality: Option<ManifestQuality>,
    setup: Option<Setup>,
}

#[derive(Deserialize)]
struct ManifestQuality {
    #[serde(default)]
    aspect_file_extensions: Option<Vec<String>>,
    #[serde(default)]
    family: Option<String>,
    #[serde(flatten)]
    files: QualityFiles,
}

/// The files a quality aspect file applies to.
#[derive(Debug, Clone, Default, Eq, PartialEq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct QualityFiles {
    /// Aspect names by command.
    pub aspects: BTreeMap<String, Vec<String>>,
    /// Label of the `.bzl` file defining the aspects.
    pub bzl: String,
    /// File extensions the aspects check.
    pub file_extensions: Vec<String>,
    /// File names the aspects check.
    pub file_names: Vec<String>,
    /// Licenses that also select the aspects.
    pub licenses: Vec<String>,
    /// Platforms the aspects run on, any when empty.
    #[serde(skip)]
    pub platforms: Vec<String>,
    /// Tools of which one must be selected, any when empty.
    pub tools: Vec<String>,
}

impl QualityFiles {
    /// Labels of the aspects for `command`, as `bzl%aspect`.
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

    /// The mark sets that each need one mark present to select these aspects.
    #[inline]
    #[must_use]
    pub fn requirements(&self) -> Vec<Vec<String>> {
        let present = self
            .file_extensions
            .iter()
            .chain(&self.file_names)
            .cloned()
            .chain(self.licenses.iter().map(|id| license_mark(id)))
            .collect();
        let mut all = vec![present];
        if !self.tools.is_empty() {
            all.push(self.tools.iter().map(|id| tool_mark(id)).collect());
        }
        all
    }

    /// Whether the aspects run on `platform`.
    #[inline]
    #[must_use]
    pub fn runs_on(&self, platform: &str) -> bool {
        self.platforms.is_empty() || self.platforms.iter().any(|supported| supported == platform)
    }

    /// Whether any of `marks` selects these aspects.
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
    cc_toolchains: bool,
    flags: Vec<String>,
    hubs: Vec<Hub>,
    licenses: Vec<License>,
}

/// Whether the named languages need no C++ toolchains.
#[inline]
#[must_use]
pub fn cc_toolchains_off<'names, I>(names: I) -> bool
where
    I: IntoIterator<Item = &'names str>,
{
    let wanted: BTreeSet<&str> = names.into_iter().collect();
    let languages: Vec<Manifest> = shipped()
        .into_iter()
        .filter(|manifest| wanted.contains(manifest.name.as_str()))
        .collect();
    !languages.is_empty()
        && !languages.iter().any(|manifest| {
            manifest
                .setup
                .as_ref()
                .is_some_and(|setup| setup.cc_toolchains)
        })
}

/// The command label of `tool` for `lang`.
#[inline]
#[must_use]
pub fn command(lang: &str, tool: &str) -> Option<&'static str> {
    commands()
        .get(lang)
        .and_then(|table| table.get(tool))
        .map(String::as_str)
}

/// Every command label, the fixed targets first.
#[inline]
pub fn command_labels() -> impl Iterator<Item = &'static str> {
    COMMAND_TARGETS.iter().copied().chain(
        commands()
            .values()
            .flat_map(|table| table.values().map(String::as_str)),
    )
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

/// The docs aspect files of the core families.
#[inline]
#[must_use]
pub fn core_docs() -> &'static [DocsFiles] {
    &shipped_core().docs
}

/// The marks of the core families.
#[inline]
#[must_use]
pub fn core_families() -> &'static [FamilyMarks] {
    &shipped_core().families
}

/// The quality aspect files of the core families.
#[inline]
#[must_use]
pub fn core_quality() -> &'static [QualityFiles] {
    &shipped_core().quality
}

/// The core quality aspect files scoped to the files they check.
#[inline]
#[must_use]
pub fn core_scoped_quality() -> &'static [QualityFiles] {
    &shipped_core().scoped
}

/// The mark that records a disabled tool.
#[inline]
#[must_use]
pub fn disabled_mark(id: &str) -> String {
    format!("disabled:{id}")
}

/// The docs aspect files of every language, merged by file.
#[inline]
pub fn docs_languages() -> &'static [DocsFiles] {
    static ALL: OnceLock<Vec<DocsFiles>> = OnceLock::new();
    ALL.get_or_init(|| merge_docs(shipped()))
}

/// Sort and deduplicate `values`.
fn dedupe(values: &mut Vec<String>) {
    let unique: BTreeSet<String> = values.drain(..).collect();
    *values = unique.into_iter().collect();
}

/// The hub of `ecosystem`.
#[inline]
#[must_use]
pub fn hub(ecosystem: &str) -> Option<&'static Hub> {
    hubs()
        .iter()
        .find(|candidate| candidate.ecosystem == ecosystem)
}

/// Every hub, ordered by ecosystem.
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

/// The ids of the families and tools whose aspect `labels` are installed.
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

/// Every command label of `lang`.
#[inline]
#[must_use]
pub fn language_commands(lang: &str) -> Vec<&'static str> {
    commands()
        .get(lang)
        .into_iter()
        .flat_map(|table| table.values().map(String::as_str))
        .collect()
}

/// The sorted names of every language.
#[inline]
#[must_use]
pub fn language_names() -> Vec<String> {
    let mut names: Vec<String> = shipped()
        .into_iter()
        .map(|manifest| manifest.name)
        .collect();
    names.sort();
    names
}

/// The mark that records an accepted license.
#[inline]
#[must_use]
pub fn license_mark(id: &str) -> String {
    format!("license:{id}")
}

/// The licenses each language lists, ordered by language.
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
            entry.file_extensions.extend(docs.file_extensions);
            entry.aspects.extend(docs.aspects);
        }
    }
    merged
        .into_values()
        .map(|mut files| {
            dedupe(&mut files.file_extensions);
            dedupe(&mut files.aspects);
            files
        })
        .collect()
}

fn merge_quality(manifests: Vec<Manifest>) -> Vec<QualityFiles> {
    let mut merged: BTreeMap<String, QualityFiles> = BTreeMap::default();
    for manifest in manifests {
        if let Some(quality) = manifest.quality.map(|wrapped| wrapped.files) {
            let entry = merged.entry(quality.bzl.clone()).or_default();
            entry.bzl = quality.bzl;
            entry.file_extensions.extend(quality.file_extensions);
            entry.file_names.extend(quality.file_names);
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
            dedupe(&mut files.licenses);
            dedupe(&mut files.platforms);
            files
        })
        .collect()
}

/// Merge the docs aspect files of the manifests in `texts`.
///
/// # Errors
///
/// Returns the first manifest that is not valid JSON.
#[inline]
pub fn parse_docs(texts: &[&str]) -> Result<Vec<DocsFiles>, serde_json::Error> {
    Ok(merge_docs(parse_manifests(texts)?))
}

fn parse_manifests(texts: &[&str]) -> Result<Vec<Manifest>, serde_json::Error> {
    texts
        .iter()
        .map(|text| serde_json::from_str(text))
        .collect()
}

/// Merge the quality aspect files of the manifests in `texts`.
///
/// # Errors
///
/// Returns the first manifest that is not valid JSON.
#[inline]
pub fn parse_quality(texts: &[&str]) -> Result<Vec<QualityFiles>, serde_json::Error> {
    Ok(merge_quality(parse_manifests(texts)?))
}

/// The quality aspect files of every language, merged by file.
#[inline]
pub fn quality_languages() -> &'static [QualityFiles] {
    static ALL: OnceLock<Vec<QualityFiles>> = OnceLock::new();
    ALL.get_or_init(|| merge_quality(shipped()))
}

/// The extensions, without the dot, of files that only hold code or prose: every language
/// extension and Markdown, minus any extension a manifest, lockfile or pin also uses.
#[inline]
pub fn source_extensions() -> &'static BTreeSet<String> {
    static ALL: OnceLock<BTreeSet<String>> = OnceLock::new();
    ALL.get_or_init(|| {
        let languages = shipped();
        let data: BTreeSet<&str> = languages
            .iter()
            .flat_map(|manifest| manifest.manifests.iter().chain(&manifest.lockfiles))
            .chain(languages.iter().flat_map(|manifest| &manifest.pins))
            .filter_map(|name| name.rsplit_once('.').map(|(_, extension)| extension))
            .collect();
        let markdown = core_families()
            .iter()
            .filter(|family| family.family == "markdown")
            .flat_map(|family| &family.marks);
        languages
            .iter()
            .filter_map(|manifest| manifest.quality.as_ref())
            .flat_map(|quality| &quality.files.file_extensions)
            .chain(markdown)
            .filter_map(|mark| mark.strip_prefix('.'))
            .filter(|extension| !data.contains(extension))
            .map(str::to_owned)
            .collect()
    })
}

/// The marks of every language with quality checks, ordered by language.
#[inline]
pub fn quality_marks() -> &'static [LanguageMarks] {
    static ALL: OnceLock<Vec<LanguageMarks>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all: Vec<LanguageMarks> = shipped()
            .into_iter()
            .filter_map(|manifest| {
                let quality = manifest.quality?;
                Some(LanguageMarks {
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

/// `label` without its `@rules_dx//` repository prefix.
#[inline]
#[must_use]
pub fn repo_relative(label: &str) -> &str {
    label.strip_prefix("@rules_dx//").unwrap_or(label)
}

/// The sorted lock resolver labels of `language`.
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

/// The setup flags of the named languages, by language.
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

/// The mark that records a selected tool.
#[inline]
#[must_use]
pub fn tool_mark(id: &str) -> String {
    format!("tool:{id}")
}

#[cfg(test)]
mod tests;
