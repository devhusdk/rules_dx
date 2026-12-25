use crate::locks::sort_unique;
use crate::registry::{all_sources, registry_source};
use crate::vuln::{LockedPackage, PackageSource};
use dx_error::DxError;
use dx_gomod::{GoReplacementTarget, GoSetting, PRIVATE_MODULE_SETTINGS};
use globset::GlobBuilder;

const PROXY: &str = "GOPROXY";
const PUBLIC_PROXIES: [&str; 3] = [
    "https://goproxy.cn",
    "https://goproxy.io",
    "https://proxy.golang.org",
];
const PUBLIC_SUM_DATABASES: [&str; 2] = ["sum.golang.google.cn", "sum.golang.org"];
const SUM_DATABASE: &str = "GOSUMDB";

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
            sources(module, settings)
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

fn sources(module: &str, settings: &[GoSetting]) -> Vec<PackageSource> {
    let is_private = settings.iter().any(|setting| {
        PRIVATE_MODULE_SETTINGS.contains(&setting.name.as_str())
            && setting
                .value
                .as_deref()
                .is_some_and(|patterns| is_covered(patterns, module))
    });
    if is_private {
        return vec![PackageSource::Git(format!("https://{module}"))];
    }
    if settings.iter().any(hides_registry) {
        return vec![PackageSource::UnnamedRegistry];
    }
    let proxies: Vec<&str> = settings
        .iter()
        .filter(|setting| setting.name == PROXY)
        .filter_map(|setting| setting.value.as_deref())
        .flat_map(|value| value.split([',', '|']))
        .map(str::trim)
        .filter(|proxy| !proxy.is_empty())
        .collect();
    if proxies.is_empty() {
        return vec![PackageSource::Registry];
    }
    all_sources(
        proxies
            .into_iter()
            .filter(|proxy| !matches!(*proxy, "direct" | "off"))
            .map(|url| registry_source(url, &PUBLIC_PROXIES)),
    )
}

fn hides_registry(setting: &GoSetting) -> bool {
    let name = setting.name.as_str();
    match setting.value.as_deref() {
        None => PRIVATE_MODULE_SETTINGS.contains(&name) || matches!(name, PROXY | SUM_DATABASE),
        Some(value) if name == SUM_DATABASE => value
            .split([' ', '+'])
            .next()
            .is_some_and(|host| !host.is_empty() && !PUBLIC_SUM_DATABASES.contains(&host)),
        Some(_) => false,
    }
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
