use super::types::ResolvedSet;
use crate::AdoptError;
use crate::lock_hubs::{lock_of, manifest_of, state_of};
use core::iter;
use dx_ecosystems::Ecosystem;
use std::path::Path;

#[inline]
pub fn cargo_lock() -> Result<&'static str, AdoptError> {
    lock_of("cargo")
}

#[inline]
pub fn cpanfile_snapshot() -> Result<&'static str, AdoptError> {
    state_of("cpan")
}

#[inline]
pub fn gemfile_lock() -> Result<&'static str, AdoptError> {
    state_of("ruby")
}

#[inline]
pub fn mix_lock() -> Result<&'static str, AdoptError> {
    state_of("hex")
}

#[inline]
pub fn julia_manifest() -> Result<&'static str, AdoptError> {
    state_of("julia")
}

#[inline]
pub fn dub_selections() -> Result<&'static str, AdoptError> {
    state_of("dub")
}

pub(super) fn dub_manifests() -> Result<impl Iterator<Item = &'static str>, AdoptError> {
    Ok(iter::once(manifest_of("dub")?)
        .chain(Ecosystem::Dub.alt_manifests().iter().map(String::as_str)))
}

#[inline]
pub fn json_locks(set: &ResolvedSet) -> impl Iterator<Item = &String> {
    set.locks.iter().filter(|lock| {
        Path::new(lock)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
    })
}

#[inline]
pub fn luarocks_lock() -> Result<&'static str, AdoptError> {
    lock_of("luarocks")
}

#[inline]
pub fn composer_lock() -> Result<&'static str, AdoptError> {
    state_of("composer")
}

#[inline]
pub fn package_resolved() -> Result<&'static str, AdoptError> {
    state_of("swiftpm")
}

#[inline]
pub fn cabal_freeze() -> Result<&'static str, AdoptError> {
    state_of("cabal")
}

#[inline]
pub fn paket_lock() -> Result<&'static str, AdoptError> {
    state_of("nuget")
}
