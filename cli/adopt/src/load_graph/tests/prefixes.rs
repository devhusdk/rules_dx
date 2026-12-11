use super::support::{aspect, extension, global, impact};
use crate::load_graph::prefixes::{computed_matches, computed_prefixes};
use crate::load_graph::tokens::string_literals;
use alloc::collections::BTreeSet;
use dx_test_scratch::write;
use std::path::Path;

#[test]
fn computed_prefixes_keep_only_the_literal_leading_part() {
    let prefixes = |text| computed_prefixes(text).into_iter().collect::<Vec<_>>();
    for text in [
        "x = \"@trim.tool//tool:files\"\ny = Label(\"@r//x\")\n",
        "x = \"//q:own\" % ()\nif a.startswith(\"@\"):\n",
        "args.use_param_file(\"@%s\", use_always = True)\n",
        "x = \"@r//x:%s\" % n\n",
    ] {
        assert_eq!(prefixes(text), Vec::<String>::new(), "{text}");
    }
    assert_eq!(prefixes("X = \"//a:b\"\nLabel(X)\n"), Vec::<String>::new());
    assert_eq!(prefixes("\"@dx_go__{platform}//:t\""), ["dx_go__"]);
    assert_eq!(prefixes("\"@dx_x_%s//:t\" % p"), ["dx_x_"]);
    for text in [
        "Label(\"@%s//x\" % name)",
        "\"@\" + name + \"//x\"",
        "\"@{x}//x\".format(x = name)",
        "Label(target)",
        "X = \"//a:b\"\nX = other\nLabel(X)",
        "X = \"//a:b\"\nX += \"c\"\nLabel(X)",
        "Label(X + y)",
        "'@' + name",
    ] {
        assert_eq!(prefixes(text), [""], "{text}");
    }
}

#[test]
fn computed_matching_is_conservative_about_canonical_names() {
    let imports: BTreeSet<String> = ["dx_go_linux".to_owned()].into();
    let matches = |prefix: &str| computed_matches(&[prefix.to_owned()].into(), &imports);
    assert!(matches("dx_go_"));
    assert!(matches(""));
    assert!(matches("+dx_go+"));
    assert!(matches("dx~go"));
    assert!(!matches("dx_py_"));
}

fn prefix_workspace(root: &Path, aspect_text: &str) {
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\n\
go = use_extension(\"//e:go.bzl\", \"go\")\nuse_repo(go, \"dx_go_linux\", \"dx_go_mac\")\n\
gold = use_extension(\"//e:gold.bzl\", \"gold\")\nuse_repo(gold, \"dx_go_old\")\n\
py = use_extension(\"//e:py.bzl\", \"py\")\nuse_repo(py, \"dx_py_linux\")\n",
    )
    .unwrap();
    for name in ["go", "gold", "py"] {
        write(root, &format!("e/{name}.bzl"), "X = 1\n").unwrap();
    }
    write(root, "q/aspect.bzl", aspect_text).unwrap();
}

fn widened_by(root: &Path, name: &str) -> bool {
    let changed = format!("e/{name}.bzl");
    let widened = aspect(
        &format!("aspects use repos of module extension {name}"),
        &["//q:aspect.bzl%lint"],
        &[name],
        &[],
    );
    impact(root, &[&changed], &["//q:aspect.bzl%lint"])
        .iter()
        .any(|entry| entry.1 == widened)
}

#[test]
fn computed_labels_select_extensions_by_literal_prefix() {
    let cases: [(&str, &str, &[&str]); 3] = [
        ("one", "Label(\"@dx_py_%s//:t\" % p)", &["py"]),
        ("two", "Label(\"@dx_go_{}//:t\".format(p))", &["go", "gold"]),
        (
            "empty",
            "Label(\"@\" + p + \"//:t\")",
            &["go", "gold", "py"],
        ),
    ];
    for (case, label, widened) in cases {
        let scratch = dx_test_scratch::scratch("dx-ext-prefix-").unwrap();
        let root = scratch.path();
        prefix_workspace(
            root,
            &format!("def t(p):\n    return {label}\nlint = aspect(attrs = {{}})\n"),
        );
        for name in ["go", "gold", "py"] {
            assert_eq!(
                widened_by(root, name),
                widened.contains(&name),
                "{case} {name}"
            );
        }
    }
}

#[test]
fn a_closure_loading_our_repos_widens_but_a_third_party_one_does_not() {
    for (load, widens) in [
        ("@rules_dx//q:helper.bzl", true),
        ("@dx_py_linux//:helper.bzl", true),
        ("@@+nobody+repo//q:helper.bzl", true),
        ("@@~nobody~repo//q:helper.bzl", true),
        ("@third_party//q:helper.bzl", false),
    ] {
        let scratch = dx_test_scratch::scratch("dx-ext-prefix-load-").unwrap();
        let root = scratch.path();
        prefix_workspace(
            root,
            &format!("load(\"{load}\", \"t\")\nlint = aspect(attrs = {{}})\n"),
        );
        for name in ["go", "gold", "py"] {
            assert_eq!(widened_by(root, name), widens, "{load} {name}");
        }
    }
}

#[test]
fn computed_prefixes_of_bazelrc_aspects_make_matching_extensions_global() {
    let scratch = dx_test_scratch::scratch("dx-ext-prefix-bazelrc-").unwrap();
    let root = scratch.path();
    prefix_workspace(
        root,
        "def t(p):\n    return Label(\"@dx_py_%s//:t\" % p)\nlint = aspect(attrs = {})\n",
    );
    write(root, ".bazelrc", "build --aspects=//q:aspect.bzl%lint\n").unwrap();
    assert_eq!(
        impact(root, &["e/py.bzl"], &[]),
        [global("e/py.bzl", "module extension input")]
    );
    assert_eq!(
        impact(root, &["e/go.bzl"], &[]),
        [extension("e/go.bzl", &["go"], &[])]
    );
}

#[test]
fn bazelrc_aspects_loading_our_repos_make_every_extension_global() {
    let scratch = dx_test_scratch::scratch("dx-ext-bazelrc-ours-").unwrap();
    let root = scratch.path();
    prefix_workspace(
        root,
        "load(\"@rules_dx//q:helper.bzl\", \"t\")\nlint = aspect(attrs = {})\n",
    );
    write(root, ".bazelrc", "build --aspects=//q:aspect.bzl%lint\n").unwrap();
    for name in ["go", "gold", "py"] {
        let changed = format!("e/{name}.bzl");
        assert_eq!(
            impact(root, &[&changed], &[]),
            [global(&changed, "module extension input")]
        );
    }
    write(
        root,
        "q/aspect.bzl",
        "load(\"@third_party//q:helper.bzl\", \"t\")\nlint = aspect(attrs = {})\n",
    )
    .unwrap();
    assert_eq!(
        impact(root, &["e/go.bzl"], &[]),
        [extension("e/go.bzl", &["go"], &[])]
    );
}

#[test]
fn comments_and_unterminated_single_quotes_hide_no_literals() {
    assert_eq!(string_literals("# \"@dx_%s\"\nx = 1\n"), Vec::<&str>::new());
    assert_eq!(computed_prefixes("# \"@dx_%s\"\nx = 1\n"), BTreeSet::new());
    assert_eq!(
        string_literals("x = 'abc\ny = \"@dx_%s//:t\"\nz = 'q'\n"),
        ["@dx_%s//:t", "q"]
    );
}

#[test]
fn a_name_rebound_below_the_top_level_is_not_a_literal() {
    let constant = "X = \"//a:b\"\n";
    for (tail, literal) in [
        ("ok = X == \"y\"\nLabel(X)\n", true),
        ("Label(X)\n[X] = g()", false),
        (
            "def f():\r\n    a, X, \\\r\n        b = g()\r\n    return Label(X)\r\n",
            false,
        ),
        (
            "def _impl(ctx):\n    args = ctx.actions.args()\n    fs = [args.use_param_file(\"@%s\"), lambda a,\n          X, b: Label(X)]\n",
            false,
        ),
        (
            "def _impl(ctx):\n    ctx.actions.args().use_param_file(\"@%s\")\n    return Label(X)\n",
            true,
        ),
        ("fs = [f(a))), lambda a,\n      X, b: Label(X)]\n", false),
        ("ys = [Label(X) for (a,\n      X) in xs]\n", false),
        (
            "def f(xs):\n    for (a,\n         X) in xs:\n        Label(X)\n",
            false,
        ),
        (
            "def f(xs):\n    for a, \\\n         X, b in xs:\n        Label(X)\n",
            false,
        ),
        ("g = f(lambda a,\n      X, b: Label(X))\n", false),
        ("g = lambda a, \\\n    X, b: Label(X)\n", false),
        (
            "def f():\n    a, X, \\\n        b = g()\n    return Label(X)\n",
            false,
        ),
        (
            "def f(c):\n    if c: a, X, \\\n  b = g()\n    return Label(X)\n",
            false,
        ),
        ("def f():\n    X, \\\n  = g()\n    return Label(X)\n", false),
        ("def f(d):\n    d[X] += 1\n    return Label(X)\n", false),
        ("Label(X); y = 1\n", true),
        ("if (X): y = 1\nLabel(X)\n", true),
        ("def f(X):\n    return Label(X)\n", false),
        ("g = lambda X, a: Label(X)\n", false),
        ("for X, a in xs:\n    pass\nLabel(X)\n", false),
        ("def f():\n    a, X = g()\n    return Label(X)\n", false),
        ("def f():\n    [X] = g()\n    return Label(X)\n", false),
        ("def f(c):\n    if c: X = g()\n    return Label(X)\n", false),
        ("def f(): X = g(); return Label(X)\n", false),
        ("def f(a = \")\", X = None):\n    return Label(X)\n", false),
        ("g = lambda a = {\"k\": 1}, X = None: Label(X)\n", false),
        ("def f():\n    X += 1\n    return Label(X)\n", false),
        ("load(\"//a:b.bzl\", X = \"Y\")\nLabel(X)\n", false),
        ("Label(X)\n", true),
        (
            "r = rule(\n    attrs = {\n        \"t\": attr.label(\n            default = Label(X),\n        ),\n    },\n)\n",
            true,
        ),
        ("def f(a, X = None, *rest):\n    return Label(X)\n", false),
        (
            "def f(\n    a,\n    X = None,\n):\n    return Label(X)\n",
            false,
        ),
        ("def f(a = struct(), X = None): return Label(X)\n", false),
        ("g = lambda X: Label(X)\n", false),
        ("for X in xs:\n    Label(X)\n", false),
        ("ys = [Label(X) for X in xs]\n", false),
        ("def f():\n    X = y\n    return Label(X)\n", false),
    ] {
        let expected: &[&str] = if literal { &[] } else { &[""] };
        assert_eq!(
            computed_prefixes(&format!("{constant}{tail}"))
                .into_iter()
                .collect::<Vec<_>>(),
            expected,
            "{tail}"
        );
    }
}

#[test]
fn string_literals_skip_quotes_inside_other_literals_and_comments() {
    let source = "Q = '\"'\nR = \"\\\"\"  # a \" stray\nS = \"\"\"x\"y\"\"\"\nT = \"@dx_%s//:t\"\n";
    assert_eq!(
        string_literals(source),
        ["\"", "\\\"", "x\"y", "@dx_%s//:t"]
    );
    assert_eq!(
        computed_prefixes(&format!("{source}Label(n)"))
            .into_iter()
            .collect::<Vec<_>>(),
        ["", "dx_"]
    );
}
