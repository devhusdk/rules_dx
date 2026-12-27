use crate::json::Sections;
use crate::{Error, Format, Manifest, New, keep_operator};

#[derive(Clone, Copy, Debug)]
pub struct ComposerJson;

const SECTIONS: Sections = Sections {
    file: "composer.json",
    keys: &[(crate::NORMAL, "require"), (crate::DEV, "require-dev")],
};

impl Format for ComposerJson {
    #[inline]
    fn add(&self, text: &str, new: &New<'_>) -> Result<String, Error> {
        SECTIONS.add(text, new)
    }

    #[inline]
    fn moved(&self, requirement: &str, version: &str) -> Option<String> {
        let plain = requirement.chars().all(|ch| {
            ch.is_ascii_digit() || matches!(ch, '^' | '~' | '>' | '<' | '=' | ' ' | '.' | 'v')
        });
        keep_operator(requirement, version).filter(|_| plain)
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
    fn requirement(&self, version: &str) -> String {
        format!("^{version}")
    }

    #[inline]
    fn set_requirement(&self, text: &str, name: &str, requirement: &str) -> Result<String, Error> {
        SECTIONS.set_requirement(text, name, requirement)
    }
}
