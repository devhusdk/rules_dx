use super::*;
use dx_manifest_testing::{Change::*, Edit, edits, reads, refuses, survives_broken_input};

const SERVER: &str = r#"// swift-tools-version: 6.0
// The swift-tools-version declares the minimum version of Swift required to build this package.
import PackageDescription

let package = Package(
    name: "demo",
    platforms: [.macOS(.v14), .iOS("17.0")],
    products: [
        .library(name: "Demo", targets: ["Demo"]),
    ],
    dependencies: [
        // 💧 A server-side Swift web framework.
        .package(url: "https://github.com/vapor/vapor.git", from: "4.99.3"),
        .package(url: "https://github.com/apple/swift-log", .upToNextMinor(from: "1.6.0")),
        .package(url: "git@github.com:apple/swift-nio.git", "2.0.0"..<"2.80.0"),
        Package.Dependency.package(url: "https://github.com/a/b", "1.0.0"..."1.4.0"),
        .package(url: "https://github.com/a/c", .exact("1.0.0-beta.1")),
        .package(id: "mona.LinkedList", exact: "1.1.0"), /* registry */
        .package(url: "https://github.com/a/d", branch: "main"),
        .package(name: "Local", path: "../Local"),
    ],
    targets: [
        .executableTarget(
            name: "Demo",
            dependencies: [
                .product(name: "Vapor", package: "vapor"),
                .product(name: "Logging", package: "swift-log", condition: .when(platforms: [.linux])),
                .target(name: "Core"),
                "Local",
            ],
            swiftSettings: [.enableUpcomingFeature("ExistentialAny"), .define("X", .when(configuration: .debug))]
        ),
        .target(name: "Core"),
        .testTarget(name: "DemoTests", dependencies: [.product(name: "VaporTesting", package: "vapor")]),
    ],
    swiftLanguageModes: [.v5]
)
"#;

#[test]
fn reads_what_a_server_package_holds() {
    reads(
        &PackageSwift,
        SERVER,
        &[
            (
                "https://github.com/vapor/vapor.git",
                ">= 4.99.3, < 5.0.0",
                "",
                &[],
                13,
            ),
            (
                "https://github.com/apple/swift-log",
                ">= 1.6.0, < 1.7.0",
                "",
                &[],
                14,
            ),
            (
                "git@github.com:apple/swift-nio.git",
                ">= 2.0.0, < 2.80.0",
                "",
                &[],
                15,
            ),
            ("https://github.com/a/b", ">= 1.0.0, <= 1.4.0", "", &[], 16),
            ("https://github.com/a/c", "= 1.0.0-beta.1", "", &[], 17),
            ("mona.LinkedList", "= 1.1.0", "", &[], 18),
            ("https://github.com/a/d", "", "", &["branch: \"main\""], 19),
            (
                "../Local",
                "",
                "",
                &["name: \"Local\"", "path: \"../Local\""],
                20,
            ),
        ],
    );
    let products: Vec<_> = parse(SERVER)
        .expect("the manifest reads")
        .products
        .into_iter()
        .map(|product| (product.name, product.package, product.in_test, product.line))
        .collect();
    let named = |name: &str, package: Option<&str>, in_test, line| {
        (name.to_owned(), package.map(str::to_owned), in_test, line)
    };
    assert_eq!(
        products,
        [
            named("Vapor", Some("vapor"), false, 26),
            named("Logging", Some("swift-log"), false, 27),
            named("Local", None, false, 29),
            named("VaporTesting", Some("vapor"), true, 34),
        ]
    );
}

#[test]
fn logic_names_the_line_and_what_to_write() {
    refuses(
        &PackageSwift,
        &[
            ("", None, "no `let package = Package(...)`"),
            (
                "import Foundation\n",
                Some(1),
                "can't use `Foundation`. Write one",
            ),
            ("let version = \"1.0.0\"\n", Some(1), "`version`"),
            ("var package = Package(name: \"a\")\n", Some(1), "`var`"),
            (
                "let package = Package(name: \"a\")\npackage.targets.append(x)\n",
                Some(2),
                "`package.targets.append`",
            ),
            (
                "let package = Package(name: \"a\")\n#if os(Linux)\n#endif\n",
                Some(2),
                "`#`",
            ),
            ("let package = Package(name: name)\n", Some(1), "`name`"),
            (
                "let package = Package(dependencies: deps + [])\n",
                Some(1),
                "`deps`",
            ),
            (
                "let package = Package(dependencies: [] + [])\n",
                Some(1),
                "`+`",
            ),
            (
                "let package = Package(dependencies: [\n.package(url: \"\\(host)/a\", from: \"1.0.0\")\n])\n",
                Some(2),
                "`\"\\(host)/a\"`",
            ),
            (
                "let package = Package(dependencies: [\n.package(url: \"https://a/a\", from: \"1.0\")\n])\n",
                Some(2),
                "`1.0` is not a whole version",
            ),
            (
                "let package = Package(dependencies: [\n.package(from: \"1.0.0\")\n])\n",
                Some(2),
                "`.package(from: \"1.0.0\")`",
            ),
            (
                "let package = Package(name: \"a\"\n",
                Some(1),
                "the `(` is not closed",
            ),
            (
                "let package = Package(name: \"a)\n",
                Some(1),
                "the text is not closed",
            ),
        ],
    );
}

#[test]
fn edits_keep_everything_else() {
    let wrap = |dependencies: &str| {
        format!(
            "import PackageDescription\n\nlet package = Package(\n    name: \"a\",\n{dependencies}    targets: []\n)\n"
        )
    };
    let log = "https://github.com/apple/swift-log";
    let line = |requirement: &str| {
        format!("    dependencies: [\n        .package(url: \"{log}\", {requirement}),\n    ],\n")
    };
    let edit = |before: &str, change, after: Result<&str, &str>| {
        let written = after.map(wrap);
        let expected = written.as_deref().map_err(|message| *message);
        edits(
            &PackageSwift,
            &[Edit {
                before: &wrap(before),
                change,
                after: expected,
            }],
        );
    };
    edit("", Add(log, "1.6.0", ""), Ok(&line("from: \"1.6.0\"")));
    edit(
        "    dependencies: [],\n",
        Add(log, "= 1.6.0", ""),
        Ok(&line("exact: \"1.6.0\"")),
    );
    for (requirement, code) in [
        (">= 1.6.0, < 2.0.0", "from: \"1.6.0\""),
        (">=1.6.0,<1.7.0", ".upToNextMinor(from: \"1.6.0\")"),
        (">= 1.6.0, < 1.9.0", "\"1.6.0\"..<\"1.9.0\""),
        (">= 1.6.0, <= 1.9.0", "\"1.6.0\"...\"1.9.0\""),
        ("== 1.6.1", "exact: \"1.6.1\""),
    ] {
        for name in [
            "swift-log",
            "apple/swift-log",
            "https://github.com/Apple/swift-log.git",
        ] {
            edit(
                &line("from: \"1.0.0\""),
                Require(name, requirement),
                Ok(&line(code)),
            );
            edit(
                &line("from: \"1.0.0\""),
                Add(name, requirement, ""),
                Ok(&line(code)),
            );
        }
    }
    edit(
        "    dependencies: [.package(id: \"a.b\", from: \"1.0.0\")],\n",
        Add("c.d", "1.0.0", ""),
        Ok(
            "    dependencies: [.package(id: \"a.b\", from: \"1.0.0\"), .package(id: \"c.d\", from: \"1.0.0\")],\n",
        ),
    );
    edit(
        "    dependencies: [.package(id: \"a.b\", from: \"1.0.0\"), .package(path: \"c\")],\n",
        Remove("c"),
        Ok("    dependencies: [.package(id: \"a.b\", from: \"1.0.0\")],\n"),
    );
    edit(
        &line("from: \"1.0.0\""),
        Remove("swift-log"),
        Ok("    dependencies: [\n    ],\n"),
    );
    edit(
        &line("branch: \"main\""),
        Require("swift-log", "1.0.0"),
        Err("It uses branch: \"main\""),
    );
    edit(
        "",
        Remove("swift-log"),
        Err("\"swift-log\" is not in the manifest"),
    );
    edit(
        &line("from: \"1.0.0\""),
        Remove("log"),
        Err("\"log\" is not in the manifest"),
    );
    edit(
        "",
        Add(log, "1.6.0", "dev"),
        Err("Package.swift has no groups"),
    );
    edit(
        "",
        Add("swift-log", "1.6.0", ""),
        Err("Write the whole address"),
    );
    edit("", Add("https://a/\"b", "1.6.0", ""), Err("dx can't write"));
    for requirement in [
        "",
        "1.6",
        "^1.6.0",
        ">= 1.6.0",
        ">= 1.6.0, 2",
        "18446744073709551615.0.0",
    ] {
        edit("", Add(log, requirement, ""), Err("can't take the version"));
    }
    edits(
        &PackageSwift,
        &[
            Edit {
                before: SERVER,
                change: Remove("vapor"),
                after: Err("a target still uses `Vapor` from `https://github.com/vapor/vapor.git`"),
            },
            Edit {
                before: "let package = Package(name: \"a\")\n",
                change: Add("a.b", "1.0.0", ""),
                after: Ok(
                    "let package = Package(name: \"a\", dependencies: [.package(id: \"a.b\", from: \"1.0.0\")])\n",
                ),
            },
        ],
    );
}

#[test]
fn a_new_package_swift_takes_packages() {
    for (project, name) in [("My App", "My App"), ("a\"\\b\n", "ab"), (" ", "app")] {
        let text = PackageSwift::template(project);
        assert!(text.contains(&format!("    name: \"{name}\",\n")), "{text}");
        reads(&PackageSwift, &text, &[]);
    }
}

#[test]
fn broken_input_never_panics() {
    survives_broken_input(&PackageSwift, SERVER, "https://github.com/a/new");
}

#[test]
fn a_new_version_keeps_the_kind_of_requirement() {
    for (requirement, moved) in [
        ("= 4.0.0", Some("= 4.2.1")),
        (">= 1.2.0, < 2.0.0", Some(">= 4.2.1, < 5.0.0")),
        (">= 1.2.0, < 1.3.0", Some(">= 4.2.1, < 4.3.0")),
        (">= 1.2.0, < 1.9.0", None),
        (">= 1.2.0, <= 1.9.0", None),
        ("", None),
    ] {
        assert_eq!(
            PackageSwift::moved(requirement, "4.2.1").as_deref(),
            moved,
            "{requirement}"
        );
    }
}
