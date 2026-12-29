mod cargo;
#[cfg(unix)]
mod deploy;
mod manifest;
mod registry;
mod vendor;

use super::manifest_name;
use crate::stage::PackageFile;
use crate::test_support::package_files;
use std::path::Path;

fn nested_crate(root: &Path) -> Vec<PackageFile> {
    package_files(&[
        dx_testing::write_at(
            root,
            manifest_name(),
            "[package]\nname = \"crates_demo\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
        ),
        dx_testing::write_at(root, "src/lib.rs", "pub mod parser;\npub mod lexer;\n"),
        dx_testing::write_at(root, "src/parser/mod.rs", "pub fn parse() -> u8 { 1 }\n"),
        dx_testing::write_at(root, "src/lexer/mod.rs", "pub fn lex() -> u8 { 2 }\n"),
    ])
}
