use super::file_checks::in_dir;
use super::lock_files::mix_lock;
use super::types::ResolvedSet;
use super::{NPM_LOCK, REBAR_LOCK, YARN_LOCK};
use crate::AdoptError;
use crate::lock_hubs::lock_of;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NpmBackend {
    Npm,
    Pnpm,
    Yarn,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HexBackend {
    Mix,
    Rebar3,
}

#[inline]
pub fn npm_backend(set: &ResolvedSet) -> Result<Option<NpmBackend>, AdoptError> {
    Ok([
        (lock_of("npm")?, NpmBackend::Pnpm),
        (YARN_LOCK, NpmBackend::Yarn),
        (NPM_LOCK, NpmBackend::Npm),
    ]
    .into_iter()
    .find(|entry| set.locks.contains(&in_dir(&set.dir, entry.0)))
    .map(|(_, backend)| backend))
}

#[inline]
pub fn hex_backend(set: &ResolvedSet) -> Result<Option<HexBackend>, AdoptError> {
    Ok([
        (mix_lock()?, HexBackend::Mix),
        (REBAR_LOCK, HexBackend::Rebar3),
    ]
    .into_iter()
    .find(|entry| set.locks.contains(&in_dir(&set.dir, entry.0)))
    .map(|(_, backend)| backend))
}
