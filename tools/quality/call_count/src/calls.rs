use alloc::collections::BTreeSet;
use core::ops::Range;

use starlark_syntax::codemap::Span;
use starlark_syntax::syntax::ast::{ArgumentP, AstExpr, AstLiteral, AstStmt, BinOp, ExprP, StmtP};
use starlark_syntax::syntax::{AstModule, Dialect};

const SOURCE_ARGS: [&str; 5] = ["crate", "hdrs", "main", "src", "srcs"];

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Call {
    pub function: String,
    pub name: Option<String>,
    pub sources: BTreeSet<String>,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct BuildFile {
    pub calls: Vec<Call>,
    pub without_calls: String,
}

pub(crate) fn read(path: &str, text: &str) -> Result<BuildFile, String> {
    let ast = AstModule::parse(path, text.to_owned(), &Dialect::Extended)
        .map_err(|error| error.to_string())?;
    let mut calls = Vec::new();
    let mut without_calls = String::new();
    let mut rest = 0;
    for (span, call) in statements(ast.statement())
        .iter()
        .filter_map(|statement| read_statement(text, statement))
    {
        if call.function != "package" {
            without_calls.push_str(text.get(rest..span.start).unwrap_or_default());
            rest = span.end;
        }
        calls.push(call);
    }
    without_calls.push_str(text.get(rest..).unwrap_or_default());
    Ok(BuildFile {
        calls,
        without_calls,
    })
}

fn statements(module: &AstStmt) -> &[AstStmt] {
    if let StmtP::Statements(ref items) = module.node {
        items
    } else {
        core::slice::from_ref(module)
    }
}

fn read_statement(text: &str, statement: &AstStmt) -> Option<(Range<usize>, Call)> {
    if let StmtP::Expression(ref expr) = statement.node {
        Some((range(expr.span), read_call(text, expr)?))
    } else {
        None
    }
}

fn read_call(text: &str, expr: &AstExpr) -> Option<Call> {
    if let ExprP::Call(ref function, ref args) = expr.node {
        let mut call = Call {
            function: source(text, function),
            name: None,
            sources: BTreeSet::new(),
        };
        for arg in &args.args {
            if let ArgumentP::Named(ref key, ref value) = arg.node {
                if key.node == "name" {
                    call.name = Some(value_text(text, value));
                } else if SOURCE_ARGS.contains(&key.node.as_str()) {
                    call.sources.extend(items(text, value));
                }
            }
        }
        return Some(call);
    }
    if let ExprP::ListComprehension(ref item, ..) = expr.node {
        return read_call(text, item);
    }
    if let ExprP::List(ref items) | ExprP::Tuple(ref items) = expr.node {
        return items.iter().find_map(|item| read_call(text, item));
    }
    if let ExprP::If(ref parts) = expr.node {
        return read_call(text, &parts.1).or_else(|| read_call(text, &parts.2));
    }
    None
}

fn items(text: &str, value: &AstExpr) -> Vec<String> {
    if let ExprP::List(ref items) = value.node {
        return items.iter().map(|item| value_text(text, item)).collect();
    }
    let parts: Vec<&AstExpr> = if let ExprP::Op(ref left, BinOp::Add, ref right) = value.node {
        vec![left, right]
    } else if let ExprP::Call(_, ref args) = value.node {
        args.args.iter().map(|arg| arg.node.expr()).collect()
    } else if let ExprP::Dict(ref entries) = value.node {
        entries.iter().map(|(_, files)| files).collect()
    } else {
        return vec![value_text(text, value)];
    };
    parts
        .into_iter()
        .flat_map(|part| items(text, part))
        .collect()
}

fn value_text(text: &str, value: &AstExpr) -> String {
    if let ExprP::Literal(AstLiteral::String(ref literal)) = value.node {
        literal.node.clone()
    } else {
        source(text, value)
    }
}

fn source(text: &str, expr: &AstExpr) -> String {
    text.get(range(expr.span)).unwrap_or_default().to_owned()
}

fn range(span: Span) -> Range<usize> {
    offset(span.begin().get())..offset(span.end().get())
}

fn offset<T: TryInto<usize>>(value: T) -> usize {
    value.try_into().unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests {
    use super::{BuildFile, Call, read};
    use alloc::collections::BTreeSet;

    fn call(function: &str, name: Option<&str>) -> Call {
        Call {
            function: function.to_owned(),
            name: name.map(str::to_owned),
            sources: BTreeSet::new(),
        }
    }

    fn call_with(function: &str, name: &str, sources: &[&str]) -> Call {
        Call {
            sources: sources.iter().map(|&source| source.to_owned()).collect(),
            ..call(function, Some(name))
        }
    }

    #[test]
    fn a_top_level_call_is_counted_once_and_removed_but_a_package_stays() {
        for (text, calls, without_calls) in [
            ("", vec![], ""),
            (
                "load(\":a.bzl\", \"a\")\nN = f(name = \"n\")\n",
                vec![],
                "load(\":a.bzl\", \"a\")\nN = f(name = \"n\")\n",
            ),
            (
                "\"\"\"Text.\"\"\"\na(name = \"x\")\n",
                vec![call("a", Some("x"))],
                "\"\"\"Text.\"\"\"\n\n",
            ),
            (
                "# gazelle:lang go\na(\n    srcs = [b(\"é\")],  # c\n    name = \"x\",\n)  # d\n# e\n",
                vec![call_with("a", "x", &["b(\"é\")"])],
                "# gazelle:lang go\n  # d\n# e\n",
            ),
            (
                "package(features = [\"f\"])\nexports_files([\"f\"])\nnative.a(name = N + \"x\")\n",
                vec![
                    call("package", None),
                    call("exports_files", None),
                    call("native.a", Some("N + \"x\"")),
                ],
                "package(features = [\"f\"])\n\n\n",
            ),
            (
                "[a(name = n) for n in N]\n[(a(name = n), b(name = n)) for n in N if n]\n[[c(n) for n in m] for m in N]\n",
                vec![call("a", Some("n")), call("a", Some("n")), call("c", None)],
                "\n\n\n",
            ),
            (
                "a(name = \"x\", srcs = [\"b.rs\", \"a.rs\"], crate = \":c\", deps = [\"d\"])\n",
                vec![call_with("a", "x", &[":c", "a.rs", "b.rs"])],
                "\n",
            ),
            (
                "a(name = \"x\", srcs = [\"a.rs\"] + on_unix([\"b.rs\"]) + select({\"//c\": [\"d.rs\"]}) + E)\n",
                vec![call_with("a", "x", &["E", "a.rs", "b.rs", "d.rs"])],
                "\n",
            ),
            (
                "a(name = \"x\") if N else None\n",
                vec![call("a", Some("x"))],
                "\n",
            ),
        ] {
            assert_eq!(
                read("BUILD.bazel", text),
                Ok(BuildFile {
                    calls,
                    without_calls: without_calls.to_owned(),
                }),
                "{text}"
            );
        }
    }

    #[test]
    fn a_file_that_does_not_parse_is_named() {
        let error = read("a/BUILD.bazel", "a(").unwrap_err();
        assert!(error.contains("a/BUILD.bazel"), "{error}");
    }
}
