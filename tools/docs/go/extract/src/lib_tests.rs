use super::*;
use serde_json::json;
use std::fs;

fn item(kind: &str, name: &str, recv: &str, type_kind: &str) -> Value {
    json!({
        "kind": kind, "name": name, "recv": recv, "type_kind": type_kind,
        "signature": format!("sig {name}"), "doc": format!("Doc of {name}."),
        "file": "pkg/a.go", "line": 7, "generated": false
    })
}

fn document(items: Value) -> Value {
    let mut document = json!({
        "schema": 1i32, "importpath": "example.com/pkg", "package": "pkg",
        "config": "goos=linux;goarch=amd64;tags=;cgo=0;json=1",
        "excluded": ["pkg/c.go", "pkg/w.go"], "doc": "Package pkg.",
        "file": "pkg/a.go", "line": 1i32, "generated": false
    });
    document["items"] = items;
    document
}

fn full() -> Value {
    document(json!([
        item("type", "Account", "", "struct"),
        item("method", "Deposit", "Account", ""),
        item("field", "Owner", "Account", ""),
        item("type", "Store", "", "interface"),
        item("method", "Get", "Store", ""),
        item("type", "Name", "", "alias"),
        item("type", "Kind", "", "other"),
        item("func", "Open", "", ""),
        item("const", "Limit", "", ""),
        item("var", "Default", "", "")
    ]))
}

fn symbol<'a>(shard: &'a DocIr, id: &str) -> &'a Symbol {
    shard
        .symbols
        .iter()
        .find(|item| item.id == id)
        .unwrap_or_else(|| panic!("{id} is missing"))
}

#[test]
fn every_kind_maps_onto_the_ir() {
    let shard = convert(&full().to_string()).unwrap();
    assert_eq!(shard.language, "go");
    assert_eq!(shard.package, "example.com/pkg");
    for (id, kind) in [
        ("go:example.com/pkg:pkg", SymbolKind::Module),
        ("go:example.com/pkg:Account", SymbolKind::Class),
        ("go:example.com/pkg:Account.Deposit", SymbolKind::Method),
        ("go:example.com/pkg:Account.Owner", SymbolKind::Field),
        ("go:example.com/pkg:Store", SymbolKind::Interface),
        ("go:example.com/pkg:Store.Get", SymbolKind::Method),
        ("go:example.com/pkg:Name", SymbolKind::TypeAlias),
        ("go:example.com/pkg:Kind", SymbolKind::Class),
        ("go:example.com/pkg:Open", SymbolKind::Function),
        ("go:example.com/pkg:Limit", SymbolKind::Constant),
        ("go:example.com/pkg:Default", SymbolKind::Variable),
    ] {
        let found = symbol(&shard, id);
        assert_eq!(found.kind(), kind, "{id}");
        assert_eq!(found.visibility(), Visibility::Public, "{id}");
    }
    assert_eq!(shard.symbols.len(), 11);
    let ids: Vec<&str> = shard.symbols.iter().map(|item| item.id.as_str()).collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted);
}

#[test]
fn members_link_to_their_type_and_carry_source_and_config() {
    let shard = convert(&full().to_string()).unwrap();
    let deposit = symbol(&shard, "go:example.com/pkg:Account.Deposit");
    assert_eq!(
        deposit.relations.as_ref().unwrap().member_of,
        vec!["go:example.com/pkg:Account".to_owned()]
    );
    assert_eq!(deposit.signature_text, "sig Deposit");
    assert_eq!(deposit.doc_markdown, "Doc of Deposit.");
    let source = deposit.source.as_ref().unwrap();
    assert_eq!((source.file.as_str(), source.line), ("pkg/a.go", 7));
    assert_eq!(deposit.extensions.len(), 1);
    assert_eq!(deposit.extensions[0].key, "go.config");
    let module = symbol(&shard, "go:example.com/pkg:pkg");
    let keys: Vec<&str> = module
        .extensions
        .iter()
        .map(|item| item.key.as_str())
        .collect();
    assert_eq!(keys, ["go.config", "go.excluded"]);
    assert_eq!(module.extensions[1].value, b"pkg/c.go\npkg/w.go");
    assert_eq!(
        module.signature_text,
        "package pkg // import \"example.com/pkg\""
    );
}

#[test]
fn malformed_documents_are_rejected() {
    let cases: Vec<(Value, &str)> = vec![
        (json!([]), "not an object"),
        (
            {
                let mut doc = full();
                doc["schema"] = json!(2u64);
                doc
            },
            "schema 2 is not supported",
        ),
        (
            {
                let mut doc = full();
                let _unused1 = doc.as_object_mut().unwrap().remove("config");
                doc
            },
            "has no 'config'",
        ),
        (
            {
                let mut doc = full();
                doc["importpath"] = json!("a:b");
                doc
            },
            "invalid importpath",
        ),
        (
            document(json!([item("thing", "X", "", "")])),
            "unknown kind 'thing'",
        ),
        (
            document(json!([item("type", "X", "", "union")])),
            "unknown type_kind",
        ),
        (document(json!([item("method", "X", "", "")])), "receiver"),
        (document(json!([item("func", "X", "T", "")])), "receiver"),
        (
            document(json!([item("func", "X", "", ""), item("var", "X", "", "")])),
            "invalid IR: two symbols have the id '",
        ),
        (
            {
                let mut doc = document(json!([item("func", "X", "", "")]));
                doc["items"][0]["file"] = json!("/abs/a.go");
                doc
            },
            "has an unsafe source path '/abs/a.go'",
        ),
    ];
    for (doc, want) in cases {
        let error = convert(&doc.to_string()).unwrap_err().to_string();
        assert!(error.contains(want), "{error} does not mention {want}");
    }
    let error = convert("{").unwrap_err();
    assert!(matches!(error, GoExtractError::Malformed(_)), "{error:?}");
    assert!(
        error.to_string().starts_with("Go doc JSON is malformed: "),
        "{error}"
    );
}

#[test]
fn a_package_with_no_items_is_one_module_page() {
    let shard = convert(&document(json!([])).to_string()).unwrap();
    assert!(
        matches!(shard.symbols.as_slice(), [only] if only.kind == i32::from(SymbolKind::Module)),
        "{shard:?}"
    );
}

#[test]
fn run_reports_an_unreadable_input() {
    let scratch = dx_test_scratch::tempdir("go-extract-missing-");
    let missing = scratch.path().join("missing.json");
    let options = Options {
        json: missing.display().to_string(),
        out: scratch.path().join("unused.pb").display().to_string(),
    };
    let error = run(&options).unwrap_err();
    assert!(
        matches!(error, GoExtractError::Read(PathIoError::Read { ref path, .. }) if *path == missing),
        "{error:?}"
    );
    assert!(
        error
            .to_string()
            .starts_with(&format!("cannot read {}: ", missing.display())),
        "{error}"
    );
}

#[test]
fn argv_is_parsed() {
    let args = |list: &[&str]| {
        list.iter()
            .map(|item| (*item).to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        parse(&args(&["--json", "a.json", "--out", "a.pb"])),
        Ok(Options {
            json: "a.json".to_owned(),
            out: "a.pb".to_owned(),
        })
    );
}

#[test]
fn run_writes_nothing_on_failure() {
    let scratch = dx_test_scratch::tempdir("go-extract-");
    let dir = scratch.path();
    let json = dir.join("in.json");
    let out = dir.join("out.pb");
    fs::write(
        &json,
        document(json!([item("thing", "X", "", "")])).to_string(),
    )
    .unwrap();
    let options = Options {
        json: json.display().to_string(),
        out: out.display().to_string(),
    };
    assert!(run(&options).is_err());
    assert!(!out.exists());
    fs::write(&json, full().to_string()).unwrap();
    run(&options).unwrap();
    let decoded = documentation_ir::decode_shard(&fs::read(&out).unwrap()).unwrap();
    assert_eq!(decoded, convert(&full().to_string()).unwrap());
}
