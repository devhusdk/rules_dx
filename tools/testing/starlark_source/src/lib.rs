extern crate alloc;

use alloc::collections::BTreeMap;
use starlark_syntax::syntax::ast::{AstExpr, AstLiteral, AstStmt, ExprP, StmtP};
use starlark_syntax::syntax::{AstModule, Dialect};
use std::fs;
use std::path::Path;

const SKIPPED_DIRS: [&str; 2] = ["fixtures", "testdata"];

#[inline]
pub fn parse(path: &str, text: &str) -> starlark_syntax::Result<AstModule> {
    let dialect = Dialect {
        enable_keyword_only_arguments: true,
        ..Dialect::Standard
    };
    AstModule::parse(path, text.to_owned(), &dialect)
}

#[must_use]
#[inline]
pub fn statements(stmt: &AstStmt) -> Vec<&AstStmt> {
    if let StmtP::Statements(ref items) = stmt.node {
        return items.iter().collect();
    }
    vec![stmt]
}

#[inline]
pub fn visit_exprs<'ast>(expr: &'ast AstExpr, visit: &mut impl FnMut(&'ast AstExpr)) {
    visit(expr);
    expr.visit_expr(|child| visit_exprs(child, visit));
}

#[must_use]
#[inline]
pub fn string_literal(expr: &AstExpr) -> Option<&str> {
    let ExprP::Literal(AstLiteral::String(ref value)) = expr.node else {
        return None;
    };
    Some(value.node.as_str())
}

#[must_use]
#[inline]
pub fn resolve_load(label: &str, file: &str) -> Option<String> {
    let (package, name) = label
        .strip_prefix(':')
        .map(|name| (file.rsplit_once('/').map_or("", |pair| pair.0), name))
        .or_else(|| {
            label
                .strip_prefix("@rules_dx//")
                .or_else(|| label.strip_prefix("//"))?
                .split_once(':')
        })?;
    Some(if package.is_empty() {
        name.to_owned()
    } else {
        format!("{package}/{name}")
    })
}

#[must_use]
#[inline]
pub fn bzl_files(root: &Path) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    collect(root, "", &SKIPPED_DIRS, &mut files);
    files
}

#[must_use]
#[inline]
pub fn all_bzl_files(root: &Path) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    collect(root, "", &[], &mut files);
    files
}

fn collect(root: &Path, rel: &str, skipped: &[&str], out: &mut BTreeMap<String, String>) {
    let dir = root.join(rel);
    let entries = fs::read_dir(&dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
    for item in entries {
        let entry = item.unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
        let name = entry.file_name().to_string_lossy().into_owned();
        let kind = entry
            .file_type()
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let path = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        if kind.is_dir() {
            let left_out = name.starts_with('.')
                || name.starts_with("bazel-")
                || skipped.contains(&name.as_str());
            if !left_out {
                collect(root, &path, skipped, out);
            }
        } else if Path::new(&name)
            .extension()
            .is_some_and(|extension| extension == "bzl")
        {
            let text =
                fs::read_to_string(entry.path()).unwrap_or_else(|error| panic!("{path}: {error}"));
            let _known = out.insert(path, text);
        }
    }
}
