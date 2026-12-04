#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde::Deserialize;

#[derive(Debug, Clone, Default, Eq, PartialEq, Deserialize)]
#[serde(default)]
pub struct QualityFiles {
    pub bzl: String,
    pub file_extensions: Vec<String>,
    pub file_names: Vec<String>,
    pub licenses: Vec<String>,
    pub tools: Vec<String>,
    pub aspects: BTreeMap<String, Vec<String>>,
    #[serde(skip)]
    pub platforms: Vec<String>,
}

impl QualityFiles {
    #[must_use]
    pub fn wanted(&self, marks: &BTreeSet<String>) -> bool {
        let present = self
            .file_extensions
            .iter()
            .chain(&self.file_names)
            .any(|mark| marks.contains(mark))
            || self
                .licenses
                .iter()
                .any(|id| marks.contains(&license_mark(id)));
        present
            && (self.tools.is_empty() || self.tools.iter().any(|id| marks.contains(&tool_mark(id))))
    }

    #[must_use]
    pub fn runs_on(&self, platform: &str) -> bool {
        self.platforms.is_empty() || self.platforms.iter().any(|supported| supported == platform)
    }

    #[must_use]
    pub fn labels(&self, command: &str) -> Vec<String> {
        self.aspects
            .get(command)
            .into_iter()
            .flatten()
            .map(|name| format!("{}%{name}", self.bzl))
            .collect()
    }
}

#[must_use]
pub fn license_mark(id: &str) -> String {
    format!("license:{id}")
}

#[must_use]
pub fn disabled_mark(id: &str) -> String {
    format!("disabled:{id}")
}

#[must_use]
pub fn tool_mark(id: &str) -> String {
    format!("tool:{id}")
}

#[derive(Debug, Clone, Default, Eq, PartialEq, Deserialize)]
#[serde(default)]
pub struct DocsFiles {
    pub bzl: String,
    pub file_extensions: Vec<String>,
    pub aspects: Vec<String>,
}

impl DocsFiles {
    #[must_use]
    pub fn labels(&self) -> Vec<String> {
        self.aspects
            .iter()
            .map(|name| format!("{}%{name}", self.bzl))
            .collect()
    }
}

#[derive(Debug, Clone, Default, Eq, PartialEq, Deserialize)]
#[serde(default)]
pub struct Hub {
    pub ecosystem: String,
    pub manifest: String,
    pub lock: Option<String>,
    pub extension: String,
    pub tag: Option<String>,
    pub hub: String,
    pub state: Option<String>,
    pub resolver: Option<String>,
    pub imports: String,
}

#[derive(Debug, Clone, Default, Eq, PartialEq, Deserialize)]
#[serde(default)]
pub struct License {
    pub id: String,
    pub platforms: Vec<String>,
}

#[derive(Debug, Clone, Default, Eq, PartialEq)]
pub struct LanguageLicenses {
    pub language: String,
    pub marks: Vec<String>,
    pub licenses: Vec<License>,
}

#[derive(Debug, Clone, Default, Eq, PartialEq)]
pub struct LanguageMarks {
    pub language: String,
    pub family: String,
    pub marks: Vec<String>,
}

#[derive(Debug, Clone, Default, Eq, PartialEq)]
pub struct FamilyMarks {
    pub family: String,
    pub marks: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Setup {
    cc_toolchains: bool,
    hubs: Vec<Hub>,
    licenses: Vec<License>,
    flags: Vec<String>,
}

const LANGUAGES: &str = include_str!("../languages.json");

#[derive(Deserialize)]
struct Languages {
    #[serde(default)]
    core: CoreTable,
    languages: Vec<Manifest>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct CoreTable {
    quality: Vec<ManifestQuality>,
    docs: Vec<DocsFiles>,
}

#[derive(Default)]
struct Core {
    quality: Vec<QualityFiles>,
    family_files: Vec<(String, String)>,
    scoped: Vec<QualityFiles>,
    families: Vec<FamilyMarks>,
    docs: Vec<DocsFiles>,
}

impl From<CoreTable> for Core {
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
            quality,
            family_files,
            scoped,
            families,
            docs: table.docs,
        }
    }
}

fn shipped_table() -> Option<Languages> {
    serde_json::from_str::<Languages>(LANGUAGES).ok()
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

#[must_use]
pub fn core_quality() -> &'static [QualityFiles] {
    &shipped_core().quality
}

#[must_use]
pub fn core_scoped_quality() -> &'static [QualityFiles] {
    &shipped_core().scoped
}

#[must_use]
pub fn core_families() -> &'static [FamilyMarks] {
    &shipped_core().families
}

#[must_use]
pub fn core_docs() -> &'static [DocsFiles] {
    &shipped_core().docs
}

#[derive(Deserialize)]
struct Manifest {
    #[serde(default)]
    name: String,
    #[serde(default)]
    platforms: Vec<String>,
    #[serde(default)]
    commands: BTreeMap<String, String>,
    quality: Option<ManifestQuality>,
    docs: Option<DocsFiles>,
    setup: Option<Setup>,
}

#[derive(Deserialize)]
struct ManifestQuality {
    #[serde(default)]
    family: Option<String>,
    #[serde(default)]
    aspect_file_extensions: Option<Vec<String>>,
    #[serde(flatten)]
    files: QualityFiles,
}

pub fn installed<'a>(labels: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let labels: BTreeSet<(&str, &str)> = labels
        .into_iter()
        .map(|label| label.split_once('%').unwrap_or((label, "")))
        .collect();
    let files: BTreeSet<&str> = labels.iter().map(|(file, _)| *file).collect();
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
        .filter(|(_, bzl)| files.contains(bzl.as_str()))
        .map(|(id, _)| id)
        .collect();
    for row in core_scoped_quality() {
        let [tool] = row.tools.as_slice() else {
            continue;
        };
        let runs = row
            .aspects
            .values()
            .flatten()
            .any(|name| labels.contains(&(row.bzl.as_str(), name.as_str())));
        if runs {
            ids.insert(tool.clone());
        }
    }
    ids.into_iter().collect()
}

pub const GENERATE: &str = "@rules_dx//dx:generate";
pub const GENERATE_CHECK: &str = "@rules_dx//dx:generate_check";
pub const COSIGN: &str = "@rules_dx//deploy/private/release:cosign";
pub const GITLEAKS: &str = "@rules_dx//core/quality/artifacts:gitleaks";
pub const TRIVY: &str = "@rules_dx//core/quality/artifacts:trivy";
pub const DX: &str = "@rules_dx//dx/launch:dx";
pub const ENV: &str = "@rules_dx//dx:env";
pub const CODEGEN: &str = "@rules_dx//dx:codegen";
pub const DOCS_SCOPE_TOOLS: &str = "@rules_dx//tools/docs/site:scope_tools";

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

#[must_use]
pub fn command(lang: &str, tool: &str) -> Option<&'static str> {
    commands()
        .get(lang)
        .and_then(|table| table.get(tool))
        .map(String::as_str)
}

#[must_use]
pub fn language_commands(lang: &str) -> Vec<&'static str> {
    commands()
        .get(lang)
        .into_iter()
        .flat_map(|table| table.values().map(String::as_str))
        .collect()
}

pub fn command_labels() -> impl Iterator<Item = &'static str> {
    COMMAND_TARGETS.iter().copied().chain(
        commands()
            .values()
            .flat_map(|table| table.values().map(String::as_str)),
    )
}

#[must_use]
pub fn repo_relative(label: &str) -> &str {
    label.strip_prefix("@rules_dx//").unwrap_or(label)
}

pub fn hubs() -> &'static [Hub] {
    static ALL: OnceLock<Vec<Hub>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut hubs: Vec<Hub> = shipped()
            .into_iter()
            .filter_map(|manifest| manifest.setup)
            .flat_map(|setup| setup.hubs)
            .collect();
        hubs.sort_by(|a, b| a.ecosystem.cmp(&b.ecosystem));
        hubs
    })
}

#[must_use]
pub fn language_names() -> Vec<String> {
    let mut names: Vec<String> = shipped()
        .into_iter()
        .map(|manifest| manifest.name)
        .collect();
    names.sort();
    names
}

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
        all.sort_by(|a, b| a.language.cmp(&b.language));
        all
    })
}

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
                    marks,
                    licenses,
                })
            })
            .collect();
        all.sort_by(|a, b| a.language.cmp(&b.language));
        all
    })
}

pub fn setup_flags<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<(String, Vec<String>)> {
    let names: BTreeSet<&str> = names.into_iter().collect();
    let mut found: Vec<(String, Vec<String>)> = shipped()
        .into_iter()
        .filter(|manifest| names.contains(manifest.name.as_str()))
        .filter_map(|manifest| Some((manifest.name, manifest.setup?.flags)))
        .filter(|(_, flags)| !flags.is_empty())
        .collect();
    found.sort();
    found
}

#[must_use]
pub fn cc_toolchains_off<'a>(names: impl IntoIterator<Item = &'a str>) -> bool {
    let names: BTreeSet<&str> = names.into_iter().collect();
    let languages: Vec<Manifest> = shipped()
        .into_iter()
        .filter(|manifest| names.contains(manifest.name.as_str()))
        .collect();
    !languages.is_empty()
        && !languages.iter().any(|manifest| {
            manifest
                .setup
                .as_ref()
                .is_some_and(|setup| setup.cc_toolchains)
        })
}

#[must_use]
pub fn resolvers(language: &str) -> Vec<String> {
    let mut labels: Vec<String> = shipped()
        .into_iter()
        .filter(|manifest| manifest.name == language)
        .filter_map(|manifest| manifest.setup)
        .flat_map(|setup| setup.hubs)
        .filter_map(|hub| hub.resolver)
        .collect();
    labels.sort();
    labels
}

#[must_use]
pub fn hub(ecosystem: &str) -> Option<&'static Hub> {
    hubs().iter().find(|hub| hub.ecosystem == ecosystem)
}

pub fn parse_quality(texts: &[&str]) -> Result<Vec<QualityFiles>, serde_json::Error> {
    Ok(merge_quality(parse_manifests(texts)?))
}

fn parse_manifests(texts: &[&str]) -> Result<Vec<Manifest>, serde_json::Error> {
    texts
        .iter()
        .map(|text| serde_json::from_str(text))
        .collect()
}

fn merge_quality(manifests: Vec<Manifest>) -> Vec<QualityFiles> {
    let mut merged: BTreeMap<String, QualityFiles> = Default::default();
    for manifest in manifests {
        if let Some(ManifestQuality {
            files: quality,
            family: _,
            aspect_file_extensions: _,
        }) = manifest.quality
        {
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
            let extensions: BTreeSet<String> = files.file_extensions.drain(..).collect();
            files.file_extensions = extensions.into_iter().collect();
            let names: BTreeSet<String> = files.file_names.drain(..).collect();
            files.file_names = names.into_iter().collect();
            let licenses: BTreeSet<String> = files.licenses.drain(..).collect();
            files.licenses = licenses.into_iter().collect();
            let platforms: BTreeSet<String> = files.platforms.drain(..).collect();
            files.platforms = platforms.into_iter().collect();
            files
        })
        .collect()
}

pub fn parse_docs(texts: &[&str]) -> Result<Vec<DocsFiles>, serde_json::Error> {
    Ok(merge_docs(parse_manifests(texts)?))
}

fn merge_docs(manifests: Vec<Manifest>) -> Vec<DocsFiles> {
    let mut merged: BTreeMap<String, DocsFiles> = Default::default();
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
            let extensions: BTreeSet<String> = files.file_extensions.drain(..).collect();
            files.file_extensions = extensions.into_iter().collect();
            let aspects: BTreeSet<String> = files.aspects.drain(..).collect();
            files.aspects = aspects.into_iter().collect();
            files
        })
        .collect()
}

pub fn docs_languages() -> &'static [DocsFiles] {
    static ALL: OnceLock<Vec<DocsFiles>> = OnceLock::new();
    ALL.get_or_init(|| merge_docs(shipped()))
}

pub fn quality_languages() -> &'static [QualityFiles] {
    static ALL: OnceLock<Vec<QualityFiles>> = OnceLock::new();
    ALL.get_or_init(|| merge_quality(shipped()))
}

#[cfg(test)]
mod tests;
