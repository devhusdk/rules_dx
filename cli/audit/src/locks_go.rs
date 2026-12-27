use crate::locks::sort_unique;
use crate::registry::all_sources;
use crate::vuln::{LockedPackage, PackageSource};
use dx_error::DxError;
use dx_gomod::{GoReplacementTarget, GoSetting};
use globset::GlobBuilder;

#[inline]
pub fn go_locked_packages(
    text: &str,
    settings: &[GoSetting],
) -> Result<Vec<LockedPackage>, DxError> {
    let file = dx_gomod::parse_mod(text).map_err(DxError::failure)?;
    if file.module.is_empty() {
        return Err(DxError::failure("invalid lock: missing module directive"));
    }
    let mut out = Vec::new();
    for requirement in &file.require {
        let replacement = file
            .replacement_for(&requirement.module, &requirement.version)
            .map(|found| &found.target);
        let (module, version) = match replacement {
            Some(GoReplacementTarget::FilePath(path)) => {
                out.push(LockedPackage {
                    source: PackageSource::Directory(path.clone()),
                    ..LockedPackage::new("go", &requirement.module, &requirement.version)
                });
                continue;
            }
            Some(GoReplacementTarget::Module { module, version }) => (module, version),
            None => (&requirement.module, &requirement.version),
        };
        out.extend(
            configured_go_sources(module, settings)
                .into_iter()
                .map(|source| LockedPackage {
                    source,
                    ..LockedPackage::new("go", module, version)
                }),
        );
    }
    sort_unique(&mut out);
    Ok(out)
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
