mod check;
pub mod entry;
mod frontmatter;

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;

pub use check::{CheckOutcome, Finding, FindingKind, check_markdown, kind_id};
pub use frontmatter::slug;
