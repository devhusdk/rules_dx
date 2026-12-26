use super::html::to_markdown;
use super::markdown::{body, code, first_sentence, inline, lead};
use super::upstream::{Notes, Override, Upstream};
use super::{ApiError, Options, OptionsError, Rendered, Title, parse, render};
use alloc::collections::BTreeMap;
use documentation_ir::tool::FlagError;
use stardoc_output_proto::stardoc_output::{
    AspectInfo, AttributeInfo, AttributeType, FunctionParamInfo, FunctionParamRole, MacroInfo,
    ModuleExtensionInfo, ModuleExtensionTagClassInfo, ModuleInfo, OriginKey, ProviderFieldInfo,
    ProviderInfo, RuleInfo, StarlarkFunctionInfo,
};

const COMMON: &str = "# Common attributes\n\n## srcs\n\nSources.\n";
const URL: &str = "https://example.invalid/";

fn origin(file: &str) -> Option<OriginKey> {
    Some(OriginKey {
        name: String::new(),
        file: file.to_owned(),
    })
}

fn attribute(name: &str, doc: &str, default: &str) -> AttributeInfo {
    AttributeInfo {
        name: name.to_owned(),
        doc_string: doc.to_owned(),
        r#type: i32::from(AttributeType::LabelList),
        mandatory: default.is_empty(),
        default_value: default.to_owned(),
        ..AttributeInfo::default()
    }
}

fn rule(name: &str, doc: &str, attribute: Vec<AttributeInfo>) -> RuleInfo {
    RuleInfo {
        rule_name: name.to_owned(),
        doc_string: doc.to_owned(),
        attribute,
        origin_key: origin("@rules_dx//c/private:defs.bzl"),
        ..RuleInfo::default()
    }
}

fn param(name: &str, default: &str, role: FunctionParamRole) -> FunctionParamInfo {
    FunctionParamInfo {
        name: name.to_owned(),
        default_value: default.to_owned(),
        mandatory: default.is_empty() && role != FunctionParamRole::ParamRoleKwargs,
        role: i32::from(role),
        ..FunctionParamInfo::default()
    }
}

fn function(name: &str, doc: &str, parameter: Vec<FunctionParamInfo>) -> StarlarkFunctionInfo {
    StarlarkFunctionInfo {
        function_name: name.to_owned(),
        doc_string: doc.to_owned(),
        parameter,
        origin_key: origin("@upstream//c:defs.bzl"),
        ..StarlarkFunctionInfo::default()
    }
}

fn module() -> ModuleInfo {
    ModuleInfo {
        file: "@rules_dx//c:defs.bzl".to_owned(),
        rule_info: vec![rule(
            "c_library",
            "Compiles a|b. Then links.",
            vec![
                attribute("deps", "", "[]"),
                attribute("srcs", "Uses <x> | y.\n\n- one\n- two", ""),
            ],
        )],
        func_info: vec![
            function(
                "c_test",
                "",
                vec![
                    param("name", "", FunctionParamRole::ParamRoleOrdinary),
                    param("size", "\"small\"", FunctionParamRole::ParamRoleKeywordOnly),
                    param("kwargs", "", FunctionParamRole::ParamRoleKwargs),
                ],
            ),
            function(
                "c_select",
                "Picks one.",
                vec![param("srcs", "", FunctionParamRole::ParamRoleOrdinary)],
            ),
        ],
        provider_info: vec![ProviderInfo {
            provider_name: "CInfo".to_owned(),
            field_info: vec![ProviderFieldInfo {
                name: "headers".to_owned(),
                doc_string: "The headers.".to_owned(),
            }],
            ..ProviderInfo::default()
        }],
        ..ModuleInfo::default()
    }
}

fn extensions() -> ModuleInfo {
    ModuleInfo {
        file: "@rules_dx//c:extensions.bzl".to_owned(),
        module_extension_info: vec![ModuleExtensionInfo {
            extension_name: "c".to_owned(),
            tag_class: vec![ModuleExtensionTagClassInfo {
                tag_name: "lock".to_owned(),
                attribute: vec![attribute("srcs", "Lock files.", "")],
                ..ModuleExtensionTagClassInfo::default()
            }],
            ..ModuleExtensionInfo::default()
        }],
        ..ModuleInfo::default()
    }
}

fn titles() -> BTreeMap<String, Title> {
    BTreeMap::from([
        (
            "c".to_owned(),
            Title {
                guide: true,
                text: "C#".to_owned(),
            },
        ),
        (
            "core".to_owned(),
            Title {
                guide: false,
                text: "Shared".to_owned(),
            },
        ),
    ])
}

fn rendered(modules: &[ModuleInfo]) -> Rendered {
    render(modules, &[], &titles(), COMMON, URL, &Upstream::default()).expect("render")
}

fn refusal(modules: &[ModuleInfo], common: &str) -> String {
    render(modules, &[], &titles(), common, URL, &Upstream::default())
        .expect_err("refused")
        .to_string()
}

#[test]
fn the_overview_links_each_kind_and_leaves_empty_groups_out() {
    assert!(
        rendered(&[module(), extensions()]).api.ends_with(
            "\n## Languages\n\n\
             | Language | What you can use |\n| --- | --- |\n\
             | [C#](api/c.md) | [Libraries](api/c.md#libraries) · [Tests](api/c.md#tests) · [Setup](api/c.md#setup) · [Providers](api/c.md#providers) · [Functions](api/c.md#functions) |\n"
        )
    );
}

#[test]
fn a_group_page_lists_what_has_no_summary_outside_the_table() {
    assert_eq!(
        rendered(&[extensions(), module()]).pages["c.md"],
        "# C# rules\n\n\
         Everything you can load from `@rules_dx//c`. New here? Start with the [C# guide](../docs/languages/c.md).\n\n\
         ```python\nload(\"@rules_dx//c:defs.bzl\", \"c_library\", \"c_test\")\n```\n\n\
         ## Libraries {#libraries}\n\n\
         | Rule | What it does |\n| --- | --- |\n\
         | [`c_library`](c/c_library.md) | Compiles a\\|b. |\n\n\
         ## Tests {#tests}\n\n\
         - [`c_test`](c/c_test.md)\n\n\
         ## Set up in MODULE.bazel {#setup}\n\n\
         - [`c`](c/c.md)\n\n\
         ## Providers {#providers}\n\n\
         - [`CInfo`](c/CInfo.md)\n\n\
         ## Functions {#functions}\n\n\
         | Function | What it does |\n| --- | --- |\n\
         | [`c_select`](c/c_select.md) | Picks one. |\n"
    );
}

#[test]
fn a_rule_page_anchors_each_attribute_and_links_the_common_ones() {
    assert_eq!(
        rendered(&[module()]).pages["c/c_library.md"],
        "# c\\_library\n\n\
         Compiles a|b. Then links.\n\n\
         [C# rules](../c.md) · [Guide](../../docs/languages/c.md) · [Source](https://example.invalid/c/private/defs.bzl)\n\n\
         ```python\nload(\"@rules_dx//c:defs.bzl\", \"c_library\")\n\n\
         c_library(\n    srcs,\n    deps = [],\n)\n```\n\n\
         ## Attributes\n\n\
         | Name | Type | Default | Description |\n| --- | --- | --- | --- |\n\
         | <a id=\"srcs\"></a>[`srcs`](../common-attributes.md#srcs) | list of labels | required | Uses \\<x> \\| y. [More](#srcs-details) |\n\n\
         | Name | Type | Default |\n| --- | --- | --- |\n\
         | <a id=\"deps\"></a>`deps` | list of labels | `[]` |\n\n\
         ### `srcs` {#srcs-details}\n\n- one\n- two\n"
    );
}

#[test]
fn a_macro_page_leaves_out_what_is_unknown() {
    assert_eq!(
        rendered(&[module()]).pages["c/c_test.md"],
        "# c\\_test\n\n\
         [C# rules](../c.md) · [Guide](../../docs/languages/c.md)\n\n\
         ```python\nload(\"@rules_dx//c:defs.bzl\", \"c_test\")\n\n\
         c_test(\n    name,\n    size = \"small\",\n    **kwargs,\n)\n```\n\n\
         ## Attributes\n\n\
         | Name | Default |\n| --- | --- |\n\
         | <a id=\"name\"></a>`name` | required |\n\
         | <a id=\"size\"></a>`size` | `\"small\"` |\n\n\
         `c_test` passes other keyword arguments (`**kwargs`) on to the rule it wraps. \
         This page does not list the attributes of that rule. \
         [Common attributes](../common-attributes.md) explains the ones most rules share.\n"
    );
}

fn wrapped(file: &str, rules: Vec<RuleInfo>) -> Result<String, String> {
    let library = ModuleInfo {
        file: file.to_owned(),
        rule_info: rules,
        func_info: vec![function("c_helper", "", Vec::new())],
        ..ModuleInfo::default()
    };
    render(
        &[module()],
        &[library],
        &titles(),
        COMMON,
        URL,
        &Upstream::default(),
    )
    .map(|rendered| rendered.pages["c/c_test.md"].clone())
    .map_err(|error| error.to_string())
}

#[test]
fn a_macro_page_lists_the_attributes_of_the_rule_of_the_same_name() {
    let test = rule(
        "c_test",
        "",
        vec![
            attribute("name", "A unique name.", ""),
            attribute("size", "The size.", ""),
            attribute("srcs", "Test files.", ""),
        ],
    );
    assert_eq!(
        wrapped("@rules_dx//c/private:library.bzl", vec![test]).expect("page"),
        "# c\\_test\n\n\
         [C# rules](../c.md) · [Guide](../../docs/languages/c.md)\n\n\
         ```python\nload(\"@rules_dx//c:defs.bzl\", \"c_test\")\n\n\
         c_test(\n    name,\n    srcs,\n    size = \"small\",\n)\n```\n\n\
         ## Attributes\n\n\
         | Name | Type | Default | Description |\n| --- | --- | --- | --- |\n\
         | <a id=\"name\"></a>`name` | list of labels | required | A unique name. |\n\
         | <a id=\"srcs\"></a>[`srcs`](../common-attributes.md#srcs) | list of labels | required | Test files. |\n\
         | <a id=\"size\"></a>`size` | list of labels | `\"small\"` | The size. |\n"
    );
}

#[test]
fn a_wrapped_rule_without_a_public_macro_that_forwards_to_it_is_refused() {
    for (file, name) in [
        ("@rules_dx//c/private:library.bzl", "c_gone"),
        ("@rules_dx//c/private:library.bzl", "c_library"),
        ("@rules_dx//c/private:library.bzl", "c_select"),
        ("@rules_dx//core/private:library.bzl", "c_test"),
    ] {
        assert_eq!(
            wrapped(file, vec![rule(name, "", Vec::new())]).expect_err("refused"),
            format!("no public macro passes attributes on to '{name}' of '{file}'")
        );
    }
}

fn mapping(
    pairs: &[(&str, &str, &str)],
) -> BTreeMap<String, BTreeMap<String, BTreeMap<String, String>>> {
    let mut mapping: BTreeMap<String, BTreeMap<String, BTreeMap<String, String>>> = BTreeMap::new();
    for (load, name, dx) in pairs {
        let _previous: Option<String> = mapping
            .entry((*load).to_owned())
            .or_default()
            .entry("//c:defs.bzl".to_owned())
            .or_default()
            .insert((*name).to_owned(), (*dx).to_owned());
    }
    mapping
}

fn upstream() -> Upstream {
    Upstream {
        mapping: mapping(&[("@rules_c//c:defs.bzl", "cc_test", "c_test")]),
        module: ModuleInfo {
            rule_info: vec![rule(
                "cc_test",
                "",
                vec![
                    attribute("name", "Upstream name.", ""),
                    attribute("size", "Upstream size.", "\"large\""),
                    attribute("srcs", "<p>Reads <code>a &lt; b</code>.</p>", "[]"),
                    attribute("linker", "Set by the wrapper.", "\"\""),
                    attribute("main", "", ""),
                ],
            )],
            ..ModuleInfo::default()
        },
        notes: Notes {
            not_taken: BTreeMap::from([(
                "//c:defs.bzl".to_owned(),
                BTreeMap::from([("c_test".to_owned(), vec!["linker".to_owned()])]),
            )]),
            ..Notes::default()
        },
    }
}

fn joined(upstream: &Upstream) -> Result<String, String> {
    render(&[module()], &[], &titles(), COMMON, URL, upstream)
        .map(|rendered| rendered.pages["c/c_test.md"].clone())
        .map_err(|error| error.to_string())
}

#[test]
fn a_macro_page_lists_the_upstream_attributes_it_does_not_have_itself() {
    let page = joined(&upstream()).expect("page");
    assert!(
        page.ends_with(
            "| <a id=\"size\"></a>`size` | `\"small\"` |\n\n\
             ## Attributes from rules\\_c {#upstream-attributes}\n\n\
             `c_test` passes these on to `cc_test` in `@rules_c//c:defs.bzl`. \
             It also takes the [attributes that every Bazel rule has](https://bazel.build/reference/be/common-definitions).\n\n\
             | Name | Type | Default | Description |\n| --- | --- | --- | --- |\n\
             | <a id=\"srcs\"></a>[`srcs`](../common-attributes.md#srcs) | list of labels | `[]` | Reads `a < b`. |\n\n\
             | Name | Type | Default |\n| --- | --- | --- |\n\
             | <a id=\"main\"></a>`main` | list of labels | required |\n"
        ),
        "{page}"
    );
}

#[test]
fn an_upstream_symbolic_macro_leaves_out_what_every_rule_has() {
    let mut symbolic = upstream();
    symbolic.module.rule_info.clear();
    symbolic.module.macro_info.push(MacroInfo {
        macro_name: "cc_test".to_owned(),
        attribute: vec![
            attribute("linker", "", "\"\""),
            attribute("main", "", ""),
            AttributeInfo {
                natively_defined: true,
                ..attribute("flaky", "", "None")
            },
        ],
        ..MacroInfo::default()
    });
    let page = joined(&symbolic).expect("page");
    assert!(
        page.contains("`main` | list of labels | required |"),
        "{page}"
    );
    assert!(!page.contains("flaky"), "{page}");
}

#[test]
fn an_attribute_only_one_of_two_upstream_rules_takes_says_so() {
    let mut both = upstream();
    both.mapping = mapping(&[
        ("@rules_c//c:defs.bzl", "cc_test", "c_test"),
        ("@rules_unit//unit:defs.bzl", "unit_test", "c_test"),
    ]);
    both.module.func_info.push(function(
        "unit_test",
        "",
        vec![
            param("srcs", "None", FunctionParamRole::ParamRoleOrdinary),
            param("filter", "\"\"", FunctionParamRole::ParamRoleOrdinary),
        ],
    ));
    both.module.rule_info.push(rule(
        "unit_test_rule",
        "",
        vec![attribute("main", "", ""), attribute("secret", "", "\"\"")],
    ));
    both.notes.also = BTreeMap::from([("unit_test".to_owned(), vec!["unit_test_rule".to_owned()])]);
    both.notes.internal =
        BTreeMap::from([("unit_test_rule".to_owned(), vec!["secret".to_owned()])]);
    let page = joined(&both).expect("page");
    for text in [
        "## Attributes from rules\\_c and rules\\_unit {",
        "on to `cc_test` in `@rules_c//c:defs.bzl` or `unit_test` in `@rules_unit//unit:defs.bzl`.",
        "`filter` | value | `\"\"` | Only for `unit_test`. |\n",
        "| list of labels | `[]` | Reads `a < b`. |\n",
        "`main` | list of labels | required |\n",
    ] {
        assert!(page.contains(text), "{text}\n{page}");
    }
    assert!(!page.contains("secret"), "{page}");
}

#[test]
fn an_upstream_rule_with_two_load_labels_is_named_once() {
    let mut twice = upstream();
    twice.mapping = mapping(&[
        ("@rules_c//c:cc_test.bzl", "cc_test", "c_test"),
        ("@rules_c//c:defs.bzl", "cc_test", "c_test"),
    ]);
    let page = joined(&twice).expect("page");
    assert!(
        page.contains("`c_test` passes these on to `cc_test` in `@rules_c//c:cc_test.bzl`. "),
        "{page}"
    );
}

#[test]
fn stale_upstream_names_are_refused() {
    let stale = |change: fn(&mut Upstream)| {
        let mut changed = upstream();
        change(&mut changed);
        joined(&changed).expect_err("refused")
    };
    let names = |name: &str, others: &[&str]| {
        BTreeMap::from([(
            name.to_owned(),
            others
                .iter()
                .map(|other| (*other).to_owned())
                .collect::<Vec<String>>(),
        )])
    };
    assert_eq!(
        stale(|changed| changed.module.rule_info.clear()),
        "upstream attributes: 'cc_test' is mapped, but upstream_rules.bzl does not export it"
    );
    assert_eq!(
        stale(|changed| changed
            .module
            .rule_info
            .push(rule("cc_old", "", Vec::new()))),
        "upstream attributes: 'cc_old' is exported, but no rule passes attributes on to it"
    );
    assert_eq!(
        stale(|changed| {
            changed.mapping = mapping(&[("@rules_c//c:defs.bzl", "cc_test", "c_gone")]);
        }),
        "upstream attributes: 'c_gone' takes no upstream attributes"
    );
    let mut gone = upstream();
    gone.notes.internal = names("cc_test", &["gone"]);
    assert_eq!(
        joined(&gone).expect_err("refused"),
        "upstream attributes: 'gone' is left out, but the rule does not have it"
    );
    let mut shares = upstream();
    shares.notes.also = names("cc_test", &["cc_gone"]);
    assert_eq!(
        joined(&shares).expect_err("refused"),
        "upstream attributes: 'cc_gone' shares attributes, but is not exported"
    );
}

fn overridden(rule: &str, change: Override) -> Upstream {
    let mut upstream = upstream();
    upstream.notes.overrides = BTreeMap::from([(
        "//c:defs.bzl".to_owned(),
        vec![Override {
            rules: vec![rule.to_owned()],
            ..change
        }],
    )]);
    upstream
}

#[test]
fn an_override_replaces_what_the_macro_changes() {
    let page = joined(&overridden(
        "c_test",
        Override {
            attribute: "main".to_owned(),
            default: Some("True".to_owned()),
            doc: Some("Whether it has a main.".to_owned()),
            required: Some(false),
            type_name: Some("BOOLEAN".to_owned()),
            ..Override::default()
        },
    ))
    .expect("page");
    assert!(
        page.contains("`main` | boolean | `True` | Whether it has a main. |\n"),
        "{page}"
    );
    let noted = joined(&overridden(
        "c_test",
        Override {
            attribute: "srcs".to_owned(),
            note: Some("Takes files.".to_owned()),
            required: Some(true),
            ..Override::default()
        },
    ))
    .expect("page");
    assert!(
        noted.contains("| list of labels | required | Takes files. Reads `a < b`. |\n"),
        "{noted}"
    );
}

#[test]
fn an_override_of_something_that_does_not_exist_is_refused() {
    let refused = |rule: &str, attribute: &str, type_name: Option<&str>| {
        joined(&overridden(
            rule,
            Override {
                attribute: attribute.to_owned(),
                type_name: type_name.map(str::to_owned),
                ..Override::default()
            },
        ))
        .expect_err("refused")
    };
    for attribute in ["gone", "linker", "size"] {
        assert_eq!(
            refused("c_test", attribute, None),
            format!(
                "upstream attributes: '{attribute}' is overridden, but the rule does not take it from upstream"
            )
        );
    }
    assert_eq!(
        refused("c_gone", "main", None),
        "upstream attributes: 'c_gone' takes no upstream attributes"
    );
    assert_eq!(
        refused("c_test", "main", Some("FLAG")),
        "upstream attributes: 'FLAG' is not an attribute type"
    );
}

#[test]
fn a_mapped_rule_that_is_not_wrapped_keeps_the_general_sentence() {
    let mut own = upstream();
    own.module.rule_info.clear();
    own.notes.not_taken.clear();
    let pairs = |name: &str| {
        BTreeMap::from([(
            "//c:defs.bzl".to_owned(),
            BTreeMap::from([(name.to_owned(), "c_test".to_owned())]),
        )])
    };
    own.notes.not_wrapped = pairs("cc_test");
    assert!(
        joined(&own)
            .expect("page")
            .contains("on to the rule it wraps.")
    );
    own.notes.not_wrapped = pairs("cc_gone");
    assert_eq!(
        joined(&own).expect_err("refused"),
        "upstream attributes: 'cc_gone' is listed as not wrapped, but is not mapped"
    );
}

#[test]
fn upstream_html_becomes_markdown() {
    assert_eq!(
        to_markdown(
            "One <a href=\"#x\"><code>x</code></a>.\n<p>Two\n   <em>lines</em>.\n</p>\n<ul>\n  <li>\n    a &lt; b\n  </li>\n  <li><b>c</b></li>\n</ul>\n<pre><code>\n  f(\"&lt;y&gt;\")\n</code></pre>"
        ),
        "One `x`.\n\nTwo\n*lines*.\n\n- a &lt; b\n\n- **c**\n\n```text\n  f(\"<y>\")\n```"
    );
    assert_eq!(
        to_markdown("Like `<code>`, <name> or 1 < 2.\n\n  - a"),
        "Like `<code>`, <name> or 1 < 2.\n\n  - a"
    );
}

#[test]
fn provider_fields_and_extension_tags_have_their_own_tables() {
    let pages = rendered(&[module(), extensions()]).pages;
    assert!(pages["c/CInfo.md"].ends_with(
        "```python\nload(\"@rules_dx//c:defs.bzl\", \"CInfo\")\n```\n\n\
         ## Fields\n\n\
         | Name | Description |\n| --- | --- |\n\
         | <a id=\"headers\"></a>`headers` | The headers. |\n"
    ));
    assert!(pages["c/c.md"].ends_with(
        "```python\nc = use_extension(\"@rules_dx//c:extensions.bzl\", \"c\")\n```\n\n\
         ## `c.lock` {#tag-lock}\n\n\
         | Name | Type | Default | Description |\n| --- | --- | --- | --- |\n\
         | <a id=\"lock.srcs\"></a>`srcs` | list of labels | required | Lock files. |\n"
    ));
}

#[test]
fn allowed_values_follow_the_description_or_stand_in_for_it() {
    let choice = |name: &str, doc: &str| AttributeInfo {
        values: vec!["\"\"".to_owned(), "\"a|b\"".to_owned()],
        ..attribute(name, doc, "\"\"")
    };
    let mut choices = module();
    choices.rule_info.push(rule(
        "c_format",
        "",
        vec![choice("mode", "The mode."), choice("style", "")],
    ));
    let page = &rendered(&[choices]).pages["c/c_format.md"];
    for row in [
        "`mode` | list of labels | `\"\"` | The mode. Allowed values: `\"\"`, `\"a\\|b\"`. |\n",
        "`style` | list of labels | `\"\"` | Allowed values: `\"\"`, `\"a\\|b\"`. |\n",
    ] {
        assert!(page.contains(row), "{row}\n{page}");
    }
}

#[test]
fn the_sidebar_nests_symbols_under_their_group() {
    assert_eq!(
        rendered(&[extensions(), module()]).summary,
        "- [API](api.md)\n    \
         - [Common attributes](api/common-attributes.md)\n    \
         - [C# rules](api/c.md)\n        \
         - [c\\_library](api/c/c_library.md)\n        \
         - [c\\_test](api/c/c_test.md)\n        \
         - [c](api/c/c.md)\n        \
         - [CInfo](api/c/CInfo.md)\n        \
         - [c\\_select](api/c/c_select.md)\n"
    );
}

#[test]
fn pages_that_differ_only_in_case_are_refused() {
    let mut twice = module();
    twice.rule_info.push(rule("C_Library", "", Vec::new()));
    assert_eq!(
        refusal(&[twice], COMMON),
        "pages 'c/c_library.md' and 'c/C_Library.md' have the same name on a file system that ignores case"
    );
}

#[test]
fn what_the_reference_cannot_show_is_refused() {
    let mut aspect = module();
    aspect.aspect_info.push(AspectInfo {
        aspect_name: "c_aspect".to_owned(),
        ..AspectInfo::default()
    });
    assert_eq!(
        refusal(&[aspect], COMMON),
        "the API reference cannot show 'c_aspect' of '@rules_dx//c:defs.bzl'"
    );
    let mut untitled = module();
    untitled.file = "@rules_dx//zig:defs.bzl".to_owned();
    assert_eq!(
        refusal(&[untitled], COMMON),
        "'zig' has public Starlark but no title; add it to the starlark_api target"
    );
    let mut outside = module();
    outside.file = "@upstream//c:defs.bzl".to_owned();
    assert_eq!(
        refusal(&[outside], COMMON),
        "'@upstream//c:defs.bzl' is not in a directory of @rules_dx"
    );
}

#[test]
fn a_common_attribute_no_rule_has_is_refused() {
    let page = format!("{COMMON}\n## headers\n\nHeaders.\n");
    assert!(matches!(
        render(&[module()], &[], &titles(), &page, URL, &Upstream::default()),
        Err(ApiError::UnusedCommon { name }) if name == "headers"
    ));
}

#[test]
fn prose_is_escaped_outside_code() {
    assert_eq!(inline("a <b> `<c>` ``d`<``"), "a \\<b> `<c>` ``d`<``");
    assert_eq!(inline("open ` <"), "open ` \\<");
    assert_eq!(
        inline("[a `b`](/docs/x.md) [c](https://example.invalid)"),
        "a `b` [c](https://example.invalid)"
    );
    assert_eq!(
        body("<a>\n```\n<b>\n```\n<c>"),
        "\\<a>\n```\n<b>\n```\n\\<c>"
    );
    assert_eq!(code("a`b"), "``a`b``");
    assert_eq!(code("`a"), "`` `a ``");
}

#[test]
fn the_lead_ends_where_another_block_starts() {
    assert_eq!(
        lead("\nOne\ntwo:\n- a\n- b"),
        ("One two:".to_owned(), "- a\n- b".to_owned())
    );
    assert_eq!(lead(""), (String::new(), String::new()));
}

#[test]
fn a_sentence_does_not_end_in_code_or_an_abbreviation() {
    assert_eq!(
        first_sentence("Runs `a. b` once. Then"),
        "Runs `a. b` once."
    );
    assert_eq!(
        first_sentence("Groups (e.g. x) it. y"),
        "Groups (e.g. x) it."
    );
    assert_eq!(first_sentence("Reads a.b"), "Reads a.b");
}

#[test]
fn options_name_the_guides_and_the_other_areas() {
    let args =
        |list: &[&str]| -> Vec<String> { list.iter().map(|arg| (*arg).to_owned()).collect() };
    let files = [
        "--common",
        "c",
        "--source-url",
        "u",
        "--summary",
        "s",
        "--api",
        "a",
        "--api-tree",
        "t",
        "--upstream",
        "r",
        "--upstream-map",
        "j",
        "--upstream-notes",
        "n",
        "--wrapped",
        "w",
    ];
    let titled = ["--module", "m", "--guide", "c=C#", "--group", "core=Shared"];
    assert_eq!(
        parse(&args(&[titled.as_slice(), files.as_slice()].concat())).expect("options"),
        Options {
            api: "a".to_owned(),
            api_tree: "t".to_owned(),
            common: "c".to_owned(),
            groups: titles(),
            modules: vec!["m".to_owned()],
            source_url: "u".to_owned(),
            summary: "s".to_owned(),
            upstream: "r".to_owned(),
            upstream_map: "j".to_owned(),
            upstream_notes: "n".to_owned(),
            wrapped: vec!["w".to_owned()],
        }
    );
    assert!(matches!(
        parse(&args(&files)),
        Err(OptionsError::Flag(FlagError::Required { flag })) if flag == "--module"
    ));
    assert!(matches!(
        parse(&args(&["--module", "m", "--guide", "c"])),
        Err(OptionsError::Title { flag: "--guide", value }) if value == "c"
    ));
}
