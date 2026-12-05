//! Update crate.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

/// The accept module.
pub mod accept;
/// The backend module.
pub mod backend;
/// The conventional module.
pub mod conventional;
/// The discover module.
pub mod discover;
/// The edit module.
pub mod edit;
/// The outcome module.
pub mod outcome;
/// The patch fix module.
pub mod patch_fix;
/// The pins module.
pub mod pins;
/// The policy module.
pub mod policy;
/// The pr module.
pub mod pr;
/// The recovery module.
pub mod recovery;
/// The report module.
pub mod report;
#[cfg(test)]
mod root_sets_tests;

#[derive(Clone, Debug, Eq, PartialEq)]
/// The update request type.
pub struct UpdateRequest {
    /// The selectors field.
    pub selectors: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// The update selection type.
pub enum UpdateSelection {
    /// The all sets case.
    AllSets,
    /// The selected case.
    Selected(Vec<String>),
}

impl UpdateRequest {
    #[must_use]
    /// Plan.
    #[inline]
    pub fn plan(args: &[String]) -> Self {
        Self {
            selectors: args.to_vec(),
        }
    }

    #[must_use]
    /// Selection.
    #[inline]
    pub fn selection(&self) -> UpdateSelection {
        if self.selectors.is_empty() {
            UpdateSelection::AllSets
        } else {
            UpdateSelection::Selected(self.selectors.clone())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().copied().map(str::to_owned).collect()
    }

    #[test]
    fn bare_update_selects_all_sets() {
        let request = UpdateRequest::plan(&[]);
        assert_eq!(request.selectors, Vec::<String>::new());
        assert_eq!(request.selection(), UpdateSelection::AllSets);
    }

    #[test]
    fn selectors_pass_through_verbatim() {
        let request = UpdateRequest::plan(&args(&["cargo-lock", "npm-root:react"]));
        assert_eq!(
            request.selection(),
            UpdateSelection::Selected(vec!["cargo-lock".to_owned(), "npm-root:react".to_owned(),])
        );
    }

    #[test]
    fn single_selector_narrows_without_rewriting() {
        let request = UpdateRequest::plan(&args(&["cargo-lock"]));
        assert_eq!(
            request.selection(),
            UpdateSelection::Selected(vec!["cargo-lock".to_owned()])
        );
    }
}
