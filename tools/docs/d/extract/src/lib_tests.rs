use super::*;

const JSON: &str = r#"[{"name":"geometry","kind":"module","file":"src/geometry.d","comment":"Geometry helpers.\n","members":[
 {"name":"Circle","kind":"class","protection":"public","line":1,"comment":"A circle.\n","members":[
   {"name":"area","kind":"function","protection":"public","line":2,"comment":"Area.\n\nReturns:\n  the area\n"},
   {"name":"hidden","kind":"function","protection":"private","line":3}]},
 {"name":"add","kind":"function","protection":"public","line":4,"comment":"Adds.\n\nParams:\n    a = first\n    b = second\n\nExamples:\n---\nadd(1, 2);\n---\n","parameters":[{"name":"a"},{"name":"b","default":"2"}]},
 {"name":"add","kind":"function","protection":"public","line":6},
 {"name":"maxN","kind":"variable","protection":"public","line":7,"storageClass":["enum"]},
 {"name":"secret","kind":"variable","protection":"private","line":8}]}]"#;

const SOURCE: &str = "class Circle {\n  double area() { return 1; }\n  private void hidden() {}\nint add(int a, int b = 2) pure {\n  return a + b; }\nint add(int a);\nenum maxN = 10;\n";

fn shard(config: &str) -> DocIr {
    let sources = parse_sources("src/geometry.d\tgeometry/src/geometry.d\t0\n").expect("manifest");
    let mut texts = BTreeMap::new();
    let _previous: Option<String> = texts.insert("src/geometry.d".to_owned(), SOURCE.to_owned());
    convert(JSON, &sources, &texts, "geometry", config).expect("converts")
}

#[test]
fn ids_kinds_and_visibility() {
    let shard = shard("");
    let ids: Vec<&str> = shard
        .symbols
        .iter()
        .map(|symbol| symbol.id.as_str())
        .collect();
    assert_eq!(
        ids,
        [
            "d:geometry:geometry",
            "d:geometry:geometry.Circle",
            "d:geometry:geometry.Circle.area",
            "d:geometry:geometry.add",
            "d:geometry:geometry.add@2",
            "d:geometry:geometry.maxN",
        ]
    );
    let kinds: Vec<i32> = shard.symbols.iter().map(|item| item.kind).collect();
    assert_eq!(kinds.get(2).copied(), Some(i32::from(SymbolKind::Method)));
    assert_eq!(kinds.get(5).copied(), Some(i32::from(SymbolKind::Constant)));
}

#[test]
fn signature_params_and_sections() {
    let shard = shard("x");
    let add = shard.symbols.get(3).expect("add");
    assert_eq!(add.signature_text, "int add(int a, int b = 2) pure");
    assert_eq!(add.doc_markdown, "Adds.");
    assert_eq!(add.params.first().expect("a").r#type, "int");
    assert_eq!(add.params.get(1).expect("b").doc, "second");
    assert_eq!(add.examples, ["```d\n---\nadd(1, 2);\n---\n```"]);
    let area = shard.symbols.get(2).expect("area");
    assert_eq!(area.returns.as_ref().expect("returns").doc, "the area");
    let module = shard.symbols.first().expect("module");
    assert_eq!(
        module.extensions.first().expect("extension").value,
        b"ldc-json=1;package=geometry;config=x"
    );
    assert_eq!(
        add.source.as_ref().expect("source").file,
        "geometry/src/geometry.d"
    );
}

#[test]
fn windows_module_paths_match_the_manifest() {
    let sources = parse_sources("src/geometry.d\tgeometry/src/geometry.d\t0\n").expect("manifest");
    let mut texts = BTreeMap::new();
    let _previous: Option<String> = texts.insert("src/geometry.d".to_owned(), SOURCE.to_owned());
    let json = JSON.replace("src/geometry.d", r"src\\geometry.d");
    let windows = convert(&json, &sources, &texts, "geometry", "").expect("converts");
    assert_eq!(windows, shard(""));
}

#[test]
fn unknown_module_file_is_rejected() {
    let error = convert(JSON, &[], &BTreeMap::new(), "geometry", "").expect_err("rejected");
    assert!(matches!(error, DExtractError::NotInManifest { ref file } if file == "src/geometry.d"));
    assert_eq!(
        error.to_string(),
        "module file 'src/geometry.d' is not in the srcs manifest"
    );
}

#[test]
fn run_reports_an_unreadable_input() {
    let options = Options {
        api: "/nonexistent/d.json".to_owned(),
        config: String::new(),
        out: "out".to_owned(),
        package: "geometry".to_owned(),
        sources: "sources".to_owned(),
    };
    let error = run(&options).unwrap_err();
    assert!(matches!(error, DExtractError::Read(_)));
    assert!(
        error
            .to_string()
            .starts_with("cannot read /nonexistent/d.json: "),
        "{error}"
    );
}

#[test]
fn parse_reads_every_flag() {
    let args = |list: &[&str]| {
        list.iter()
            .map(|item| (*item).to_owned())
            .collect::<Vec<_>>()
    };
    let all = args(&[
        "--api",
        "a",
        "--sources",
        "s",
        "--out",
        "o",
        "--package",
        "p",
    ]);
    assert_eq!(parse(&all).expect("parses").package, "p");
}

#[test]
fn declaration_stops_at_body_or_arrow() {
    assert_eq!(declaration("int f(int x) => x;\n", 1), "int f(int x)");
    assert_eq!(declaration("struct S\n{\n}\n", 1), "struct S");
}

#[test]
fn inline_returns_heading_is_a_section() {
    let sections =
        Sections::parse("Scales.\n\nParams:\n    v = value\n\nReturns: the scaled value\n");
    assert_eq!(sections.summary, "Scales.");
    assert_eq!(sections.returns.as_deref(), Some("the scaled value"));
}
