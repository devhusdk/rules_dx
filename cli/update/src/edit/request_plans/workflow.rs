use crate::edit::gha;
use crate::edit::gha::UsesKind;
use crate::edit::request::EditError;
use crate::edit::request::WORKFLOW_DIR;
use crate::edit::request::WidenVersion;

pub(crate) fn plan_github_workflow(
    content: &str,
    package: &str,
    version: &WidenVersion,
    tag: Option<&str>,
) -> Result<String, EditError> {
    match *version {
        WidenVersion::GitTag(ref git_tag) => Err(EditError::NeedsSha {
            package: package.to_owned(),
            tag: git_tag.clone(),
        }),
        WidenVersion::GitCommit(ref sha) => {
            let unsupported = |reason: String| EditError::UnsupportedManifest {
                manifest: WORKFLOW_DIR.to_owned(),
                reason,
            };
            let parsed = gha::parse_workflow_pins(content)
                .map_err(|error| unsupported(error.to_string()))?;
            let targets_package =
                |kind, value: &str| gha::pin_targets_package(kind, value, package);
            if parsed.indirect
                && parsed
                    .loose
                    .iter()
                    .any(|value| targets_package(UsesKind::Step, value))
            {
                return Err(unsupported(format!(
                    "{package:?} sits in a workflow with aliases or merge keys"
                )));
            }
            let no_pin = || unsupported(format!("{package:?} has no replaceable @SHA pin"));
            let mut out = content.to_owned();
            let mut wanted = parsed.pins;
            let mut is_found = false;
            for pin in wanted
                .iter_mut()
                .rev()
                .filter(|pin| targets_package(pin.kind, &pin.value))
            {
                is_found = true;
                if let Some(version_tag) = tag
                    && let Some(renamed) = gha::replace_version_comment(&out, pin, version_tag)
                {
                    out = renamed;
                    pin.comment = pin.comment.as_deref().map(|comment| {
                        let old = comment.split_whitespace().next().unwrap_or(comment);
                        comment.replacen(old, version_tag, 1)
                    });
                }
                out = gha::replace_pin_reference(&out, pin, sha).ok_or_else(no_pin)?;
                let (action, _) = gha::split_pin(&pin.value).ok_or_else(no_pin)?;
                pin.value = format!("{action}@{sha}");
            }
            if !is_found {
                return Err(EditError::NotFound {
                    manifest: WORKFLOW_DIR.to_owned(),
                    package: package.to_owned(),
                });
            }
            let edited =
                gha::parse_workflow_pins(&out).map_err(|error| unsupported(error.to_string()))?;
            let is_kept = edited.pins.len() == wanted.len()
                && edited.pins.iter().zip(&wanted).all(|(after, want)| {
                    after.value == want.value && after.comment == want.comment
                });
            if !is_kept {
                return Err(unsupported("edit did not round-trip".to_owned()));
            }
            Ok(out)
        }
        WidenVersion::Semver(_)
        | WidenVersion::Gem(_)
        | WidenVersion::Cpan(_)
        | WidenVersion::Opam(_)
        | WidenVersion::Release(_)
        | WidenVersion::Digest(_) => Err(EditError::UnsupportedManifest {
            manifest: WORKFLOW_DIR.to_owned(),
            reason: "github-actions pins are tag/SHA-shaped, not semver".to_owned(),
        }),
    }
}
