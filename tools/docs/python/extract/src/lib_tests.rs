use super::*;
use serde_json::json;

const GOOGLE: &str = include_str!("../testdata/mylib.google.json");
const NUMPY: &str = include_str!("../testdata/npy.numpy.json");
const PREFIX: &str = "python:mylib:";

fn google() -> DocIr {
    convert(GOOGLE, "mylib").unwrap()
}

fn symbol<'shard>(shard: &'shard DocIr, qualified: &str) -> &'shard Symbol {
    let prefix = format!("python:{}:", shard.package);
    let id = format!("{prefix}{qualified}");
    shard
        .symbols
        .iter()
        .find(|sym| sym.id == id)
        .unwrap_or_else(|| panic!("{id} is missing: {:?}", ids(shard)))
}

fn ids(shard: &DocIr) -> Vec<&str> {
    shard.symbols.iter().map(|sym| sym.id.as_str()).collect()
}

fn incomplete(symbol: &Symbol) -> String {
    symbol
        .extensions
        .iter()
        .find(|ext| ext.key == KEY_INCOMPLETE)
        .map(|ext| String::from_utf8(ext.value.clone()).unwrap())
        .unwrap_or_default()
}

fn edited(edit: impl FnOnce(&mut Value)) -> String {
    let mut document: Value = serde_json::from_str(GOOGLE).unwrap();
    edit(&mut document);
    document.to_string()
}

#[test]
fn ids_are_sorted_and_private_names_are_absent() {
    let shard = google();
    let all = ids(&shard);
    let mut sorted = all.clone();
    sorted.sort_unstable();
    assert_eq!(all, sorted);
    assert_eq!(
        all,
        vec![
            "python:mylib:Alias",
            "python:mylib:Color",
            "python:mylib:Color.GREEN",
            "python:mylib:Color.RED",
            "python:mylib:Helper",
            "python:mylib:LIMIT",
            "python:mylib:Shape",
            "python:mylib:Shape.grow",
            "python:mylib:Shape.label",
            "python:mylib:Shape.scale",
            "python:mylib:__init__",
            "python:mylib:area",
            "python:mylib:shapes",
            "python:mylib:shapes.Circle",
            "python:mylib:shapes.Circle.load",
            "python:mylib:shapes.Circle.unit",
            "python:mylib:shapes.helper",
        ]
    );
}

#[test]
fn kinds_cover_every_shape() {
    let shard = google();
    let kind = |name: &str| symbol(&shard, name).kind;
    assert_eq!(kind("__init__"), i32::from(SymbolKind::Module));
    assert_eq!(kind("shapes"), i32::from(SymbolKind::Module));
    assert_eq!(kind("Shape"), i32::from(SymbolKind::Class));
    assert_eq!(kind("Color"), i32::from(SymbolKind::Enum));
    assert_eq!(kind("Color.RED"), i32::from(SymbolKind::EnumVariant));
    assert_eq!(kind("area"), i32::from(SymbolKind::Function));
    assert_eq!(kind("Shape.grow"), i32::from(SymbolKind::Method));
    assert_eq!(kind("Shape.label"), i32::from(SymbolKind::Property));
    assert_eq!(kind("Shape.scale"), i32::from(SymbolKind::Field));
    assert_eq!(kind("LIMIT"), i32::from(SymbolKind::Constant));
    assert_eq!(kind("Alias"), i32::from(SymbolKind::TypeAlias));
}

#[test]
fn signatures_render_parameters_returns_and_bases() {
    let shard = google();
    let sig = |name: &str| symbol(&shard, name).signature_text.clone();
    assert_eq!(sig("area"), "def area(width: int, height: int = 1) -> int");
    assert_eq!(sig("Shape"), "class Shape(Helper)");
    assert_eq!(sig("Shape.grow"), "def grow(factor: float = 2.0) -> Shape");
    assert_eq!(sig("Shape.label"), "label: str");
    assert_eq!(sig("Shape.scale"), "scale: float = 1.0");
    assert_eq!(sig("LIMIT"), "LIMIT: int = 10");
    assert_eq!(sig("Alias"), "type Alias = list[int]");
    assert_eq!(sig("Color.RED"), "RED = 1");
    assert_eq!(
        sig("shapes.Circle.load"),
        "async def load(path: str, /, *names: str, strict: bool = False, **extra: int) -> Circle"
    );
    assert_eq!(sig("shapes.Circle.unit"), "def unit() -> Circle");
}

#[test]
fn docs_params_returns_and_examples_come_from_sections() {
    let shard = google();
    let grow = symbol(&shard, "Shape.grow");
    assert_eq!(grow.doc_markdown, "Grow it.");
    assert_eq!(grow.params.len(), 1);
    assert_eq!(grow.params[0].name, "factor");
    assert_eq!(grow.params[0].r#type, "float");
    assert_eq!(grow.params[0].doc, "The multiplier.");
    let returns = grow.returns.as_ref().unwrap();
    assert_eq!(
        (returns.r#type.as_str(), returns.doc.as_str()),
        ("Shape", "The grown shape.")
    );
    assert_eq!(grow.examples, vec![">>> Shape(\"a\").grow()"]);
    assert_eq!(incomplete(grow), "");
    let class = symbol(&shard, "Shape");
    assert_eq!(class.params[0].name, "name");
    assert_eq!(class.params[1].name, "sides");
    assert_eq!(class.params[0].doc, "The shape name.");
}

#[test]
fn numpy_docstyle_supplies_types_and_docs() {
    let shard = convert(NUMPY, "npy").unwrap();
    let scale = symbol(&shard, "scale");
    assert_eq!(scale.signature_text, "def scale(values, factor=2)");
    assert_eq!(scale.params[0].r#type, "list of int");
    assert_eq!(scale.params[1].doc, "The factor.");
    assert_eq!(scale.returns.as_ref().unwrap().r#type, "list of int");
    assert_eq!(incomplete(scale), "");
}

#[test]
fn reexports_use_the_public_definition_as_canonical() {
    let shard = google();
    let circle = symbol(&shard, "shapes.Circle");
    let relations = circle.relations.as_ref().unwrap();
    assert_eq!(relations.reexported_as, vec![format!("{PREFIX}Circle")]);
    assert_eq!(relations.member_of, vec![format!("{PREFIX}shapes")]);
    assert_eq!(circle.display_name, "mylib.shapes.Circle");
}

#[test]
fn reexports_of_private_definitions_use_the_first_public_path() {
    let shard = google();
    let area = symbol(&shard, "area");
    assert_eq!(area.display_name, "mylib.area");
    assert_eq!(
        area.relations.as_ref().unwrap().member_of,
        vec![format!("{PREFIX}__init__")]
    );
    assert_eq!(
        area.relations.as_ref().unwrap().reexported_as,
        Vec::<String>::new()
    );
    assert_eq!(symbol(&shard, "Helper").display_name, "mylib.Helper");
    assert_eq!(symbol(&shard, "__init__").display_name, "mylib");
    assert!(shard.symbols.iter().all(|sym| !sym.id.contains("_impl")));
    assert!(shard.symbols.iter().all(|sym| !sym.id.contains("_priv")));
    assert!(shard.symbols.iter().all(|sym| !sym.id.contains("_hidden")));
}

#[test]
fn incomplete_reasons_name_each_gap() {
    let shard = google();
    assert_eq!(
        incomplete(symbol(&shard, "shapes.helper")),
        "doc;return_type"
    );
    assert_eq!(
        incomplete(symbol(&shard, "shapes.Circle.load")),
        "params=path,names,strict,extra"
    );
    assert_eq!(incomplete(symbol(&shard, "Shape.label")), "");
}

#[test]
fn sources_and_extensions_are_recorded() {
    let shard = google();
    let grow = symbol(&shard, "Shape.grow");
    let source = grow.source.as_ref().unwrap();
    assert_eq!(source.file, "mylib/__init__.py");
    assert_eq!(source.line, 42);
    assert!(!source.generated);
    let config = String::from_utf8(grow.extensions[0].value.clone()).unwrap();
    assert!(
        config.starts_with("docstyle=google;format=1;griffe=2.4.1;python="),
        "{config}"
    );
    assert_eq!(grow.extensions[0].key, KEY_CONFIG);
}

#[test]
fn encoding_is_stable() {
    let shard = google();
    let bytes = documentation_ir::encode_shard(&shard).unwrap();
    let again = documentation_ir::encode_shard(&documentation_ir::decode_shard(&bytes).unwrap());
    assert_eq!(bytes, again.unwrap());
    assert_eq!(bytes, documentation_ir::encode_shard(&google()).unwrap());
}

#[test]
fn ids_escape_unusual_characters() {
    assert_eq!(escape_segment("Plain_1"), "Plain_1");
    assert_eq!(escape_segment("a-b"), "a~2Db");
    assert_eq!(escape_segment("\u{e9}"), "~C3~A9");
}

#[test]
fn failures_are_rejected() {
    type Case<'a> = (&'a str, &'a str, fn(&PythonExtractError) -> bool, &'a str);
    let format = edited(|doc| doc["format"] = json!(2u64));
    let module = edited(|doc| doc["module"]["path"] = json!("elsewhere"));
    let empty = edited(|doc| doc["module"]["members"] = json!({}));
    let private = edited(|doc| {
        doc["module"]["exports"] = json!([]);
        doc["module"]["members"]
            .as_object_mut()
            .unwrap()
            .retain(|name, _| name.starts_with('_'));
    });
    let unsafe_path = edited(|doc| {
        doc["module"]["members"]["LIMIT"]["relative_package_filepath"] = json!("../escape.py");
    });
    let headless = edited(|doc| drop(doc.as_object_mut().unwrap().remove("griffe")));
    let cases: [Case<'_>; 9] = [
        (
            "{",
            "mylib",
            |error| matches!(*error, PythonExtractError::Malformed(_)),
            "griffe JSON is malformed: ",
        ),
        (
            GOOGLE,
            "other",
            |error| matches!(*error, PythonExtractError::ForeignPackage { .. }),
            "griffe JSON describes package 'mylib', expected 'other'",
        ),
        (
            GOOGLE,
            "a.b",
            |error| matches!(*error, PythonExtractError::InvalidPackage { .. }),
            "invalid package 'a.b'",
        ),
        (
            &format,
            "mylib",
            |error| matches!(*error, PythonExtractError::UnsupportedFormat { .. }),
            "griffe JSON format Some(Number(2)) is not supported, expected 1",
        ),
        (
            &module,
            "mylib",
            |error| matches!(*error, PythonExtractError::ForeignModule { .. }),
            "griffe JSON module 'elsewhere' is not package 'mylib'",
        ),
        (
            &empty,
            "mylib",
            |error| matches!(*error, PythonExtractError::NoPublicApi { .. }),
            "griffe JSON lists no public Python API of package 'mylib'",
        ),
        (
            &private,
            "mylib",
            |error| matches!(*error, PythonExtractError::NoPublicApi { .. }),
            "griffe JSON lists no public Python API of package 'mylib'",
        ),
        (
            &unsafe_path,
            "mylib",
            |error| matches!(*error, PythonExtractError::InvalidIr(_)),
            "invalid IR: ",
        ),
        (
            &headless,
            "mylib",
            |error| matches!(*error, PythonExtractError::MissingHeader { .. }),
            "griffe JSON has no 'griffe'",
        ),
    ];
    for (json, package, is_expected, message) in cases {
        let error = convert(json, package).unwrap_err();
        assert!(is_expected(&error), "{error:?}");
        let text = error.to_string();
        assert!(text.starts_with(message), "{text}");
    }
}

#[test]
fn parse_reads_every_flag() {
    let args = |list: &[&str]| list.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
    let options = parse(&args(&[
        "--json",
        "a",
        "--package",
        "p",
        "--root",
        "r",
        "--srcs",
        "s",
        "--out",
        "o",
    ]))
    .unwrap();
    assert_eq!(options.out, "o");
}

#[test]
fn bare_star_is_kept_before_leading_keyword_only_parameters() {
    let keyword = json!({"name": "a", "kind": "keyword-only"});
    let this = json!({"name": "self", "kind": "positional or keyword"});
    assert_eq!(
        render_parameters(core::slice::from_ref(&keyword), false),
        "*, a"
    );
    assert_eq!(render_parameters(&[this, keyword.clone()], true), "*, a");
    let star = json!({"name": "args", "kind": "variadic positional"});
    assert_eq!(render_parameters(&[star, keyword], false), "*args, a");
}

#[test]
fn sources_are_mapped_through_the_manifest() {
    let manifest = "bin/p.pyroot/mylib/__init__.py\tpkg/src/mylib/__init__.py\t0\n";
    let sources = source_map(manifest).unwrap();
    let mapped = convert_mapped(GOOGLE, "mylib", &|file| {
        let staged = format!("bin/p.pyroot/{file}");
        sources
            .get(&staged)
            .cloned()
            .ok_or(PythonExtractError::UnmappedSource { staged })
    });
    let error = mapped.unwrap_err();
    assert!(
        matches!(error, PythonExtractError::UnmappedSource { ref staged } if staged.starts_with("bin/p.pyroot/mylib/")),
        "{error:?}"
    );
    let generated = convert_mapped(GOOGLE, "mylib", &|file| {
        Ok((format!("pkg/src/{file}"), file.ends_with("x.py")))
    })
    .unwrap();
    for symbol in &generated.symbols {
        let source = symbol.source.as_ref().unwrap();
        assert!(source.file.starts_with("pkg/src/mylib/"), "{}", source.file);
        assert_eq!(source.generated, source.file.ends_with("x.py"));
    }
}

#[test]
fn malformed_manifest_lines_are_rejected() {
    assert_eq!(
        source_map("a\tb\t1\n").unwrap(),
        BTreeMap::from([("a".to_owned(), ("b".to_owned(), true))])
    );
    for line in ["a\tb", "a\tb\t2"] {
        let error = source_map(&format!("{line}\n")).unwrap_err();
        assert_eq!(error.line, line);
    }
}

#[test]
fn run_reports_an_unreadable_json() {
    let scratch = dx_test_scratch::tempdir("python-extract-missing-");
    let missing = scratch.path().join("missing.json");
    let options = Options {
        json: missing.display().to_string(),
        out: scratch.path().join("out.bin").display().to_string(),
        package: "mylib".to_owned(),
        root: "root".to_owned(),
        srcs: scratch.path().join("srcs.tsv").display().to_string(),
    };
    let error = run(&options).unwrap_err();
    assert!(
        matches!(error, PythonExtractError::Io(PathIoError::Read { ref path, .. }) if *path == missing),
        "{error:?}"
    );
}

#[test]
fn windows_separators_in_griffe_paths_find_the_staged_source() {
    assert_eq!(
        staged_path("bin/p.pyroot", "mylib\\sub\\__init__.py"),
        "bin/p.pyroot/mylib/sub/__init__.py"
    );
}
