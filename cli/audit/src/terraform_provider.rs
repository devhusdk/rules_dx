use crate::vuln::Advisory;

pub(crate) const SET: &str = "terraform";

const PUBLIC_HOSTS: [&str; 2] = ["registry.terraform.io", "registry.opentofu.org"];

struct ProviderModule {
    major: Option<u64>,
    package: String,
}

pub(crate) fn private_host(name: &str) -> Option<&str> {
    let (host, rest) = name.split_once('/')?;
    (rest.contains('/') && !is_public(host)).then_some(host)
}

pub(crate) fn address(name: &str) -> String {
    let lower = name.trim().to_ascii_lowercase();
    match lower.split_once('/') {
        Some((host, rest)) if is_public(host) => rest.to_owned(),
        _ => lower,
    }
}

pub(crate) fn provider_advisories(module: &[Advisory]) -> Vec<Advisory> {
    module
        .iter()
        .filter_map(|advisory| {
            let provider = provider_module(&advisory.package)?;
            Some(Advisory {
                package: provider.package,
                set: SET.to_owned(),
                versions: within_major(&advisory.versions, provider.major),
                ..advisory.clone()
            })
        })
        .collect()
}

fn is_public(host: &str) -> bool {
    PUBLIC_HOSTS
        .iter()
        .any(|public| host.eq_ignore_ascii_case(public))
}

fn provider_module(path: &str) -> Option<ProviderModule> {
    let lower = path.to_ascii_lowercase();
    let mut parts = lower.strip_prefix("github.com/")?.split('/');
    let namespace = parts.next()?;
    let provider = parts.next()?.strip_prefix("terraform-provider-")?;
    let major = match parts.next() {
        Some(suffix) => Some(suffix.strip_prefix('v')?.parse().ok()?),
        None => None,
    };
    parts.next().is_none().then(|| ProviderModule {
        major,
        package: format!("{namespace}/{provider}"),
    })
}

fn within_major(scope: &str, major: Option<u64>) -> String {
    let mut bounds: Vec<String> = scope
        .split(',')
        .map(|bound| bound.trim().to_owned())
        .filter(|bound| bound != "*")
        .collect();
    if bounds.iter().any(|bound| bound.starts_with('=')) {
        return scope.to_owned();
    }
    if let Some(major) = major {
        bounds.push(format!(">={major}.0.0-0"));
        bounds.push(format!("<{}.0.0-0", major.saturating_add(1)));
    } else if !bounds.iter().any(|bound| bound.starts_with('<')) {
        bounds.push("<2.0.0-0".to_owned());
    }
    bounds.join(", ")
}
