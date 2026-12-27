use crate::edit::request::EditError;
use crate::edit::request::WidenVersion;
use alloc::collections::BTreeSet;
use dx_cpanfile::Cpanfile;
use dx_gemfile::Gemfile;
use dx_manifest::Format;
use dx_mix_exs::MixExs;
use dx_package_swift::PackageSwift;

type Moved = fn(&str, &str) -> Option<String>;

pub(crate) fn plan_cpanfile(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    plan(
        &Cpanfile,
        keep_operator,
        manifest,
        content,
        package,
        version,
    )
}

pub(crate) fn plan_gemfile(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    plan(&Gemfile, keep_operator, manifest, content, package, version)
}

pub(crate) fn plan_mix_exs(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    plan(&MixExs, keep_operator, manifest, content, package, version)
}

pub(crate) fn plan_package_swift(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    plan(
        &PackageSwift,
        PackageSwift::moved,
        manifest,
        content,
        package,
        version,
    )
}

fn plan(
    format: &dyn Format,
    moved: Moved,
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let unsupported = |reason: String| EditError::UnsupportedManifest {
        manifest: manifest.to_owned(),
        reason,
    };
    let new = match version {
        WidenVersion::Cpan(new) | WidenVersion::Gem(new) => new.clone(),
        WidenVersion::Semver(new) => new.to_string(),
        WidenVersion::Digest(_)
        | WidenVersion::GitCommit(_)
        | WidenVersion::GitTag(_)
        | WidenVersion::Opam(_)
        | WidenVersion::Release(_) => {
            return Err(unsupported("expected a version number".to_owned()));
        }
    };
    let read = format
        .read(content)
        .map_err(|error| unsupported(error.to_string()))?;
    let mut listed = read
        .dependencies
        .iter()
        .filter(|dependency| format.same_name(&dependency.name, package));
    let first = listed.next().ok_or_else(|| EditError::NotFound {
        manifest: manifest.to_owned(),
        package: package.to_owned(),
    })?;
    let kinds: BTreeSet<_> = listed
        .chain([first])
        .map(|dependency| (&dependency.name, &dependency.requirement))
        .collect();
    if kinds.len() > 1 {
        return Err(EditError::Ambiguous {
            manifest: manifest.to_owned(),
            package: package.to_owned(),
            count: kinds.len(),
        });
    }
    let requirement = moved(&first.requirement, &new).ok_or_else(|| {
        unsupported(format!(
            "line {}: the version of `{package}` is `{}`; dx can change one version, such as `1.2`",
            first.line, first.requirement
        ))
    })?;
    format
        .set_requirement(content, &first.name, &requirement)
        .map_err(|error| unsupported(error.to_string()))
}

fn keep_operator(requirement: &str, version: &str) -> Option<String> {
    let number = requirement.trim_start_matches(['~', '>', '<', '=', ' ']);
    let operator = requirement.strip_suffix(number)?;
    let digits = number.strip_prefix('v').unwrap_or(number);
    let single = digits.starts_with(|ch: char| ch.is_ascii_digit()) && !digits.contains([' ', ',']);
    single.then(|| format!("{operator}{version}"))
}
