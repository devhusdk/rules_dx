use crate::locks::sort_unique;
use crate::registry::all_sources;
use crate::vuln::{LockedPackage, PackageSource};
use alloc::collections::BTreeMap;
use dx_error::DxError;
use dx_gomod::{GoModFile, GoReplacementTarget, GoRequirement, GoSetting};
use globset::GlobBuilder;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GoBuild {
    Directory(String),
    Module { module: String, version: String },
    Url(String),
}

pub type GoBuilds = BTreeMap<String, GoBuild>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GoRequirements {
    pub module: String,
    pub required: Vec<String>,
}

fn parse_go_mod(text: &str) -> Result<GoModFile, DxError> {
    let file = dx_gomod::parse_mod(text).map_err(DxError::failure)?;
    if file.module.is_empty() {
        return Err(DxError::failure("invalid lock: missing module directive"));
    }
    Ok(file)
}

#[inline]
pub fn go_requirements(text: &str) -> Result<GoRequirements, DxError> {
    let file = parse_go_mod(text)?;
    Ok(GoRequirements {
        module: file.module,
        required: file.require.into_iter().map(|entry| entry.module).collect(),
    })
}

#[inline]
pub fn go_locked_packages(
    text: &str,
    settings: &[GoSetting],
) -> Result<Vec<LockedPackage>, DxError> {
    go_packages(text, settings, |_module, locked| Some(locked))
}

#[inline]
pub fn go_built_packages(
    text: &str,
    settings: &[GoSetting],
    builds: &GoBuilds,
) -> Result<Vec<LockedPackage>, DxError> {
    go_packages(text, settings, |module, locked| match locked {
        GoBuild::Directory(_) => Some(locked),
        GoBuild::Module { .. } | GoBuild::Url(_) => builds.get(module).cloned(),
    })
}

fn go_packages(
    text: &str,
    settings: &[GoSetting],
    build: impl Fn(&str, GoBuild) -> Option<GoBuild>,
) -> Result<Vec<LockedPackage>, DxError> {
    let file = parse_go_mod(text)?;
    let mut out = Vec::new();
    for requirement in &file.require {
        let required = |source| LockedPackage {
            source,
            ..LockedPackage::new("go", &requirement.module, &requirement.version)
        };
        match build(&requirement.module, locked_build(&file, requirement)) {
            Some(GoBuild::Directory(path)) => out.push(required(PackageSource::Directory(path))),
            Some(GoBuild::Url(url)) => out.push(required(PackageSource::Url(url))),
            Some(GoBuild::Module { module, version }) => out.extend(
                configured_go_sources(&module, settings)
                    .into_iter()
                    .map(|source| LockedPackage {
                        source,
                        ..LockedPackage::new("go", &module, &version)
                    }),
            ),
            None => {}
        }
    }
    sort_unique(&mut out);
    Ok(out)
}

fn locked_build(file: &GoModFile, requirement: &GoRequirement) -> GoBuild {
    match file
        .replacement_for(&requirement.module, &requirement.version)
        .map(|found| &found.target)
    {
        Some(GoReplacementTarget::FilePath(path)) => GoBuild::Directory(path.clone()),
        Some(GoReplacementTarget::Module { module, version }) => GoBuild::Module {
            module: module.clone(),
            version: version.clone(),
        },
        None => GoBuild::Module {
            module: requirement.module.clone(),
            version: requirement.version.clone(),
        },
    }
}

#[inline]
#[must_use]
pub fn configured_go_sources(module: &str, settings: &[GoSetting]) -> Vec<PackageSource> {
    let is_private = settings.iter().any(|setting| {
        setting.lists_private_modules()
            && setting
                .value
                .as_deref()
                .is_some_and(|patterns| is_covered(patterns, module))
    });
    if is_private {
        return vec![PackageSource::Git(format!("https://{module}"))];
    }
    if settings.iter().any(GoSetting::hides_registry) {
        return vec![PackageSource::UnnamedRegistry];
    }
    let proxies: Vec<&str> = settings.iter().flat_map(GoSetting::proxies).collect();
    if proxies.is_empty() {
        return vec![PackageSource::Registry];
    }
    all_sources(
        proxies
            .into_iter()
            .filter(|proxy| dx_gomod::is_server(proxy))
            .map(|proxy| {
                if dx_gomod::is_public_proxy(proxy) {
                    PackageSource::Registry
                } else {
                    PackageSource::PrivateRegistry(proxy.to_owned())
                }
            }),
    )
}

fn is_covered(patterns: &str, module: &str) -> bool {
    patterns
        .split(',')
        .map(|pattern| pattern.trim().trim_end_matches('/'))
        .filter(|pattern| !pattern.is_empty())
        .any(|pattern| {
            let depth = pattern.split('/').count();
            let parts: Vec<&str> = module.split('/').take(depth).collect();
            parts.len() == depth
                && GlobBuilder::new(pattern)
                    .literal_separator(true)
                    .backslash_escape(true)
                    .build()
                    .map_or(true, |glob| {
                        glob.compile_matcher().is_match(parts.join("/"))
                    })
        })
}
