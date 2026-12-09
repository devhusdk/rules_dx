use alloc::collections::{BTreeMap, BTreeSet};

use starlark_syntax::syntax::ast::{
    ArgumentP, AssignTargetP, AstExpr, AstLiteral, AstStmt, ExprP, StmtP,
};

use crate::flow::names;
use crate::parse_starlark;

/// The `Kind` enum.
enum Kind {
    /// The `Bind` variant.
    Bind(Vec<(String, String)>),
    /// The `Other` variant.
    Other,
    /// The `Target` variant.
    Target(String),
}

/// The `Entry` struct.
struct Entry {
    /// The `key` field.
    key: String,
    /// The `kind` field.
    kind: Kind,
    /// The `reads` field.
    reads: BTreeSet<String>,
}

/// Names of the targets a BUILD edit touches, or `None` when it reaches the whole package.
#[must_use]
#[inline]
pub fn edited_targets(old: &str, new: &str) -> Option<BTreeSet<String>> {
    let old_entries = entries(old)?;
    let new_entries = entries(new)?;
    let keys = |entries: &[Entry]| -> BTreeSet<String> {
        entries.iter().map(|entry| entry.key.clone()).collect()
    };
    let (old_keys, new_keys) = (keys(&old_entries), keys(&new_entries));
    // Macros reading native.existing_rules() see every earlier target, so any change to the target list widens.
    if declared(&old_entries) != declared(&new_entries) {
        return None;
    }
    let mut targets = BTreeSet::new();
    let changed = old_entries
        .iter()
        .filter(|entry| !new_keys.contains(&entry.key))
        .chain(
            new_entries
                .iter()
                .filter(|entry| !old_keys.contains(&entry.key)),
        );
    for entry in changed {
        match entry.kind {
            Kind::Target(ref name) => {
                let _unused = targets.insert(name.clone());
            }
            Kind::Bind(_) => {}
            Kind::Other => return None,
        }
    }
    let (old_binds, new_binds) = (bindings(&old_entries), bindings(&new_entries));
    let mut dirty: BTreeSet<String> = old_binds
        .keys()
        .chain(new_binds.keys())
        .filter(|name| old_binds.get(*name) != new_binds.get(*name))
        .map(|name| (*name).to_owned())
        .collect();
    loop {
        let mut next = dirty.clone();
        for entry in new_entries
            .iter()
            .filter(|entry| !entry.reads.is_disjoint(&dirty))
        {
            match entry.kind {
                Kind::Target(ref name) => {
                    let _unused = targets.insert(name.clone());
                }
                Kind::Bind(ref defined) => {
                    next.extend(defined.iter().map(|pair| pair.0.clone()));
                }
                Kind::Other => return None,
            }
        }
        if next == dirty {
            return Some(targets);
        }
        dirty = next;
    }
}

/// The `declared` function.
fn declared(entries: &[Entry]) -> Vec<&str> {
    entries
        .iter()
        .filter_map(|entry| match entry.kind {
            Kind::Target(ref name) => Some(name.as_str()),
            _ => None,
        })
        .collect()
}

/// The `only_glob_and_select_calls` function.
fn only_glob_and_select_calls(expr: &AstExpr) -> bool {
    if let ExprP::Call(ref callee, _) = expr.node {
        let known = matches!(
            &callee.node,
            ExprP::Identifier(ident) if matches!(ident.node.ident.as_str(), "glob" | "select")
        );
        if !known {
            return false;
        }
    }
    let mut clean = true;
    expr.visit_expr(|child| clean &= only_glob_and_select_calls(child));
    clean
}

/// The `bindings` function.
fn bindings(entries: &[Entry]) -> BTreeMap<&str, Vec<&str>> {
    let mut out: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for entry in entries {
        if let Kind::Bind(ref defined) = entry.kind {
            for pair in defined {
                let (name, value) = (&pair.0, &pair.1);
                out.entry(name.as_str()).or_default().push(value.as_str());
            }
        }
    }
    out
}

/// The `entries` function.
fn entries(source: &str) -> Option<Vec<Entry>> {
    let module = parse_starlark(source).ok()?;
    let mut out = Vec::new();
    flatten(module.statement(), &mut out);
    Some(out)
}

/// The `flatten` function.
fn flatten(statement: &AstStmt, out: &mut Vec<Entry>) {
    if let StmtP::Statements(ref statements) = statement.node {
        for inner in statements {
            flatten(inner, out);
        }
        return;
    }
    let mut reads = BTreeSet::new();
    let kind = match statement.node {
        StmtP::Expression(ref expr) => {
            names(expr, &mut reads);
            target_name(expr).map_or(Kind::Other, Kind::Target)
        }
        StmtP::Load(ref load) => Kind::Bind(
            load.args
                .iter()
                .map(|arg| {
                    let source = format!("{}:{}", load.module.node, arg.their.node);
                    (arg.local.node.ident.clone(), source)
                })
                .collect(),
        ),
        StmtP::Assign(ref assign) => match assign.lhs.node {
            AssignTargetP::Identifier(ref ident)
                if assign.ty.is_none() && only_glob_and_select_calls(&assign.rhs) =>
            {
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

/// The `target_name` function.
fn target_name(expr: &AstExpr) -> Option<String> {
    let ExprP::Call(_, ref args) = expr.node else {
        return None;
    };
    let mut name = None;
    for arg in &args.args {
        match arg.node {
            ArgumentP::Named(ref key, ref value) if key.node == "name" => match &value.node {
                &ExprP::Literal(AstLiteral::String(ref literal)) => {
                    name = Some(literal.node.clone());
                }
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
    use alloc::collections::BTreeSet;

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
    fn target_list_changes_reach_the_whole_package() {
        assert_eq!(edit("lib(name = \"b\"", "lib(name = \"d\""), None);
        assert_eq!(
            edit(
                "pkg(name = \"c\"",
                "lib(name = \"x\", srcs = [])\n\npkg(name = \"c\""
            ),
            None
        );
        assert_eq!(edit("pkg(name = \"c\", deps = [\":b\"])", ""), None);
    }

    #[test]
    fn reordered_targets_reach_the_whole_package() {
        let swapped = "lib(name = \"b\", srcs = [\"b.txt\"])\n\nlib(name = \"a\", srcs = SRCS)";
        let from = "lib(name = \"a\", srcs = SRCS)\n\nlib(name = \"b\", srcs = [\"b.txt\"])";
        assert_eq!(edit(from, swapped), None);
    }

    #[test]
    fn attribute_edit_of_an_existing_target_stays_narrow() {
        assert_eq!(
            edit("deps = [\":b\"]", "deps = [\":a\"]"),
            Some(vec!["c".to_owned()])
        );
    }

    #[test]
    fn binding_holding_a_macro_call_reaches_the_whole_package() {
        let base = "X = 1\n";
        assert_eq!(edited_targets(base, "X = my_macro(name = \"foo\")\n"), None);
        assert_eq!(
            edited_targets(base, "_ = [cc_test(name = n) for n in NAMES]\n"),
            None
        );
        assert_eq!(
            edited_targets(base, "X = glob([\"*.c\"]) + select({\"//a\": [\"b\"]})\n"),
            Some(BTreeSet::new())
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
