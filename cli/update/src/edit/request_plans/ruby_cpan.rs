use crate::edit::request::EditError;
use crate::edit::request::WidenVersion;
use dx_lockfiles::cpanfile::{self, Requirement};
use dx_lockfiles::gemfile::{self, Gem};

pub(crate) fn plan_gemfile(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let WidenVersion::Gem(ref new) = *version else {
        return Err(EditError::UnsupportedManifest {
            manifest: manifest.to_owned(),
            reason: "expected a gem version".to_owned(),
        });
    };
    let unsupported = |reason: String| EditError::UnsupportedManifest {
        manifest: manifest.to_owned(),
        reason,
    };
    let gems = gemfile::gems(content).map_err(|error| unsupported(error.to_string()))?;
    let hits: Vec<&Gem> = gems.iter().filter(|gem| gem.name == package).collect();
    let gem = match *hits.as_slice() {
        [] => {
            return Err(EditError::NotFound {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
            });
        }
        [gem] => gem,
        ref many => {
            return Err(EditError::Ambiguous {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
                count: many.len(),
            });
        }
    };
    let (number, end) = match *gem.requirements.as_slice() {
        [ref only] => (
            only.text.trim_start_matches(['>', '<', '=', '~', ' ']),
            only.span.end,
        ),
        _ => ("", 0),
    };
    if !number.starts_with(|ch: char| ch.is_ascii_digit()) {
        return Err(unsupported(
            "the gem line needs exactly one literal version requirement".to_owned(),
        ));
    }
    let mut edited = content.to_owned();
    edited.replace_range(end.saturating_sub(number.len())..end, new);
    Ok(edited)
}

pub(crate) fn plan_cpanfile(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let WidenVersion::Cpan(ref new) = *version else {
        return Err(EditError::UnsupportedManifest {
            manifest: manifest.to_owned(),
            reason: "expected a cpan version".to_owned(),
        });
    };
    let unsupported = |reason: String| EditError::UnsupportedManifest {
        manifest: manifest.to_owned(),
        reason,
    };
    let requirements =
        cpanfile::requirements(content).map_err(|error| unsupported(error.to_string()))?;
    let hits: Vec<&Requirement> = requirements
        .iter()
        .filter(|item| item.keyword == "requires" && item.module == package)
        .collect();
    let requirement = match *hits.as_slice() {
        [] => {
            return Err(EditError::NotFound {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
            });
        }
        [requirement] => requirement,
        ref many => {
            return Err(EditError::Ambiguous {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
                count: many.len(),
            });
        }
    };
    let declared = requirement
        .version
        .as_ref()
        .filter(|declared| declared.text.contains(|ch: char| ch.is_ascii_digit()))
        .ok_or_else(|| {
            unsupported("the requires statement needs a literal version requirement".to_owned())
        })?;
    let number = declared.text.trim_start_matches(['>', '<', '=', '!', ' ']);
    let mut edited = content.to_owned();
    edited.replace_range(
        declared.span.end.saturating_sub(number.len())..declared.span.end,
        &new.clone(),
    );
    Ok(edited)
}
