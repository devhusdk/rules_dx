use super::{AggregateError, FlagError, Options, api_path, code, parse, relative, render, title};
use alloc::collections::BTreeSet;
use documentation_ir::proto::{DocIr, Relations, SourceRef, Symbol, SymbolKind};

fn args(list: &[&str]) -> Vec<String> {
    list.iter().copied().map(str::to_owned).collect()
}

fn symbol(id: &str, signature: &str, doc: &str, line: u64) -> Symbol {
    Symbol {
        id: id.to_owned(),
        kind: i32::from(SymbolKind::Function),
        signature_text: signature.to_owned(),
        doc_markdown: doc.to_owned(),
        source: Some(SourceRef {
            file: "pkg/src/lib.rs".to_owned(),
            line,
            generated: false,
        }),
        ..Symbol::default()
    }
}

fn shard() -> DocIr {
    let mut circle = symbol(
        "rust:demo:shapes.Circle",
        "pub struct Circle { .. }",
        "A circle.\n\n# Examples\n\n```\n# let x = 1;\n```",
        4,
    );
    circle.relations = Some(Relations {
        implements: vec!["rust:core:clone.Clone".to_owned()],
        reexported_as: vec!["rust:demo:Circle".to_owned()],
        ..Relations::default()
    });
    let mut area = symbol(
        "rust:demo:shapes.Circle.area",
        "pub fn area(&self) -> f64",
        "Area.",
        9,
    );
    area.relations = Some(Relations {
        member_of: vec!["rust:demo:shapes.Circle".to_owned()],
        ..Relations::default()
    });
    let mut generated = symbol(
        "rust:demo:VERSION",
        "pub const VERSION: &str = \"1\";",
        "",
        2,
    );
    if let Some(source) = generated.source.as_mut() {
        source.file = "pkg/build.out_dir/gen.rs".to_owned();
        source.generated = true;
    }
    DocIr {
        language: "rust".to_owned(),
        package: "demo".to_owned(),
        symbols: vec![
            generated,
            symbol(
                "rust:demo:add",
                "pub fn add(a: u64) -> u64",
                "Adds.\n\nMore.",
                7,
            ),
            circle,
            area,
        ],
    }
}

#[test]
fn parse_needs_a_shard_and_every_output() {
    let full = args(&[
        "--shard",
        "a.pb",
        "--shard",
        "b.pb",
        "--source-url",
        "https://x/",
        "--summary",
        "s",
        "--api",
        "a",
        "--api-tree",
        "t",
        "--records",
        "r",
    ]);
    let options = parse(&full).expect("full");
    assert_eq!(
        options,
        Options {
            api: "a".to_owned(),
            api_tree: "t".to_owned(),
            records: "r".to_owned(),
            shards: vec!["a.pb".to_owned(), "b.pb".to_owned()],
            source_url: "https://x/".to_owned(),
            summary: "s".to_owned(),
        }
    );
    let no_shard = parse(&full[4..]).unwrap_err();
    assert!(matches!(no_shard, FlagError::Required { ref flag } if flag == "--shard"));
    assert_eq!(no_shard.to_string(), "--shard is required");
    let no_records = parse(&full[..12]).unwrap_err();
    assert!(matches!(no_records, FlagError::Required { ref flag } if flag == "--records"));
    assert_eq!(no_records.to_string(), "--records is required");
    let unknown = parse(&args(&["--x", "y"])).unwrap_err();
    assert!(matches!(unknown, FlagError::Unknown { ref flag } if flag == "--x"));
    assert_eq!(unknown.to_string(), "unknown argument '--x'");
    let no_value = parse(&args(&["--shard"])).unwrap_err();
    assert!(matches!(no_value, FlagError::MissingValue { .. }));
    assert_eq!(no_value.to_string(), "--shard needs a value");
}

#[test]
fn parse_rejects_a_repeated_output_and_an_empty_value() {
    let full = args(&[
        "--shard",
        "a.pb",
        "--summary",
        "s",
        "--api",
        "a",
        "--api-tree",
        "t",
        "--records",
        "r",
    ]);
    let mut twice = full.clone();
    twice.extend(args(&["--summary", "other"]));
    let repeated = parse(&twice).unwrap_err();
    assert!(matches!(repeated, FlagError::Repeated { ref flag } if flag == "--summary"));
    assert_eq!(repeated.to_string(), "--summary given more than once");
    let mut blank = full;
    blank.extend(args(&["--source-url", ""]));
    let empty = parse(&blank).unwrap_err();
    assert!(matches!(empty, FlagError::Empty { ref flag } if flag == "--source-url"));
    assert_eq!(empty.to_string(), "--source-url must not be empty");
}

#[test]
fn ids_map_to_pages_titles_and_relative_links() {
    assert_eq!(
        api_path("rust:demo:shapes.Circle"),
        "api/rust/demo/shapes.Circle.md"
    );
    assert_eq!(title("rust:demo:shapes.Circle"), "demo::shapes::Circle");
    assert_eq!(title("python:demo:Service.create"), "demo.Service.create");
    assert_eq!(title("rust:demo:foo@fn"), "demo::foo (fn)");
    assert_eq!(
        title("rust:demo:Point.x@method-2"),
        "demo::Point::x (method 2)"
    );
    assert_eq!(api_path("rust:demo:foo@fn"), "api/rust/demo/foo@fn.md");
    assert_eq!(relative("api/rust/demo/a.md", "api/rust/demo/b.md"), "b.md");
    assert_eq!(
        relative("api/rust/demo/a.md", "api/rust/other/b.md"),
        "../other/b.md"
    );
    assert_eq!(
        relative("api.md", "api/rust/demo/b.md"),
        "api/rust/demo/b.md"
    );
}

#[test]
fn every_symbol_and_alias_gets_a_page_index_entry_summary_line_and_record() {
    let rendered = render(&[shard()], "https://example.com/blob/main/").expect("render");
    let pages: Vec<&str> = rendered.pages.keys().map(String::as_str).collect();
    assert_eq!(
        pages,
        vec![
            "rust/demo/Circle.md",
            "rust/demo/VERSION.md",
            "rust/demo/add.md",
            "rust/demo/shapes.Circle.area.md",
            "rust/demo/shapes.Circle.md",
        ]
    );
    let add = &rendered.pages["rust/demo/add.md"];
    assert_eq!(
        add,
        "# `demo::add`\n\n```rust,noplayground\npub fn add(a: u64) -> u64\n```\n\nAdds.\n\nMore.\n\nSource: [pkg/src/lib.rs:7](https://example.com/blob/main/pkg/src/lib.rs#L7)\n"
    );
    assert_eq!(
        rendered.pages["rust/demo/shapes.Circle.md"],
        "# `demo::shapes::Circle`\n\n```rust,noplayground\npub struct Circle { .. }\n```\n\nA circle.\n\n### Examples\n\n```\n# let x = 1;\n```\n\nSource: [pkg/src/lib.rs:4](https://example.com/blob/main/pkg/src/lib.rs#L4)\n\nImplements: `core::clone::Clone`\n\nAlso exported as: [`demo::Circle`](Circle.md)\n\nMembers: [`demo::shapes::Circle::area`](shapes.Circle.area.md)\n"
    );
    assert_eq!(
        rendered.pages["rust/demo/Circle.md"],
        "# `demo::Circle`\n\nRe-export of [`demo::shapes::Circle`](shapes.Circle.md).\n\n```rust,noplayground\npub struct Circle { .. }\n```\n\nA circle.\n\n### Examples\n\n```\n# let x = 1;\n```\n\nSource: [pkg/src/lib.rs:4](https://example.com/blob/main/pkg/src/lib.rs#L4)\n\nImplements: `core::clone::Clone`\n"
    );
    assert_eq!(
        rendered.pages["rust/demo/shapes.Circle.area.md"],
        "# `demo::shapes::Circle::area`\n\n```rust,noplayground\npub fn area(&self) -> f64\n```\n\nArea.\n\nSource: [pkg/src/lib.rs:9](https://example.com/blob/main/pkg/src/lib.rs#L9)\n\nMember of: [`demo::shapes::Circle`](shapes.Circle.md)\n"
    );
    assert_eq!(
        rendered.pages["rust/demo/VERSION.md"],
        "# `demo::VERSION`\n\n```rust,noplayground\npub const VERSION: &str = \"1\";\n```\n\nUndocumented.\n\nSource: `pkg/build.out_dir/gen.rs:2` (generated)\n"
    );
    assert_eq!(
        rendered.api,
        "# API Reference\n\n## Rust crate `demo`\n\n- [`demo::Circle`](api/rust/demo/Circle.md): A circle.\n- [`demo::VERSION`](api/rust/demo/VERSION.md)\n- [`demo::add`](api/rust/demo/add.md): Adds.\n- [`demo::shapes::Circle`](api/rust/demo/shapes.Circle.md): A circle.\n- [`demo::shapes::Circle::area`](api/rust/demo/shapes.Circle.area.md): Area.\n"
    );
    assert_eq!(
        rendered.summary,
        "- [API](api.md)\n    - [demo::Circle](api/rust/demo/Circle.md)\n    - [demo::VERSION](api/rust/demo/VERSION.md)\n    - [demo::add](api/rust/demo/add.md)\n    - [demo::shapes::Circle](api/rust/demo/shapes.Circle.md)\n    - [demo::shapes::Circle::area](api/rust/demo/shapes.Circle.area.md)\n"
    );

    let records: serde_json::Value = serde_json::from_str(&rendered.records).expect("records");
    let urls: Vec<&str> = records
        .as_array()
        .expect("array")
        .iter()
        .map(|record| record["url"].as_str().expect("url"))
        .collect();
    assert_eq!(
        urls,
        vec![
            "api/rust/demo/Circle.html",
            "api/rust/demo/VERSION.html",
            "api/rust/demo/add.html",
            "api/rust/demo/shapes.Circle.area.html",
            "api/rust/demo/shapes.Circle.html",
        ]
    );
    assert_eq!(records[2]["title"], "demo::add");
    assert_eq!(records[2]["body"], "Adds.");
}

#[test]
fn a_symbol_without_docs_says_undocumented() {
    let mut bare = symbol("rust:demo:bare", "pub fn bare()", "", 3);
    bare.relations = Some(Relations {
        reexported_as: vec!["rust:demo:alias".to_owned()],
        ..Relations::default()
    });
    let blank = symbol("rust:demo:blank", "pub fn blank()", " \n\t\n", 5);
    let mut ir = shard();
    ir.symbols = vec![bare, blank];
    let rendered = render(&[ir], "").expect("render");
    let bare_page = &rendered.pages["rust/demo/bare.md"];
    assert_eq!(
        bare_page,
        "# `demo::bare`\n\n```rust,noplayground\npub fn bare()\n```\n\nUndocumented.\n\nSource: `pkg/src/lib.rs:3`\n\nAlso exported as: [`demo::alias`](alias.md)\n"
    );
    assert_eq!(
        rendered.pages["rust/demo/blank.md"],
        "# `demo::blank`\n\n```rust,noplayground\npub fn blank()\n```\n\nUndocumented.\n\nSource: `pkg/src/lib.rs:5`\n"
    );
    assert_eq!(
        rendered.pages["rust/demo/alias.md"],
        "# `demo::alias`\n\nRe-export of [`demo::bare`](bare.md).\n\n```rust,noplayground\npub fn bare()\n```\n\nUndocumented.\n\nSource: `pkg/src/lib.rs:3`\n"
    );
    assert_eq!(
        rendered.api,
        "# API Reference\n\n## Rust crate `demo`\n\n- [`demo::alias`](api/rust/demo/alias.md)\n- [`demo::bare`](api/rust/demo/bare.md)\n- [`demo::blank`](api/rust/demo/blank.md)\n"
    );
    let records: serde_json::Value = serde_json::from_str(&rendered.records).expect("records");
    let bodies: Vec<&str> = records
        .as_array()
        .expect("array")
        .iter()
        .map(|record| record["body"].as_str().expect("body"))
        .collect();
    assert_eq!(bodies, ["", "", ""]);
}

#[test]
fn without_a_source_url_the_source_is_plain_text() {
    let rendered = render(&[shard()], "").expect("render");
    assert_eq!(
        rendered.pages["rust/demo/add.md"],
        "# `demo::add`\n\n```rust,noplayground\npub fn add(a: u64) -> u64\n```\n\nAdds.\n\nMore.\n\nSource: `pkg/src/lib.rs:7`\n"
    );
}

#[test]
fn duplicate_pages_and_empty_shards_fail() {
    let error = render(&[shard(), shard()], "").unwrap_err();
    assert!(matches!(error, AggregateError::DuplicatePage { ref id } if id == "rust:demo:VERSION"));
    assert_eq!(
        error.to_string(),
        "two shards define the API page for 'rust:demo:VERSION'"
    );
    let mut empty = shard();
    empty.symbols.clear();
    let no_symbols = render(&[empty], "").unwrap_err();
    assert!(matches!(no_symbols, AggregateError::NoSymbols));
    assert_eq!(no_symbols.to_string(), "the shards name no symbols");
}

#[test]
fn go_symbols_render_with_a_go_fence_under_their_import_path() {
    let mut deposit = symbol(
        "go:example.com/ledger/money:Account.Deposit",
        "func (a *Account) Deposit(amount Amount)",
        "Deposit adds money.",
        47,
    );
    deposit.kind = i32::from(SymbolKind::Method);
    deposit.relations = Some(Relations {
        member_of: vec!["go:example.com/ledger/money:Account".to_owned()],
        ..Relations::default()
    });
    let account = symbol(
        "go:example.com/ledger/money:Account",
        "type Account struct{}",
        "Account holds money.",
        35,
    );
    let shard = DocIr {
        language: "go".to_owned(),
        package: "example.com/ledger/money".to_owned(),
        symbols: vec![account, deposit],
    };
    let rendered = render(&[shard], "https://example.com/blob/main/").expect("render");
    assert_eq!(
        rendered.pages["go/example.com/ledger/money/Account.Deposit.md"],
        "# `example.com/ledger/money.Account.Deposit`\n\n```go\nfunc (a *Account) Deposit(amount Amount)\n```\n\nDeposit adds money.\n\nSource: [pkg/src/lib.rs:47](https://example.com/blob/main/pkg/src/lib.rs#L47)\n\nMember of: [`example.com/ledger/money.Account`](Account.md)\n"
    );
    assert_eq!(
        rendered.api,
        "# API Reference\n\n## Go package `example.com/ledger/money`\n\n- [`example.com/ledger/money.Account`](api/go/example.com/ledger/money/Account.md): Account holds money.\n- [`example.com/ledger/money.Account.Deposit`](api/go/example.com/ledger/money/Account.Deposit.md): Deposit adds money.\n"
    );
    let records: serde_json::Value = serde_json::from_str(&rendered.records).expect("records");
    let urls: Vec<&str> = records
        .as_array()
        .expect("array")
        .iter()
        .map(|record| record["url"].as_str().expect("url"))
        .collect();
    assert_eq!(
        urls,
        [
            "api/go/example.com/ledger/money/Account.Deposit.html",
            "api/go/example.com/ledger/money/Account.html",
        ]
    );
}

fn ruby_shard() -> DocIr {
    let mut circle = symbol(
        "ruby:geometry:Geometry.Circle",
        "class Geometry::Circle < Geometry::Shape",
        "A circle.",
        16,
    );
    circle.display_name = "Geometry::Circle".to_owned();
    circle.relations = Some(Relations {
        implements: vec!["ruby:geometry:Geometry.Sized".to_owned()],
        reexported_as: vec!["ruby:geometry:Circle".to_owned()],
        ..Relations::default()
    });
    let mut empty = symbol(
        "ruby:geometry:Geometry.Circle.empty~3F",
        "def empty?",
        "Reports whether the circle has no area.",
        51,
    );
    empty.display_name = "Geometry::Circle#empty?".to_owned();
    empty.relations = Some(Relations {
        member_of: vec!["ruby:geometry:Geometry.Circle".to_owned()],
        ..Relations::default()
    });
    let mut tick = symbol(
        "ruby:geometry:Geometry.Circle.~60",
        "def `(command)",
        "Runs.",
        70,
    );
    tick.display_name = "Geometry::Circle#`".to_owned();
    let mut sized = symbol(
        "ruby:geometry:Geometry.Sized",
        "module Geometry::Sized",
        "Sized.",
        9,
    );
    sized.display_name = "Geometry::Sized".to_owned();
    DocIr {
        language: "ruby".to_owned(),
        package: "geometry".to_owned(),
        symbols: vec![circle, empty, tick, sized],
    }
}

#[test]
fn display_names_title_ruby_pages_links_and_records() {
    let rendered = render(&[ruby_shard()], "https://example.com/blob/main/").expect("render");
    assert_eq!(
        rendered.pages["ruby/geometry/Geometry.Circle.empty~3F.md"],
        "# `Geometry::Circle#empty?`\n\n```ruby\ndef empty?\n```\n\nReports whether the circle has no area.\n\nSource: [pkg/src/lib.rs:51](https://example.com/blob/main/pkg/src/lib.rs#L51)\n\nMember of: [`Geometry::Circle`](Geometry.Circle.md)\n"
    );
    assert_eq!(
        rendered.pages["ruby/geometry/Geometry.Circle.md"],
        "# `Geometry::Circle`\n\n```ruby\nclass Geometry::Circle < Geometry::Shape\n```\n\nA circle.\n\nSource: [pkg/src/lib.rs:16](https://example.com/blob/main/pkg/src/lib.rs#L16)\n\nImplements: [`Geometry::Sized`](Geometry.Sized.md)\n\nAlso exported as: [`geometry.Circle`](Circle.md)\n\nMembers: [`Geometry::Circle#empty?`](Geometry.Circle.empty~3F.md), [`` Geometry::Circle#` ``](Geometry.Circle.~60.md)\n"
    );
    assert_eq!(
        rendered.api,
        "# API Reference\n\n## Ruby library `geometry`\n\n- [`geometry.Circle`](api/ruby/geometry/Circle.md): A circle.\n- [`Geometry::Circle`](api/ruby/geometry/Geometry.Circle.md): A circle.\n- [`Geometry::Circle#empty?`](api/ruby/geometry/Geometry.Circle.empty~3F.md): Reports whether the circle has no area.\n- [`` Geometry::Circle#` ``](api/ruby/geometry/Geometry.Circle.~60.md): Runs.\n- [`Geometry::Sized`](api/ruby/geometry/Geometry.Sized.md): Sized.\n"
    );
    assert_eq!(
        rendered.summary,
        "- [API](api.md)\n    - [geometry.Circle](api/ruby/geometry/Circle.md)\n    - [Geometry::Circle](api/ruby/geometry/Geometry.Circle.md)\n    - [Geometry::Circle#empty?](api/ruby/geometry/Geometry.Circle.empty~3F.md)\n    - [Geometry::Circle#\\`](api/ruby/geometry/Geometry.Circle.~60.md)\n    - [Geometry::Sized](api/ruby/geometry/Geometry.Sized.md)\n"
    );
    let records: serde_json::Value = serde_json::from_str(&rendered.records).expect("records");
    let titles: Vec<&str> = records
        .as_array()
        .expect("records")
        .iter()
        .map(|record| record["title"].as_str().expect("title"))
        .collect();
    assert_eq!(
        titles,
        [
            "geometry.Circle",
            "Geometry::Circle#empty?",
            "Geometry::Circle",
            "Geometry::Circle#`",
            "Geometry::Sized",
        ]
    );
}

#[test]
fn alias_pages_fall_back_to_the_id_title() {
    let rendered = render(&[ruby_shard()], "").expect("render");
    assert_eq!(
        rendered.pages["ruby/geometry/Circle.md"],
        "# `geometry.Circle`\n\nRe-export of [`Geometry::Circle`](Geometry.Circle.md).\n\n```ruby\nclass Geometry::Circle < Geometry::Shape\n```\n\nA circle.\n\nSource: `pkg/src/lib.rs:16`\n\nImplements: [`Geometry::Sized`](Geometry.Sized.md)\n"
    );
}

#[test]
fn a_title_with_a_backtick_gets_a_longer_code_fence() {
    assert_eq!(code("plain"), "`plain`");
    assert_eq!(code("a`b"), "``a`b``");
    assert_eq!(code("Foo#`"), "`` Foo#` ``");
    assert_eq!(code("``x"), "``` ``x ```");
    let rendered = render(&[ruby_shard()], "").expect("render");
    assert_eq!(
        rendered.pages["ruby/geometry/Geometry.Circle.~60.md"],
        "# `` Geometry::Circle#` ``\n\n```ruby\ndef `(command)\n```\n\nRuns.\n\nSource: `pkg/src/lib.rs:70`\n"
    );
    assert_eq!(
        rendered.summary.lines().nth(4),
        Some("    - [Geometry::Circle#\\`](api/ruby/geometry/Geometry.Circle.~60.md)")
    );
}

fn java_shard(doc: &str) -> DocIr {
    DocIr {
        language: "java".to_owned(),
        package: "demo".to_owned(),
        symbols: vec![
            symbol("java:demo:a.Circle", "public class Circle", doc, 3),
            symbol("java:demo:a.Shape", "public interface Shape", "", 1),
        ],
    }
}

#[test]
fn dx_links_resolve_to_relative_pages_and_unknown_ids_become_code() {
    let doc = "See [Shape](dx:java:demo:a.Shape) and [Gone](dx:java:demo:a.Gone).\n\n\
               `[x](dx:java:demo:a.Shape)`\n\n```\n[y](dx:java:demo:a.Shape)\n```";
    let rendered = render(&[java_shard(doc)], "").expect("renders");
    assert_eq!(
        rendered.pages["java/demo/a.Circle.md"],
        "# `demo.a.Circle`\n\n```java\npublic class Circle\n```\n\nSee [Shape](a.Shape.md) and `demo.a.Gone`.\n\n`[x](dx:java:demo:a.Shape)`\n\n```\n[y](dx:java:demo:a.Shape)\n```\n\nSource: `pkg/src/lib.rs:3`\n"
    );
    assert_eq!(
        rendered.api,
        "# API Reference\n\n## Java library `demo`\n\n- [`demo.a.Circle`](api/java/demo/a.Circle.md): See [Shape](api/java/demo/a.Shape.md) and `demo.a.Gone`.\n- [`demo.a.Shape`](api/java/demo/a.Shape.md)\n"
    );
    let records: serde_json::Value = serde_json::from_str(&rendered.records).expect("records");
    assert_eq!(
        records,
        serde_json::json!([
            {"body": "See Shape and `demo.a.Gone`.", "title": "demo.a.Circle", "url": "api/java/demo/a.Circle.html"},
            {"body": "", "title": "demo.a.Shape", "url": "api/java/demo/a.Shape.html"},
        ])
    );
}

#[test]
fn pages_that_differ_only_in_case_fail() {
    let mut shard = java_shard("");
    shard.symbols[1].id = "java:demo:a.circle".to_owned();
    let error = render(&[shard], "").expect_err("collision");
    assert!(matches!(error, AggregateError::CaseCollision { .. }));
    assert_eq!(
        error.to_string(),
        "API pages for 'java:demo:a.Circle' and 'java:demo:a.circle' differ only in case and would collide on case-insensitive file systems"
    );
}

#[test]
fn dotnet_pages_that_differ_only_in_case_fail() {
    for language in ["csharp", "fsharp"] {
        let mut shard = java_shard("");
        shard.symbols[0].id = format!("{language}:demo:a.Circle");
        shard.symbols[1].id = format!("{language}:demo:a.circle");
        let error = render(&[shard], "").expect_err("collision");
        assert!(matches!(error, AggregateError::CaseCollision { .. }));
        assert_eq!(
            error.to_string(),
            format!(
                "API pages for '{language}:demo:a.Circle' and '{language}:demo:a.circle' differ only in case and would collide on case-insensitive file systems"
            )
        );
    }
}

fn vue_shard() -> DocIr {
    let member = |name: &str, kind: SymbolKind, signature: &str| {
        let mut member = symbol(&format!("vue:ui:Button.{name}"), signature, "", 5);
        member.kind = i32::from(kind);
        member.display_name = format!("Button.vue {name}");
        member.relations = Some(Relations {
            member_of: vec!["vue:ui:Button".to_owned()],
            ..Relations::default()
        });
        member
    };
    let mut button = symbol("vue:ui:Button", "component Button", "A button.", 1);
    button.kind = i32::from(SymbolKind::Component);
    button.display_name = "Button.vue".to_owned();
    DocIr {
        language: "vue".to_owned(),
        package: "ui".to_owned(),
        symbols: vec![
            button,
            member("event_click", SymbolKind::Event, "click: [number]"),
            member("exposed_focus", SymbolKind::Method, "focus: () => void"),
            member("prop_label", SymbolKind::Property, "label: string"),
            member("prop_size", SymbolKind::Property, "size?: number = 1"),
            member("slot_default", SymbolKind::Slot, "default: {}"),
        ],
    }
}

#[test]
fn vue_components_group_their_members_by_kind() {
    let rendered = render(&[vue_shard()], "").expect("render");
    assert_eq!(
        rendered.api,
        "# API Reference\n\n## Vue components `ui`\n\n- [`Button.vue`](api/vue/ui/Button.md): A button.\n- [`Button.vue event_click`](api/vue/ui/Button.event_click.md)\n- [`Button.vue exposed_focus`](api/vue/ui/Button.exposed_focus.md)\n- [`Button.vue prop_label`](api/vue/ui/Button.prop_label.md)\n- [`Button.vue prop_size`](api/vue/ui/Button.prop_size.md)\n- [`Button.vue slot_default`](api/vue/ui/Button.slot_default.md)\n"
    );
    let page = &rendered.pages["vue/ui/Button.md"];
    assert_eq!(
        page,
        "# `Button.vue`\n\n```ts\ncomponent Button\n```\n\nA button.\n\nSource: `pkg/src/lib.rs:1`\n\nProps: [`Button.vue prop_label`](Button.prop_label.md), [`Button.vue prop_size`](Button.prop_size.md)\n\nEvents: [`Button.vue event_click`](Button.event_click.md)\n\nSlots: [`Button.vue slot_default`](Button.slot_default.md)\n\nExposed: [`Button.vue exposed_focus`](Button.exposed_focus.md)\n"
    );
    assert_eq!(
        rendered.pages["vue/ui/Button.prop_label.md"],
        "# `Button.vue prop_label`\n\n```ts\nlabel: string\n```\n\nUndocumented.\n\nSource: `pkg/src/lib.rs:5`\n\nMember of: [`Button.vue`](Button.md)\n"
    );
    let records: Vec<serde_json::Value> = serde_json::from_str(&rendered.records).expect("records");
    let searched: BTreeSet<String> = records
        .iter()
        .filter_map(|record| record["url"].as_str()?.strip_suffix(".html"))
        .map(|stem| format!("{stem}.md"))
        .collect();
    let listed: BTreeSet<String> = rendered
        .summary
        .lines()
        .filter_map(|line| {
            line.strip_prefix("    - [")?
                .rsplit_once("](")?
                .1
                .strip_suffix(')')
        })
        .map(str::to_owned)
        .collect();
    assert_eq!(searched, listed, "{}", rendered.summary);
}

#[test]
fn python_symbols_render_with_a_python_fence_and_title() {
    let shard = DocIr {
        language: "python".to_owned(),
        package: "mylib".to_owned(),
        symbols: vec![symbol(
            "python:mylib:greet",
            "def greet(name: str) -> str",
            "Greets.",
            3,
        )],
    };
    let rendered = render(&[shard], "https://example.com/blob/main/").expect("render");
    assert_eq!(
        rendered.pages["python/mylib/greet.md"],
        "# `mylib.greet`\n\n```python\ndef greet(name: str) -> str\n```\n\nGreets.\n\nSource: [pkg/src/lib.rs:3](https://example.com/blob/main/pkg/src/lib.rs#L3)\n"
    );
    assert_eq!(
        rendered.api,
        "# API Reference\n\n## Python package `mylib`\n\n- [`mylib.greet`](api/python/mylib/greet.md): Greets.\n"
    );
}
