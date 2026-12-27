use super::paths::{Excludes, in_dir, skipped_dir};
use crate::AdoptError;
use crate::source_tree::Listing;
use core::iter;
use std::path::Path;

pub(super) fn folders_with(
    root: &Path,
    listing: &Listing,
    name: &str,
    manifest: &str,
) -> Result<Vec<String>, AdoptError> {
    let nested = listing.files.iter().filter_map(|file| {
        let (dir, base) = file.rsplit_once('/')?;
        (base == manifest).then_some(dir)
    });
    let mut excludes = Excludes::new(root);
    let mut found: Vec<String> = Vec::new();
    for dir in iter::once("").chain(nested) {
        if root.join(in_dir(dir, name)).is_file()
            && takes_folder(root, listing, dir, manifest, &mut excludes)?
        {
            found.push(dir.to_owned());
        }
    }
    found.sort();
    Ok(found)
}

pub(super) fn takes_folder(
    root: &Path,
    listing: &Listing,
    dir: &str,
    manifest: &str,
    excludes: &mut Excludes<'_>,
) -> Result<bool, AdoptError> {
    let rel = in_dir(dir, manifest);
    let is_listed = dir.is_empty()
        || (listing.has(&rel)
            && !dir.split('/').any(skipped_dir)
            && !listing.in_nested_module(&rel));
    Ok(is_listed && root.join(&rel).is_file() && !excludes.covers(dir)?)
}
