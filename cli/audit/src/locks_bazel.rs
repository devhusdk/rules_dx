use alloc::collections::{BTreeMap, BTreeSet};
use dx_error::{DxError, Location};
use dx_process::root_lock::ROOT_LOCK;

use dx_module_bazel::{Call, MODULE_BAZEL, ModuleFile, Value, compare_module_versions};

use crate::vuln::{LockedPackage, PackageSource};

pub const BAZEL_SET: &str = "bazel";

const HTTP_BZL_SUFFIX: &str = "repo:http.bzl";
const HTTP_RULES: &[&str] = &["http_archive", "http_file", "http_jar"];
const OVERRIDES: &[&str] = &[
    "archive_override",
    "git_override",
    "local_path_override",
    "single_version_override",
    "multiple_version_override",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BazelSource {
    ArchiveOverride,
    Extension,
    GitOverride,
    HttpArchive,
    LocalOverride,
    Registry,
    RepoRule,
}

impl BazelSource {
    #[must_use]
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Registry => "registry",
            Self::ArchiveOverride => "archive_override",
            Self::GitOverride => "git_override",
            Self::LocalOverride => "local_path_override",
            Self::HttpArchive => "http_archive",
            Self::RepoRule => "repo_rule",
            Self::Extension => "module_extension",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct BazelInput {
    pub digest: Option<String>,
    pub name: String,
    pub origin: String,
    pub patched: bool,
    pub source: BazelSource,
    pub strip_prefix: Option<String>,
    pub variant: Option<PlatformVariant>,
    pub version: String,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct PlatformVariant {
    pub extension: String,
    pub rule: String,
    pub name: String,
    pub release: Option<String>,
}

#[must_use]
#[inline]
pub fn merge_platform_variants(inputs: &[BazelInput]) -> Vec<BazelInput> {
    let mut counts: BTreeMap<&PlatformVariant, usize> = BTreeMap::new();
    for variant in inputs.iter().filter_map(|input| input.variant.as_ref()) {
        let count = counts.entry(variant).or_default();
        *count = count.saturating_add(1);
    }
    let mut merged: BTreeMap<&PlatformVariant, usize> = BTreeMap::new();
    let mut out: Vec<BazelInput> = Vec::new();
    for input in inputs {
        let Some(variant) = input
            .variant
            .as_ref()
            .filter(|variant| counts.get(variant) > Some(&1))
        else {
            out.push(input.clone());
            continue;
        };
        if let Some(seen) = merged.get(variant).and_then(|index| out.get_mut(*index)) {
            seen.patched |= input.patched;
            continue;
        }
        merged.extend([(variant, out.len())]);
        out.push(BazelInput {
            digest: None,
            name: variant.name.clone(),
            version: variant
                .release
                .clone()
                .unwrap_or_else(|| "unpinned".to_owned()),
            variant: None,
            ..input.clone()
        });
    }
    out
}

impl BazelInput {
    #[must_use]
    #[inline]
    pub fn locked(&self) -> LockedPackage {
        LockedPackage {
            location: Some(self.provenance()),
            source: match self.source {
                BazelSource::GitOverride => PackageSource::Git(self.origin.clone()),
                BazelSource::LocalOverride => PackageSource::Directory(self.origin.clone()),
                BazelSource::ArchiveOverride
                | BazelSource::Extension
                | BazelSource::HttpArchive
                | BazelSource::Registry
                | BazelSource::RepoRule => PackageSource::Registry,
            },
            ..LockedPackage::new(BAZEL_SET, self.name.clone(), self.version.clone())
        }
    }

    #[must_use]
    #[inline]
    pub fn provenance(&self) -> String {
        let mut text = format!("{} {}", self.source.as_str(), self.origin);
        if let Some(ref digest) = self.digest {
            text.push(' ');
            text.push_str(digest);
        }
        if self.patched {
            text.push_str(" patched");
        }
        text
    }
}

struct Selected {
    digest: String,
    name: String,
    registry: String,
    version: String,
}

#[derive(Debug)]
#[non_exhaustive]
pub struct BazelInventory {
    pub inputs: Vec<BazelInput>,
    pub unrecorded_extensions: Vec<String>,
}

struct Override {
    digest: Option<String>,
    origin: String,
    patched: bool,
    source: BazelSource,
    strip_prefix: Option<String>,
    version: Option<String>,
}

#[derive(Clone, Copy)]
struct Placed<'input> {
    call: &'input Call,
    file: &'input Location,
}

impl Placed<'_> {
    fn locate(self, error: DxError) -> DxError {
        error.with_location(Some(self.file.clone().with_line(Some(self.call.line))))
    }
}

fn in_lock(error: DxError) -> DxError {
    error.with_location(Some(Location::new(ROOT_LOCK)))
}

#[inline]
pub fn parse_bazel_inputs(
    module_text: &str,
    lock_text: &str,
    read_include: &dyn Fn(&str) -> Result<String, DxError>,
) -> Result<BazelInventory, DxError> {
    let files = dx_module_bazel::load_with_includes_labeled(module_text, read_include)
        .map_err(|error| error.into_error(|problem| problem))?;
    let mut modules: Vec<ModuleFile> = Vec::new();
    let mut places: Vec<Location> = Vec::new();
    for (label, module) in files {
        places.push(match label {
            Some(label) => {
                Location::new(dx_module_bazel::label_path(&label).map_err(DxError::failure)?)
            }
            None => Location::new(MODULE_BAZEL),
        });
        modules.push(module);
    }
    let calls: Vec<Placed<'_>> = places
        .iter()
        .zip(&modules)
        .flat_map(|(file, module)| module.calls().iter().map(move |call| Placed { call, file }))
        .collect();
    let lock: serde_json::Value = serde_json::from_str(lock_text).map_err(|error| {
        DxError::failure(format!("invalid MODULE.bazel.lock: {error}"))
            .with_location(Some(Location::new(ROOT_LOCK).with_line(Some(error.line()))))
    })?;
    let selected = selected_modules(&lock).map_err(in_lock)?;
    let overrides = module_overrides(&calls)?;
    let deps = declared_deps(&calls)?;
    let mut out: Vec<BazelInput> = Vec::new();
    for pick in &selected {
        if let Some(over) = overrides.get(&pick.name)
            && over.source != BazelSource::Registry
        {
            return Err(in_lock(DxError::failure(format!(
                "MODULE.bazel.lock selects {}@{} from a registry but MODULE.bazel overrides it with {}; refresh the lock with `bazel mod deps`",
                pick.name,
                pick.version,
                over.source.as_str()
            ))));
        }
        out.push(BazelInput {
            digest: Some(format!("source.json sha256:{}", pick.digest)),
            name: pick.name.clone(),
            origin: pick.registry.clone(),
            patched: overrides.get(&pick.name).is_some_and(|over| over.patched),
            source: BazelSource::Registry,
            strip_prefix: None,
            variant: None,
            version: pick.version.clone(),
        });
    }
    for (name, over) in &overrides {
        if over.source == BazelSource::Registry {
            continue;
        }
        let version = match (deps.get(name), over.version.as_deref()) {
            (_, Some(pinned)) => pinned.to_owned(),
            (Some(dep), None) if !dep.is_empty() => dep.clone(),
            _ => over.digest.clone().unwrap_or_else(|| over.origin.clone()),
        };
        out.push(BazelInput {
            digest: over.digest.clone(),
            name: name.clone(),
            origin: over.origin.clone(),
            patched: over.patched,
            source: over.source,
            strip_prefix: over.strip_prefix.clone(),
            variant: None,
            version,
        });
    }
    for (name, dep_version) in &deps {
        if overrides
            .get(name)
            .is_some_and(|over| over.source != BazelSource::Registry)
        {
            continue;
        }
        let picks: Vec<&Selected> = selected.iter().filter(|pick| &pick.name == name).collect();
        let Some(best) = picks
            .iter()
            .max_by(|left, right| compare_module_versions(&left.version, &right.version))
        else {
            return Err(in_lock(DxError::failure(format!(
                "bazel_dep {name} is not selected in MODULE.bazel.lock; refresh the lock with `bazel mod deps`"
            ))));
        };
        let floor = overrides
            .get(name)
            .and_then(|over| over.version.as_deref())
            .unwrap_or(dep_version);
        if !floor.is_empty() && compare_module_versions(&best.version, floor).is_lt() {
            return Err(in_lock(DxError::failure(format!(
                "bazel_dep {name} declares {floor} but MODULE.bazel.lock selects {}; refresh the lock with `bazel mod deps`",
                best.version
            ))));
        }
    }
    for (file, module) in places.iter().zip(&modules) {
        out.extend(download_inputs(file, module)?);
    }
    out.extend(extension_inputs(&lock).map_err(in_lock)?);
    out.sort_by(|left, right| (&left.name, &left.version).cmp(&(&right.name, &right.version)));
    for pair in out.windows(2) {
        if let [first, second] = pair
            && first.name == second.name
            && first.version == second.version
        {
            return Err(in_lock(DxError::failure(format!(
                "{}@{} is declared twice across MODULE.bazel and MODULE.bazel.lock",
                first.name, first.version
            ))));
        }
    }
    let unrecorded_extensions = unrecorded_extensions(&modules, &lock);
    Ok(BazelInventory {
        inputs: out,
        unrecorded_extensions,
    })
}

fn unrecorded_extensions(modules: &[ModuleFile], lock: &serde_json::Value) -> Vec<String> {
    let keys: Vec<&str> = lock
        .get("moduleExtensions")
        .and_then(serde_json::Value::as_object)
        .map(|map| map.keys().map(String::as_str).collect())
        .unwrap_or_default();
    let mut out: Vec<String> = Vec::new();
    for module in modules {
        for (label, name) in module.extensions() {
            let module_of = |repo: &str| -> String {
                modules
                    .iter()
                    .find_map(|file| {
                        file.calls_named("bazel_dep")
                            .find(|call| {
                                call.str("repo_name").or_else(|| call.str("name")) == Some(repo)
                            })
                            .and_then(|call| call.str("name"))
                    })
                    .unwrap_or(repo)
                    .to_owned()
            };
            let Some((repo, path)) = label.split_once("//") else {
                continue;
            };
            let repo_trimmed = repo.trim_start_matches('@');
            let want = (!repo_trimmed.is_empty()).then(|| module_of(repo_trimmed));
            let tail = format!("//{path}%{name}");
            let recorded = keys.iter().any(|key| {
                let key_stripped = key.strip_prefix("@@").unwrap_or(key);
                let Some((key_repo, key_path)) = key_stripped.split_once("//") else {
                    return false;
                };
                let key_tail = format!("//{key_path}");
                if key_tail != tail && !key_tail.starts_with(&format!("{tail}%")) {
                    return false;
                }
                match want {
                    None => key_repo.is_empty(),
                    Some(ref wanted) => {
                        key_repo == wanted
                            || key_repo
                                .strip_prefix(wanted.as_str())
                                .is_some_and(|rest| rest.starts_with('+'))
                    }
                }
            });
            let shown = format!("{label}%{name}");
            if !recorded && !out.contains(&shown) {
                out.push(shown);
            }
        }
    }
    out.sort();
    out
}

fn selected_modules(root: &serde_json::Value) -> Result<Vec<Selected>, DxError> {
    if root
        .get("lockFileVersion")
        .and_then(serde_json::Value::as_u64)
        .is_none()
    {
        return Err(DxError::failure(
            "invalid MODULE.bazel.lock: missing lockFileVersion",
        ));
    }
    let Some(hashes) = root
        .get("registryFileHashes")
        .and_then(serde_json::Value::as_object)
    else {
        return Err(DxError::failure(
            "invalid MODULE.bazel.lock: missing registryFileHashes",
        ));
    };
    let mut out = Vec::new();
    for (url, hash) in hashes {
        if !url.ends_with("/source.json") {
            continue;
        }
        let Some((registry, rest)) = url.split_once("/modules/") else {
            return Err(DxError::failure(format!(
                "invalid MODULE.bazel.lock: {url} is not a registry module source"
            )));
        };
        let parts: Vec<&str> = rest.split('/').collect();
        let &[name, version, "source.json"] = parts.as_slice() else {
            return Err(DxError::failure(format!(
                "invalid MODULE.bazel.lock: {url} is not <registry>/modules/<name>/<version>/source.json"
            )));
        };
        if name.is_empty() || version.is_empty() {
            return Err(DxError::failure(format!(
                "invalid MODULE.bazel.lock: {url} has an empty module name or version"
            )));
        }
        let digest = hash
            .as_str()
            .filter(|text| dx_digest::is_sha256_hex(text))
            .ok_or_else(|| {
                DxError::failure(format!(
                    "invalid MODULE.bazel.lock: {url} has no sha256 digest"
                ))
            })?;
        out.push(Selected {
            digest: digest.to_owned(),
            name: name.to_owned(),
            registry: registry.to_owned(),
            version: version.to_owned(),
        });
    }
    out.sort_by(|left, right| (&left.name, &left.version).cmp(&(&right.name, &right.version)));
    Ok(out)
}

fn literal<'a>(call: &'a Call, key: &str) -> Result<Option<&'a str>, DxError> {
    match call.arg(key) {
        None => Ok(None),
        Some(Value::Str(text)) => Ok(Some(text.value.as_str())),
        Some(_) => Err(DxError::failure(format!(
            "{} at MODULE.bazel line {} has a computed {key}; write it as a string literal",
            call.name, call.line
        ))),
    }
}

fn required<'a>(call: &'a Call, key: &str) -> Result<&'a str, DxError> {
    literal(call, key)?
        .filter(|text| !text.is_empty())
        .ok_or_else(|| {
            DxError::failure(format!(
                "{} at MODULE.bazel line {} has no {key}",
                call.name, call.line
            ))
        })
}

fn module_overrides(calls: &[Placed<'_>]) -> Result<BTreeMap<String, Override>, DxError> {
    let mut out: BTreeMap<String, Override> = BTreeMap::new();
    for placed in calls.iter().copied() {
        if !OVERRIDES.contains(&placed.call.name.as_str()) {
            continue;
        }
        let (name, over) = module_override(placed.call).map_err(|error| placed.locate(error))?;
        if out.insert(name.clone(), over).is_some() {
            return Err(placed.locate(DxError::failure(format!(
                "MODULE.bazel overrides module {name} more than once"
            ))));
        }
    }
    Ok(out)
}

fn module_override(call: &Call) -> Result<(String, Override), DxError> {
    let name = required(call, "module_name")?.to_owned();
    let patched = !call.str_list("patches").is_empty();
    let over = match call.name.as_str() {
        "archive_override" => {
            let origin = first_url(call)?;
            Override {
                digest: Some(digest_of(call)?),
                origin,
                patched,
                source: BazelSource::ArchiveOverride,
                strip_prefix: call.str("strip_prefix").map(str::to_owned),
                version: None,
            }
        }
        "git_override" => {
            let commit = literal(call, "commit")?.unwrap_or_default();
            if commit.is_empty() {
                return Err(DxError::failure(format!(
                    "git_override for {name} at MODULE.bazel line {} is not pinned to a commit",
                    call.line
                )));
            }
            Override {
                digest: Some(format!("commit:{commit}")),
                origin: required(call, "remote")?.to_owned(),
                patched,
                source: BazelSource::GitOverride,
                strip_prefix: call.str("strip_prefix").map(str::to_owned),
                version: Some(commit.to_owned()),
            }
        }
        "local_path_override" => Override {
            digest: None,
            origin: required(call, "path")?.to_owned(),
            patched: false,
            source: BazelSource::LocalOverride,
            strip_prefix: None,
            version: None,
        },
        name_kind => Override {
            digest: None,
            origin: String::new(),
            patched,
            source: BazelSource::Registry,
            strip_prefix: None,
            version: if name_kind == "single_version_override" {
                literal(call, "version")?
                    .filter(|text| !text.is_empty())
                    .map(str::to_owned)
            } else {
                None
            },
        },
    };
    Ok((name, over))
}

fn declared_deps(calls: &[Placed<'_>]) -> Result<BTreeMap<String, String>, DxError> {
    let mut out = BTreeMap::new();
    for placed in calls
        .iter()
        .copied()
        .filter(|placed| placed.call.name == "bazel_dep")
    {
        let (name, version) = declared_dep(placed.call).map_err(|error| placed.locate(error))?;
        if out.insert(name.clone(), version).is_some() {
            return Err(placed.locate(DxError::failure(format!(
                "MODULE.bazel declares bazel_dep {name} twice"
            ))));
        }
    }
    Ok(out)
}

fn declared_dep(call: &Call) -> Result<(String, String), DxError> {
    let name = required(call, "name")?.to_owned();
    let version = literal(call, "version")?.unwrap_or_default().to_owned();
    Ok((name, version))
}

fn first_url(call: &Call) -> Result<String, DxError> {
    urls_of(call)?.into_iter().next().ok_or_else(|| {
        DxError::failure(format!(
            "{} at MODULE.bazel line {} has no urls",
            call.name, call.line
        ))
    })
}

fn urls_of(call: &Call) -> Result<Vec<String>, DxError> {
    let mut urls: Vec<String> = Vec::new();
    match call.arg("urls") {
        Some(Value::List(items)) => {
            for item in items {
                let computed = || {
                    DxError::failure(format!(
                        "{} at MODULE.bazel line {} has a computed url",
                        call.name, call.line
                    ))
                };
                match *item {
                    Value::Str(ref text) => urls.push(text.value.clone()),
                    Value::List(_)
                    | Value::Dict(_)
                    | Value::Ident(_)
                    | Value::Int(_)
                    | Value::Computed { .. } => {
                        return Err(computed());
                    }
                }
            }
        }
        Some(Value::Str(text)) => urls.push(text.value.clone()),
        Some(_) => {
            return Err(DxError::failure(format!(
                "{} at MODULE.bazel line {} has computed urls",
                call.name, call.line
            )));
        }
        None => {
            if let Some(url) = literal(call, "url")? {
                urls.push(url.to_owned());
            }
        }
    }
    if urls.is_empty() {
        return Err(DxError::failure(format!(
            "{} at MODULE.bazel line {} has no urls",
            call.name, call.line
        )));
    }
    Ok(urls)
}

fn digest_of(call: &Call) -> Result<String, DxError> {
    let label = format!("{} at MODULE.bazel line {}", call.name, call.line);
    checked_digest(
        literal(call, "sha256")?,
        literal(call, "integrity")?,
        &label,
    )?
    .ok_or_else(|| DxError::failure(format!("{label} has no sha256 or integrity")))
}

fn checked_digest(
    sha256: Option<&str>,
    integrity: Option<&str>,
    label: &str,
) -> Result<Option<String>, DxError> {
    if let Some(value) = integrity.filter(|text| !text.is_empty()) {
        let valid = ["sha256-", "sha384-", "sha512-"]
            .iter()
            .any(|prefix| value.starts_with(prefix) && value.len() > prefix.len());
        if !valid {
            return Err(DxError::failure(format!(
                "{label} has an integrity that is not sha256-, sha384-, or sha512-"
            )));
        }
        return Ok(Some(value.to_owned()));
    }
    if let Some(sha) = sha256.filter(|text| !text.is_empty()) {
        if !dx_digest::is_sha256_hex(sha) {
            return Err(DxError::failure(format!(
                "{label} has a sha256 that is not 64 lowercase hex digits"
            )));
        }
        return Ok(Some(format!("sha256:{sha}")));
    }
    Ok(None)
}

fn download_inputs(file: &Location, module: &ModuleFile) -> Result<Vec<BazelInput>, DxError> {
    let mut http: BTreeSet<&str> = BTreeSet::new();
    let mut custom: BTreeMap<&str, (&str, &str)> = BTreeMap::new();
    for call in module.calls_named("use_repo_rule") {
        let (Some(Value::Str(bzl)), Some(Value::Str(rule))) = (
            call.positional
                .first()
                .or_else(|| call.arg("repo_rule_bzl_file")),
            call.positional
                .get(1)
                .or_else(|| call.arg("repo_rule_name")),
        ) else {
            return Err(Placed { call, file }.locate(DxError::failure(format!(
                "use_repo_rule at MODULE.bazel line {} has a computed file or rule name",
                call.line
            ))));
        };
        let Some(binding) = call.binding.as_deref() else {
            continue;
        };
        let (file_checked, rule_checked) = (bzl.value.as_str(), rule.value.as_str());
        if file_checked.starts_with("@bazel_tools//")
            && file_checked.ends_with(HTTP_BZL_SUFFIX)
            && HTTP_RULES.contains(&rule_checked)
        {
            http.extend([binding]);
        } else {
            custom.extend([(binding, (file_checked, rule_checked))]);
        }
    }
    let mut out = Vec::new();
    for call in module.calls() {
        let input = if http.contains(call.name.as_str()) {
            http_archive_input(call)
        } else if let Some(&(bzl, rule)) = custom.get(call.name.as_str()) {
            repo_rule_input(call, bzl, rule)
        } else {
            continue;
        };
        out.push(input.map_err(|error| Placed { call, file }.locate(error))?);
    }
    Ok(out)
}

fn http_archive_input(call: &Call) -> Result<BazelInput, DxError> {
    let name = required(call, "name")?.to_owned();
    let origin = first_url(call)?;
    let digest = digest_of(call)?;
    Ok(BazelInput {
        digest: Some(digest.clone()),
        name,
        origin,
        patched: !call.str_list("patches").is_empty(),
        source: BazelSource::HttpArchive,
        strip_prefix: call.str("strip_prefix").map(str::to_owned),
        variant: None,
        version: digest,
    })
}

fn repo_rule_input(call: &Call, file: &str, rule: &str) -> Result<BazelInput, DxError> {
    let name = required(call, "name")?.to_owned();
    let commit = call.str("commit").filter(|text| !text.is_empty());
    let sha = call.str("sha256").filter(|text| !text.is_empty());
    let digest = match (commit, sha) {
        (Some(pinned), _) => Some(format!("commit:{pinned}")),
        (None, Some(checksum)) => Some(format!("sha256:{checksum}")),
        (None, None) => None,
    };
    let version = digest
        .clone()
        .or_else(|| call.str("tag").map(str::to_owned))
        .unwrap_or_else(|| "unpinned".to_owned());
    let origin = call
        .str("remote")
        .or_else(|| call.str("url"))
        .or_else(|| call.str_list("urls").first().copied())
        .map_or_else(|| format!("{file} {rule}"), str::to_owned);
    Ok(BazelInput {
        digest,
        name,
        origin,
        patched: !call.str_list("patches").is_empty(),
        source: BazelSource::RepoRule,
        strip_prefix: call.str("strip_prefix").map(str::to_owned),
        variant: None,
        version,
    })
}

fn extension_inputs(root: &serde_json::Value) -> Result<Vec<BazelInput>, DxError> {
    let Some(extensions) = root.get("moduleExtensions") else {
        return Ok(Vec::new());
    };
    let extensions_checked = lock_object(extensions, "moduleExtensions")?;
    let mut found: BTreeMap<(String, String), (String, BazelInput)> = BTreeMap::new();
    for (extension, platforms) in extensions_checked {
        for (platform, entry) in lock_object(platforms, extension)? {
            let place = format!("{extension} {platform}");
            let Some(specs) = lock_object(entry, &place)?.get("generatedRepoSpecs") else {
                continue;
            };
            for (repo, spec) in lock_object(specs, &format!("{place} generatedRepoSpecs"))? {
                let Some(input) = extension_input(extension, repo, spec)? else {
                    continue;
                };
                let key = (input.name.clone(), input.version.clone());
                match found.get(&key) {
                    Some((_, seen)) if seen.origin == input.origin => {}
                    Some((other, seen)) => {
                        return Err(DxError::failure(format!(
                            "invalid MODULE.bazel.lock: extensions {other} and {extension} both generate repo {repo} at {} from {} and {}",
                            input.version, seen.origin, input.origin
                        )));
                    }
                    None => {
                        found.extend([(key, (extension.clone(), input))]);
                    }
                }
            }
        }
    }
    Ok(found.into_values().map(|(_, input)| input).collect())
}

fn extension_input(
    extension: &str,
    repo: &str,
    spec: &serde_json::Value,
) -> Result<Option<BazelInput>, DxError> {
    let label = format!("{extension} {repo}");
    let fields = lock_object(spec, &label)?;
    let has_rule = lock_str(fields, "repoRuleId", &label)?.is_some()
        || (lock_str(fields, "bzlFile", &label)?.is_some()
            && lock_str(fields, "ruleClassName", &label)?.is_some());
    if !has_rule {
        return Err(DxError::failure(format!(
            "invalid MODULE.bazel.lock: {label} has no repo rule"
        )));
    }
    let empty = serde_json::Map::new();
    let attributes = match fields.get("attributes") {
        Some(value) => lock_object(value, &format!("{label} attributes"))?,
        None => &empty,
    };
    let origin = match attributes.get("urls") {
        Some(serde_json::Value::Array(items)) => {
            let mut first = None;
            for item in items {
                let Some(text) = item.as_str() else {
                    return Err(DxError::failure(format!(
                        "invalid MODULE.bazel.lock: {label} has a url that is not a string"
                    )));
                };
                if first.is_none() && !text.is_empty() {
                    first = Some(text);
                }
            }
            first
        }
        None | Some(_) => lock_str(attributes, "urls", &label)?,
    };
    let origin_or_url = match origin {
        Some(text) => Some(text),
        None => lock_str(attributes, "url", &label)?,
    };
    let origin_or_remote = match origin_or_url {
        Some(text) => Some(text),
        None => lock_str(attributes, "remote", &label)?,
    };
    let Some(origin_checked) = origin_or_remote else {
        return Ok(None);
    };
    let digest = match checked_digest(
        lock_str(attributes, "sha256", &label)?,
        lock_str(attributes, "integrity", &label)?,
        &format!("invalid MODULE.bazel.lock: {label}"),
    )? {
        Some(digest) => Some(digest),
        None => lock_str(attributes, "commit", &label)?.map(|commit| format!("commit:{commit}")),
    };
    let patched = ["patches", "remote_patches"].iter().any(|key| {
        attributes.get(*key).is_some_and(|value| {
            value.as_array().is_some_and(|items| !items.is_empty())
                || value.as_object().is_some_and(|items| !items.is_empty())
        })
    });
    let version = digest.clone().unwrap_or_else(|| "unpinned".to_owned());
    let rule = lock_str(fields, "repoRuleId", &label)?
        .or(lock_str(fields, "ruleClassName", &label)?)
        .unwrap_or_default();
    let release = match lock_str(attributes, "python_version", &label)? {
        Some(release) => Some(release),
        None => lock_str(attributes, "version", &label)?,
    };
    let variant = lock_str(attributes, "platform", &label)?.and_then(|platform| {
        let (name, _suffix) = repo.split_once(&format!("_{platform}"))?;
        Some(PlatformVariant {
            extension: extension.to_owned(),
            rule: rule.to_owned(),
            name: name.to_owned(),
            release: release.map(str::to_owned),
        })
    });
    Ok(Some(BazelInput {
        digest,
        name: repo.to_owned(),
        origin: origin_checked.to_owned(),
        patched,
        source: BazelSource::Extension,
        strip_prefix: lock_str(attributes, "strip_prefix", &label)?.map(str::to_owned),
        variant,
        version,
    }))
}

fn lock_object<'a>(
    value: &'a serde_json::Value,
    place: &str,
) -> Result<&'a serde_json::Map<String, serde_json::Value>, DxError> {
    value.as_object().ok_or_else(|| {
        DxError::failure(format!(
            "invalid MODULE.bazel.lock: {place} is not an object"
        ))
    })
}

fn lock_str<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    key: &str,
    label: &str,
) -> Result<Option<&'a str>, DxError> {
    match object.get(key) {
        None | Some(&serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(text)) => {
            Ok(Some(text.as_str()).filter(|value| !value.is_empty()))
        }
        Some(_) => Err(DxError::failure(format!(
            "invalid MODULE.bazel.lock: {label} has a {key} that is not a string"
        ))),
    }
}

#[cfg(test)]
#[path = "locks_bazel_tests.rs"]
mod locks_bazel_tests;
