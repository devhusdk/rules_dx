use crate::json::Sections;
use crate::{Error, Format, Manifest, New, keep_one_of};

#[derive(Clone, Copy, Debug)]
pub struct PackageJson;

const SECTIONS: Sections = Sections {
    file: "package.json",
    keys: &[
        (crate::NORMAL, "dependencies"),
        (crate::DEV, "devDependencies"),
        ("peer", "peerDependencies"),
        ("optional", "optionalDependencies"),
    ],
};

impl Format for PackageJson {
    #[inline]
    fn add(&self, text: &str, new: &New<'_>) -> Result<String, Error> {
        SECTIONS.add(text, new)
    }

    #[inline]
    fn is_set_elsewhere(&self, requirement: &str) -> bool {
        requirement.starts_with("catalog:") || requirement.starts_with("workspace:")
    }

    #[inline]
    fn moved(&self, requirement: &str, version: &str) -> Option<String> {
        keep_one_of(&["", "=", "^", "~"], requirement, version).map(|_| version.to_owned())
    }

    #[inline]
    fn read(&self, text: &str) -> Result<Manifest, Error> {
        SECTIONS.read(text)
    }

    #[inline]
    fn remove(&self, text: &str, name: &str) -> Result<String, Error> {
        SECTIONS.remove(text, name)
    }

    #[inline]
    fn set_requirement(&self, text: &str, name: &str, requirement: &str) -> Result<String, Error> {
        SECTIONS.set_requirement(text, name, requirement)
    }
}
