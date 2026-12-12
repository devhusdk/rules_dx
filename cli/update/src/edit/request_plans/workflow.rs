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
            let matched: Vec<usize> = parsed
                .pins
                .iter()
                .enumerate()
                .filter(|entry| targets_package(entry.1.kind, &entry.1.value))
                .map(|(index, _)| index)
                .collect();
            match *matched.as_slice() {
                [] => Err(EditError::NotFound {
                    manifest: WORKFLOW_DIR.to_owned(),
                    package: package.to_owned(),
                }),
                [ref index] => {
                    let Some(pin) = parsed.pins.get(*index) else {
                        return Err(unsupported(format!(
                            "{package:?} has no replaceable @SHA pin"
                        )));
                    };
                    let no_pin = || unsupported(format!("{package:?} has no replaceable @SHA pin"));
                    let renamed =
                        tag.and_then(|wanted| gha::replace_version_comment(content, pin, wanted));
                    let base = renamed.as_deref().unwrap_or(content);
                    let out = gha::replace_pin_reference(base, pin, sha).ok_or_else(no_pin)?;
                    let reparsed = gha::parse_workflow_pins(&out)
                        .map_err(|error| unsupported(error.to_string()))?;
                    let (action, _) = gha::split_pin(&pin.value).ok_or_else(no_pin)?;
                    let expected = format!("{action}@{sha}");
                    let kept = reparsed.pins.len() == parsed.pins.len()
                        && reparsed.pins.iter().zip(&parsed.pins).enumerate().all(
                            |(at, (after, before))| {
                                if at == *index {
                                    after.value == expected
                                        && match (renamed.is_some(), tag) {
                                            (true, Some(wanted)) => after
                                                .comment
                                                .as_deref()
                                                .is_some_and(|cand| cand.starts_with(wanted)),
                                            _ => after.comment == before.comment,
                                        }
                                } else {
                                    after.value == before.value
                                }
                            },
                        );
                    if !kept {
                        return Err(unsupported("edit did not round-trip".to_owned()));
                    }
                    Ok(out)
                }
                ref many => Err(EditError::Ambiguous {
                    manifest: WORKFLOW_DIR.to_owned(),
                    package: package.to_owned(),
                    count: many.len(),
                }),
            }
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
