use super::REBAR_LOCK;
use super::file_checks::in_dir;
use super::lock_files::mix_lock;
use super::types::ResolvedSet;
use crate::AdoptError;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HexBackend {
    Mix,
    Rebar3,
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
