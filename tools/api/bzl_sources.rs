use starlark_syntax::syntax::ast::{AstStmt, StmtP};
use starlark_syntax::syntax::{AstModule, Dialect};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;

pub type Sources = BTreeMap<String, String>;

#[must_use]
pub fn snapshot(variable: &str) -> Sources {
    let path = dx_testing::env_file(variable);
    let text =
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

#[must_use]
pub fn api_files(labels: &str) -> BTreeSet<String> {
    labels
        .split_whitespace()
        .map(|label| label.trim_start_matches('/').replace(':', "/"))
        .collect()
}

#[must_use]
pub fn parse(path: &str, text: &str) -> AstModule {
    AstModule::parse(path, text.to_owned(), &Dialect::Extended)
        .unwrap_or_else(|error| panic!("{error}"))
}

#[must_use]
pub fn statements(stmt: &AstStmt) -> &[AstStmt] {
    if let StmtP::Statements(ref items) = stmt.node {
        items
    } else {
        core::slice::from_ref(stmt)
    }
}
