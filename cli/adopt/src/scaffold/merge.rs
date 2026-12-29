use super::FileKind;
use super::plan::IGNORED_DIRS;
use super::workflow::{
    CONSUMER_WORKFLOW_OWNER, CONSUMER_WORKFLOW_PIN, CONSUMER_WORKFLOW_REPO, repin_gitlab_line,
};
use dx_merge::jsonc;
use dx_merge::yaml_scalar;
use dx_module_bazel::{ModuleError, with_ignored_dirs};
use dx_preset::PRESET_BAZEL_PIN;
use dx_semver::Version;

#[derive(Debug, thiserror::Error)]
pub(super) enum MergeError {
    #[error(transparent)]
    Merge(#[from] dx_merge::Error),
    #[error(transparent)]
    RepoBazel(#[from] ModuleError),
}

pub(super) fn merge_owned(
    kind: FileKind,
    existing: &str,
    generated: &str,
) -> Result<String, MergeError> {
    match kind {
        FileKind::Generated => Ok(generated.to_owned()),
        FileKind::WriteOnce => Ok(existing.to_owned()),
        FileKind::RepoBazel => Ok(with_ignored_dirs(existing, &IGNORED_DIRS)?),
        FileKind::BazelPin => {
            let pin = existing.trim_start().lines().next().unwrap_or_default();
            Ok(if pin.is_empty() {
                generated.to_owned()
            } else if is_older_dx_bazel_pin(pin) {
                existing.replacen(pin.trim_end(), generated.trim_end(), 1)
            } else {
                existing.to_owned()
            })
        }
        FileKind::DevcontainerPins => {
            let wanted = jsonc::parse(generated)?;
            let current = jsonc::parse(existing)?;
            let mut text = existing.to_owned();
            let image = wanted
                .get("image")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            if current
                .get("image")
                .and_then(|value| value.as_str())
                .is_some_and(|old| old != image && image_repository(old) == image_repository(image))
            {
                text = jsonc::set_keys(&text, &[(&["image"], image.into())])?;
            }
            for (feature, _) in wanted
                .get("features")
                .and_then(|value| value.as_object())
                .into_iter()
                .flatten()
            {
                let base = feature_base(feature);
                text = jsonc::rename_key(
                    &text,
                    &["features"],
                    |name| feature_base(name) == base,
                    feature,
                )?;
            }
            Ok(text)
        }
        FileKind::GitlabPin => Ok(existing
            .split_inclusive('\n')
            .map(|line| repin_gitlab_line(line, CONSUMER_WORKFLOW_PIN))
            .collect()),
        FileKind::CiPin(workflow) => {
            let action = format!("{CONSUMER_WORKFLOW_OWNER}/{CONSUMER_WORKFLOW_REPO}/{workflow}");
            Ok(yaml_scalar::set_uses_ref(
                existing,
                &action,
                CONSUMER_WORKFLOW_PIN,
            ))
        }
    }
}

#[must_use]
#[inline]
pub fn is_dx_bazel_pin(pin: &str) -> bool {
    PRESET_BAZEL_PIN
        .split_once('/')
        .is_some_and(|(owner, _)| pin.split_once('/').is_some_and(|(found, _)| found == owner))
}

pub(crate) fn is_older_dx_bazel_pin(pin: &str) -> bool {
    match (dx_bazel_release(pin), dx_bazel_release(PRESET_BAZEL_PIN)) {
        (Some(found), Some(preset)) => found < preset,
        _ => false,
    }
}

fn dx_bazel_release(pin: &str) -> Option<(Version, u64)> {
    let (owner, _) = PRESET_BAZEL_PIN.split_once('/')?;
    let release = pin.trim().strip_prefix(owner)?.strip_prefix('/')?;
    let (version, patch) = release.rsplit_once("dx")?;
    let version = version.strip_suffix('-').unwrap_or(version);
    Some((Version::parse(version).ok()?, patch.parse().ok()?))
}

fn image_repository(image: &str) -> &str {
    let name = image.split_once('@').map_or(image, |(name, _)| name);
    match name.rsplit_once(':') {
        Some((repository, tag)) if !tag.contains('/') => repository,
        _ => name,
    }
}

fn feature_base(feature: &str) -> &str {
    match feature.rsplit_once(':') {
        Some((base, tag)) if !tag.contains('/') => base,
        _ => feature,
    }
}
