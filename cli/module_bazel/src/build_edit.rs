use std::collections::{BTreeMap, BTreeSet};

use starlark_syntax::syntax::ast::{
    ArgumentP, AssignTargetP, AstExpr, AstLiteral, AstStmt, ExprP, StmtP,
};

use crate::flow::names;
use crate::parse_starlark;

enum Kind {
    Target(String),
    Bind(Vec<(String, String)>),
    Other,
}

struct Entry {
    key: String,
    kind: Kind,
    reads: BTreeSet<String>,
}

/// Names of the targets a BUILD edit touches, or `None` when it reaches the whole package.
#[must_use]
pub fn edited_targets(old: &str, new: &str) -> Option<BTreeSet<String>> {
    let old = entries(old)?;
    let new = entries(new)?;
    let keys = |entries: &[Entry]| -> BTreeSet<String> {
        entries.iter().map(|entry| entry.key.clone()).collect()
    };
    let (old_keys, new_keys) = (keys(&old), keys(&new));
    let mut targets = BTreeSet::new();
    let changed = old
        .iter()
        .filter(|entry| !new_keys.contains(&entry.key))
        .chain(new.iter().filter(|entry| !old_keys.contains(&entry.key)));
    for entry in changed {
        match &entry.kind {
            Kind::Target(name) => {
                targets.insert(name.clone());
            }
            Kind::Bind(_) => {}
            Kind::Other => return None,
        }
    }
    let (old_binds, new_binds) = (bindings(&old), bindings(&new));
    let mut dirty: BTreeSet<String> = old_binds
        .keys()
        .chain(new_binds.keys())
        .filter(|name| old_binds.get(*name) != new_binds.get(*name))
        .map(|name| (*name).to_owned())
        .collect();
    loop {
        let mut next = dirty.clone();
        for entry in new.iter().filter(|entry| !entry.reads.is_disjoint(&dirty)) {
            match &entry.kind {
                Kind::Target(name) => {
                    targets.insert(name.clone());
                }
                Kind::Bind(defined) => next.extend(defined.iter().map(|(name, _)| name.clone())),
                Kind::Other => return None,
            }
        }
        if next == dirty {
            return Some(targets);
        }
        dirty = next;
    }
}

fn bindings(entries: &[Entry]) -> BTreeMap<&str, Vec<&str>> {
    let mut out: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for entry in entries {
        if let Kind::Bind(defined) = &entry.kind {
            for (name, value) in defined {
                out.entry(name.as_str()).or_default().push(value.as_str());
            }
        }
    }
    out
}

fn entries(source: &str) -> Option<Vec<Entry>> {
    let module = parse_starlark(source).ok()?;
    let mut out = Vec::new();
    flatten(module.statement(), &mut out);
    Some(out)
}

fn flatten(statement: &AstStmt, out: &mut Vec<Entry>) {
    if let StmtP::Statements(statements) = &statement.node {
        for inner in statements {
            flatten(inner, out);
        }
        return;
    }
    let mut reads = BTreeSet::new();
    let kind = match &statement.node {
        StmtP::Expression(expr) => {
            names(expr, &mut reads);
            target_name(expr).map_or(Kind::Other, Kind::Target)
        }
        StmtP::Load(load) => Kind::Bind(
            load.args
                .iter()
                .map(|arg| {
                    let source = format!("{}:{}", load.module.node, arg.their.node);
                    (arg.local.node.ident.clone(), source)
                })
                .collect(),
        ),
        StmtP::Assign(assign) => match &assign.lhs.node {
            AssignTargetP::Identifier(ident) if assign.ty.is_none() => {
                names(&assign.rhs, &mut reads);
                Kind::Bind(vec![(ident.node.ident.clone(), assign.rhs.to_string())])
            }
            _ => Kind::Other,
        },
        _ => Kind::Other,
    };
    out.push(Entry {
        key: statement.to_string(),
        kind,
        reads,
    });
}

fn target_name(expr: &AstExpr) -> Option<String> {
    let ExprP::Call(_, args) = &expr.node else {
        return None;
    };
    let mut name = None;
    for arg in &args.args {
        match &arg.node {
            ArgumentP::Named(key, value) if key.node == "name" => match &value.node {
                ExprP::Literal(AstLiteral::String(literal)) => name = Some(literal.node.clone()),
                _ => return None,
            },
            ArgumentP::Args(_) | ArgumentP::KwArgs(_) => return None,
            _ => {}
        }
    }
    name
}

#[cfg(test)]
mod tests {
    use super::edited_targets;

    const BASE: &str = r#"
load("//rules:defs.bzl", "lib", "pkg")

package(default_visibility = ["//visibility:public"])

SRCS = ["a.txt"]

lib(name = "a", srcs = SRCS)

lib(name = "b", srcs = ["b.txt"])

pkg(name = "c", deps = [":b"])
"#;

    fn edit(from: &str, to: &str) -> Option<Vec<String>> {
        edited_targets(BASE, &BASE.replacen(from, to, 1)).map(|names| names.into_iter().collect())
    }

    #[test]
    fn comment_and_layout_edits_touch_nothing() {
        assert_eq!(edit("SRCS =", "# note\nSRCS  ="), Some(vec![]));
    }

    #[test]
    fn edited_call_selects_its_name() {
        assert_eq!(edit("\"b.txt\"", "\"b2.txt\""), Some(vec!["b".to_owned()]));
    }

    #[test]
    fn added_and_removed_calls_select_their_names() {
        assert_eq!(
            edit("lib(name = \"b\"", "lib(name = \"d\""),
            Some(vec!["b".to_owned(), "d".to_owned()])
        );
    }

    #[test]
    fn changed_binding_selects_its_readers() {
        assert_eq!(
            edit("[\"a.txt\"]", "[\"a.txt\", \"z.txt\"]"),
            Some(vec!["a".to_owned()])
        );
    }

    #[test]
    fn changed_load_selects_every_call_of_the_symbol() {
        let to = "load(\"//rules:other.bzl\", \"lib\")\nload(\"//rules:defs.bzl\", \"pkg\")";
        assert_eq!(
            edit("load(\"//rules:defs.bzl\", \"lib\", \"pkg\")", to),
            Some(vec!["a".to_owned(), "b".to_owned()])
        );
    }

    #[test]
    fn unused_load_touches_nothing() {
        assert_eq!(edit("\"pkg\")", "\"pkg\", \"spare\")"), Some(vec![]));
    }

    #[test]
    fn package_level_edits_reach_the_whole_package() {
        assert_eq!(edit("//visibility:public", "//visibility:private"), None);
        assert_eq!(edit("SRCS = [", "package(features = [])\nSRCS = ["), None);
        assert_eq!(edit("name = \"a\"", "name = \"a\" + \"x\""), None);
        assert_eq!(edit("lib(name = \"b\"", "lib(**{\"name\": \"b\"}"), None);
    }

    #[test]
    fn unparsable_edit_reaches_the_whole_package() {
        assert_eq!(edit("SRCS =", "SRCS"), None);
    }

    #[test]
    fn binding_read_by_a_package_statement_reaches_the_whole_package() {
        let base = "V = [\"//x\"]\npackage(default_visibility = V)\nlib(name = \"a\")\n";
        assert_eq!(edited_targets(base, &base.replace("//x", "//y")), None);
    }
}
