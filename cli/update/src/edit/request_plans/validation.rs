use crate::edit::request::EditError;
use crate::pins;
use dx_adopt::lock_hubs::manifest_of;
use dx_ecosystems::UpdateSet;
use dx_module_bazel::identity;

const BAZEL_CHARSET: &str = "bazel modules use [A-Za-z0-9_.-] only (or .bazelversion)";

const GITHUB_ACTIONS_CHARSET: &str = "github-actions owner/repo use [A-Za-z0-9_.-] only";

pub(crate) fn is_target_shape(text: &str) -> Result<bool, EditError> {
    if text.starts_with("//") || text.starts_with('@') {
        return Ok(true);
    }
    if text.contains('/') && !text.contains(':') {
        return Ok(true);
    }
    if text.contains('/')
        && UpdateSet::parse(text.split_once(':').map_or("", |(head, _)| head)).is_none()
    {
        return Ok(true);
    }
    Ok(text == "..."
        || text == "MODULE.bazel"
        || text == ".bazelversion"
        || text == manifest_of("npm")?
        || text == manifest_of("cargo")?)
}

pub(crate) fn validate_package(set: UpdateSet, package: &str) -> Result<(), EditError> {
    let invalid = |reason: &'static str| EditError::InvalidPackage {
        set: set.name(),
        package: package.to_owned(),
        reason,
    };
    let reason = match set {
        UpdateSet::Bazel => {
            if package == ".bazelversion" {
                Ok(())
            } else {
                identity::validate_dotted(package, BAZEL_CHARSET)
            }
        }
        UpdateSet::Cargo => identity::validate_cargo(package),
        UpdateSet::Npm => identity::validate_npm(package),
        UpdateSet::Go => identity::validate_go(package),
        UpdateSet::Maven => identity::validate_maven(package),
        UpdateSet::NuGet => identity::validate_nuget(package),
        UpdateSet::Composer => composer_reason(package),
        UpdateSet::Ruby => all_chars(
            package,
            |ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'),
            "gem names use letters, digits, '-', '_' and '.'",
        ),
        UpdateSet::Cpan => cpan_reason(package),
        UpdateSet::Cabal => all_chars(
            package,
            |ch: char| ch.is_ascii_alphanumeric() || ch == '-',
            "cabal package names use letters, digits and '-'",
        ),
        UpdateSet::SwiftPm => swiftpm_reason(package),
        UpdateSet::Julia => julia_reason(package),
        UpdateSet::Pub => lower_snake(
            package,
            "pub package names use lowercase letters, digits and '_'",
        ),
        UpdateSet::Opam => all_chars(
            package,
            |ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '+'),
            "opam package names use letters, digits, '-', '_' and '+'",
        ),
        UpdateSet::Hex => lower_snake(
            package,
            "hex package names use lowercase letters, digits and '_'",
        ),
        UpdateSet::Containers => all_chars(
            package,
            |ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'),
            "oci.pull names use letters, digits, '-', '_' and '.'",
        ),
        UpdateSet::Pins => pins_reason(package),
        UpdateSet::GithubActions => github_actions_reason(package),
    };
    reason.map_err(invalid)
}

fn all_chars(
    package: &str,
    ok: fn(char) -> bool,
    reason: &'static str,
) -> Result<(), &'static str> {
    if !package.is_empty() && package.chars().all(ok) {
        Ok(())
    } else {
        Err(reason)
    }
}

fn lower_snake(package: &str, reason: &'static str) -> Result<(), &'static str> {
    if !package.is_empty()
        && package.starts_with(|ch: char| ch.is_ascii_lowercase())
        && package
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
    {
        Ok(())
    } else {
        Err(reason)
    }
}

fn composer_reason(package: &str) -> Result<(), &'static str> {
    let part = |text: &str| {
        !text.is_empty()
            && text
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    };
    match package.split_once('/') {
        Some((vendor, name)) if part(vendor) && part(name) => Ok(()),
        _ => Err("composer packages are vendor/name"),
    }
}

fn swiftpm_reason(package: &str) -> Result<(), &'static str> {
    let named = package.split('/').all(|part| {
        !part.is_empty()
            && part
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    });
    let hosted = package
        .split_once('/')
        .is_none_or(|(host, _)| host.contains('.'));
    if named && hosted {
        Ok(())
    } else {
        Err(
            "swiftpm packages are the last part of the URL or the URL without its scheme, in letters, digits, '-', '_' and '.'",
        )
    }
}

fn cpan_reason(package: &str) -> Result<(), &'static str> {
    if !package.is_empty()
        && package.split("::").all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        })
    {
        Ok(())
    } else {
        Err("cpan module names are words joined by '::'")
    }
}

fn julia_reason(package: &str) -> Result<(), &'static str> {
    if !package.is_empty()
        && package.starts_with(|ch: char| ch.is_ascii_alphabetic())
        && package
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    {
        Ok(())
    } else {
        Err("julia package names use letters, digits and '_'")
    }
}

fn pins_reason(package: &str) -> Result<(), &'static str> {
    let (path, archive) = pins::split(package);
    let ok = path.ends_with("pins.json")
        && !path.starts_with('/')
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
        && path
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '/'))
        && archive.is_none_or(|name| {
            !name.is_empty()
                && name
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
        });
    if ok {
        Ok(())
    } else {
        Err("pins identities are workspace-relative pins.json paths, optionally with #<archive>")
    }
}

fn github_actions_reason(package: &str) -> Result<(), &'static str> {
    match package.split_once('/') {
        None => Err("github-actions identities are owner/repo"),
        Some((owner, repo)) => {
            if owner.is_empty()
                || repo.is_empty()
                || repo.contains('/')
                || repo.contains(' ')
                || owner.contains(' ')
            {
                Err("github-actions identities are owner/repo")
            } else {
                identity::validate_dotted_pair(owner, repo, GITHUB_ACTIONS_CHARSET)
            }
        }
    }
}
