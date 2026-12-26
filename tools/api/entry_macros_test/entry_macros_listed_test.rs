#[cfg(test)]
mod tests {
    use dx_starlark_source::{parse, resolve_load, statements};
    use starlark_syntax::syntax::ast::{
        AssignTargetP, AstParameter, AstStmt, ExprP, ParameterP, StmtP,
    };
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::path::Path;

    const NOT_ENTRY_POINTS: [&str; 2] = ["extensions.bzl", "repositories.bzl"];

    type Texts = BTreeMap<String, String>;

    fn texts(var: &str) -> Texts {
        let path = dx_testing::env_file(var);
        let text =
            fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        serde_json::from_str(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    }

    fn passes_min_os_on(params: &[AstParameter]) -> bool {
        let named = |param: &AstParameter| {
            param
                .node
                .ident()
                .is_some_and(|ident| ident.node.ident == "min_os")
        };
        !params.iter().any(named)
            && params
                .iter()
                .any(|param| matches!(param.node, ParameterP::KwArgs(..)))
    }

    fn is_macro(sources: &Texts, file: &str, name: &str) -> bool {
        let Some(text) = sources.get(file) else {
            return false;
        };
        let module = parse(file, text).unwrap_or_else(|error| panic!("{error}"));
        statements(module.statement())
            .into_iter()
            .any(|stmt| match stmt.node {
                StmtP::Def(ref def) => def.name.node.ident == name && passes_min_os_on(&def.params),
                StmtP::Assign(ref assign) => {
                    let ExprP::Identifier(ref other) = assign.rhs.node else {
                        return false;
                    };
                    assigned(stmt) == Some(name) && is_macro(sources, file, &other.node.ident)
                }
                StmtP::Load(ref load) => load.args.iter().any(|arg| {
                    arg.local.node.ident == name
                        && resolve_load(&load.module.node, file)
                            .is_some_and(|path| is_macro(sources, &path, &arg.their.node))
                }),
                _ => false,
            })
    }

    fn assigned(stmt: &AstStmt) -> Option<&str> {
        match stmt.node {
            StmtP::Def(ref def) => Some(&def.name.node.ident),
            StmtP::Assign(ref assign) => match assign.lhs.node {
                AssignTargetP::Identifier(ref ident) => Some(&ident.node.ident),
                _ => None,
            },
            _ => None,
        }
    }

    fn exported(file: &str, text: &str) -> Vec<String> {
        let module = parse(file, text).unwrap_or_else(|error| panic!("{error}"));
        statements(module.statement())
            .into_iter()
            .filter_map(assigned)
            .filter(|name| name.starts_with(|first: char| first.is_ascii_lowercase()))
            .map(ToOwned::to_owned)
            .collect()
    }

    fn unlisted(sources: &Texts, files: &Texts, listed: &BTreeSet<&str>) -> Vec<String> {
        sources
            .iter()
            .filter(|&(path, _)| {
                path.split_once('/').is_some_and(|(lang, file)| {
                    files.contains_key(&format!("{lang}/lang.json"))
                        && !file.contains('/')
                        && Path::new(file).extension().is_some_and(|ext| ext == "bzl")
                        && !NOT_ENTRY_POINTS.contains(&file)
                })
            })
            .flat_map(|(path, text)| {
                exported(path, text)
                    .into_iter()
                    .map(move |name| (path, name))
            })
            .filter(|&(path, ref name)| {
                !listed.contains(name.as_str()) && is_macro(sources, path, name)
            })
            .map(|(path, name)| format!("{path}: {name}"))
            .collect()
    }

    #[test]
    fn every_entry_macro_is_in_the_table() {
        let table = dx_testing::env_text("DX_ENTRY_MACROS");
        let found = unlisted(
            &texts("DX_SOURCES_JSON"),
            &texts("DX_FILES_JSON"),
            &table.split_whitespace().collect(),
        );
        assert!(
            found.is_empty(),
            "add these macros to ENTRY_MACROS in tools/api/entry_macros_test/entry_macros_tests.bzl, with _takes when the public rule has PLATFORMS_ATTRS and with _refuses when it does not:\n{}",
            found.join("\n")
        );
    }

    #[test]
    fn macros_are_found_through_names_and_loads() {
        let sources: Texts = [
            (
                "a/defs.bzl",
                "load(\"@up//:defs.bzl\", _foreign = \"foreign\")\nload(\"//a/private:defs.bzl\", _lib = \"lib\", _listed = \"listed\", _plain = \"plain\")\nforeign = _foreign\nlib = _lib\nlisted = _listed\nplain = _plain\nBUNDLE = _lib\n",
            ),
            (
                "a/private/defs.bzl",
                "a_rule = rule()\n\ndef _lib(name, **kwargs):\n    a_rule(name = name, **kwargs)\n\nlib = _lib\n\ndef listed(name, **kwargs):\n    a_rule(name = name, **kwargs)\n\ndef plain(name):\n    a_rule(name = name)\n",
            ),
            (
                "a/more.bzl",
                "def app(name, min_os = {}, **kwargs):\n    pass\n\ndef here(name, *, srcs, **kwargs):\n    pass\n",
            ),
            ("a/extensions.bzl", "def ext(name, **kwargs):\n    pass\n"),
            ("a/BUILD.bazel", "lib(name = \"a\")\n"),
            ("tools/defs.bzl", "def tool(name, **kwargs):\n    pass\n"),
        ]
        .map(|(path, text)| (path.to_owned(), text.to_owned()))
        .into();
        let files = Texts::from([("a/lang.json".to_owned(), "{}".to_owned())]);
        assert_eq!(
            unlisted(&sources, &files, &BTreeSet::from(["listed"])),
            ["a/defs.bzl: lib", "a/more.bzl: here"]
        );
    }
}
