use super::MODULE_FILE;
use crate::AdoptError;
use core::fmt;
use dx_error::DxError;
use dx_families::Hub;

pub(super) fn hub_of(ecosystem: &str) -> Result<&'static Hub, AdoptError> {
    dx_families::hub(ecosystem)
        .ok_or_else(|| refuse(format!("no setup.hubs entry for {ecosystem}")))
}

#[inline]
pub fn lock_of(ecosystem: &str) -> Result<&'static str, AdoptError> {
    registry(ecosystem)?
        .lock
        .as_deref()
        .ok_or_else(|| refuse(format!("setup.hubs entry {ecosystem} has no lock")))
}

#[inline]
pub fn manifest_of(ecosystem: &str) -> Result<&'static str, AdoptError> {
    Ok(&registry(ecosystem)?.manifest)
}

#[inline]
#[must_use]
pub fn manifest_of_set(set: &str) -> Option<&'static str> {
    dx_families::hubs()
        .iter()
        .find(|hub| hub.ecosystem == set || hub.hub == set)
        .map(|hub| hub.manifest.as_str())
}

#[inline]
pub fn sources_of(ecosystem: &str) -> Result<&'static [String], AdoptError> {
    Ok(&registry(ecosystem)?.sources)
}

pub(super) fn refuse(detail: impl fmt::Display) -> AdoptError {
    refuse_at(DxError::failure(detail.to_string()))
}

pub(super) fn refuse_at(detail: DxError) -> AdoptError {
    AdoptError::ModulePin {
        detail,
        path: MODULE_FILE.to_owned(),
    }
}

pub(super) fn registry(ecosystem: &str) -> Result<&'static Hub, AdoptError> {
    hub_of(ecosystem)
}

#[inline]
pub fn state_of(ecosystem: &str) -> Result<&'static str, AdoptError> {
    registry(ecosystem)?
        .state
        .as_deref()
        .ok_or_else(|| refuse(format!("setup.hubs entry {ecosystem} has no state")))
}
