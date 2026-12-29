use crate::includes::included_modules;
use crate::module_pin::read_if_exists;
use crate::status::toolchain_versions;
use dx_depcheck::satisfies_py;
use std::path::Path;
use std::sync::LazyLock;

use super::MODULE_BAZEL;
use super::types::DependencySetsError;

const PYTHON_PINS: &str = include_str!("../../../../python/pins.json");

pub(crate) struct Pinned {
    pub full: String,
    pub minor: String,
}

impl Pinned {
    pub(crate) fn allowed_by(&self, range: &str) -> bool {
        satisfies_py(range, &self.full) != Some(false)
    }
}

static PINNED: LazyLock<Vec<Pinned>> = LazyLock::new(|| {
    serde_json::from_str::<serde_json::Value>(PYTHON_PINS)
        .ok()
        .and_then(|pins| pinned_in(&pins))
        .unwrap_or_default()
});

fn pinned_in(pins: &serde_json::Value) -> Option<Vec<Pinned>> {
    pins.get("versions")?
        .as_array()?
        .iter()
        .map(|version| {
            let minor = version.as_str()?;
            let (_, pin) = pins
                .get("stripped")?
                .get(minor)?
                .as_object()?
                .iter()
                .next()?;
            let release = pin.get("archive")?.as_str()?.strip_prefix("cpython-")?;
            Some(Pinned {
                full: release.split_once('+')?.0.to_owned(),
                minor: minor.to_owned(),
            })
        })
        .collect()
}

pub(crate) fn pinned() -> &'static [Pinned] {
    &PINNED
}

pub(crate) fn selected(workspace: &Path) -> Result<Option<&'static Pinned>, DependencySetsError> {
    let unread = |detail: String| DependencySetsError::Read {
        detail,
        rel: MODULE_BAZEL.to_owned(),
    };
    let text =
        read_if_exists(workspace, MODULE_BAZEL).map_err(|error| unread(error.to_string()))?;
    let modules = match text {
        Some(text) => {
            included_modules(workspace, &text).map_err(|error| unread(error.to_string()))?
        }
        None => Vec::new(),
    };
    Ok(
        match toolchain_versions(&modules, "python").versions.first() {
            Some(declared) => pinned().iter().find(|version| version.minor == *declared),
            None => pinned().first(),
        },
    )
}
