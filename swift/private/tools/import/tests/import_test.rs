#[cfg(test)]
mod tests {
    use std::env;

    use dx_import::{Imported, Request};
    use dx_test_scratch::{tempdir, write_file};
    use dx_testing::resolve_runfiles;

    const LOGIC: &str = r#"// swift-tools-version: 6.1
import PackageDescription

let base = "https://github.com/apple/"
let package = Package(
    name: "own",
    platforms: [.macOS(.v13)],
    products: [.library(name: "own", targets: ["own"])],
    traits: [.trait(name: "Z", enabledTraits: ["X"]), "X", .default(enabledTraits: ["Z"])],
    dependencies: ["swift-log", "swift-nio"].map { .package(url: base + $0, from: "1.2.0") } + [
        .package(url: base + "exact", exact: "2.0.0-beta.1"),
        .package(url: base + "main", branch: "main"),
        .package(url: base + "pinned", revision: "abc"),
        .package(url: base + "traits", "1.0.0"..<"1.5.0", traits: ["X", .defaults, .trait(name: "Y", condition: .when(traits: ["Z"]))]),
        .package(id: "mona.link", .upToNextMinor(from: "1.2.0")),
        .package(path: "../near"),
    ],
    targets: ["own", "extra"].map { .target(name: $0, exclude: ["notes.txt"], swiftSettings: [.define("FAST")]) } + [
        .executableTarget(name: "run", path: "Examples/run", sources: ["main.swift"], resources: [.copy("data"), .process("icons")]),
        .testTarget(name: "ownTests", dependencies: ["own"]),
        .plugin(name: "tool", capability: .buildTool()),
        .target(name: "gone"),
    ],
    cLanguageStandard: .c11,
    cxxLanguageStandard: .gnucxx17
)
"#;

    const LOGIC_OUT: &str = r#"// swift-tools-version: 6.1.0
import PackageDescription

let package = Package(
    name: "own",
    traits: [.default(enabledTraits: ["Z"]), "X", .trait(name: "Z", enabledTraits: ["X"])],
    dependencies: [
        .package(url: "https://github.com/apple/exact", exact: "2.0.0-beta.1"),
        .package(url: "https://github.com/apple/main", branch: "main"),
        .package(url: "https://github.com/apple/pinned", revision: "abc"),
        .package(url: "https://github.com/apple/swift-log", from: "1.2.0"),
        .package(url: "https://github.com/apple/swift-nio", from: "1.2.0"),
        .package(url: "https://github.com/apple/traits", "1.0.0"..<"1.5.0", traits: ["X", .trait(name: "Y", condition: .when(traits: ["Z"])), .defaults]),
        .package(id: "mona.link", .upToNextMinor(from: "1.2.0")),
    ],
    targets: [
        .target(name: "extra", path: "app/Source/extra", exclude: ["notes.txt"]),
        .target(name: "own", path: "app/Sources/own", exclude: ["notes.txt"]),
        .testTarget(name: "ownTests", path: "app/Tests"),
        .executableTarget(name: "run", path: "app/Examples/run", sources: ["main.swift"], resources: [.copy("data")]),
    ]
)
"#;

    const CHILD: &str = r#"// swift-tools-version: 5.9
import PackageDescription
let package = Package(name: "child", dependencies: [.package(url: "https://github.com/apple/swift-log.git", from: "1.0.0")])
"#;

    const PARENT: &str = r#"// swift-tools-version: 5.10
import PackageDescription
let package = Package(name: "parent", dependencies: [.package(url: "https://github.com/apple/swift-log", from: "1.4.0")], targets: [.target(name: "Parent")], swiftLanguageVersions: [.v4_2, .v5])
"#;

    const PARENT_OUT: &str = r#"// swift-tools-version: 5.10.0
import PackageDescription

let package = Package(
    name: "parent",
    dependencies: [
        .package(url: "https://github.com/apple/swift-log", from: "1.4.0"),
    ],
    targets: [
        .target(name: "Parent"),
    ],
    swiftLanguageVersions: [.v4_2, .v5]
)
"#;

    fn import(files: &[(&str, &str)], asked: &[&str]) -> Result<Imported, String> {
        let dir = tempdir("swift-import-");
        for (rel, text) in files {
            write_file(dir.path(), rel, text);
        }
        let swift = resolve_runfiles(&env::var("SWIFT").unwrap());
        let request = Request {
            files: asked.iter().map(|&file| file.to_owned()).collect(),
            root: dir.path().to_path_buf(),
        };
        swift_import::import(&swift, &request).map_err(|error| error.to_string())
    }

    fn left(imported: &Imported) -> Vec<String> {
        imported
            .unmoved
            .iter()
            .map(|entry| format!("{}: {}", entry.file, entry.what))
            .collect()
    }

    #[test]
    fn swift_reads_the_packages_and_dx_writes_them_plain() {
        let logic = import(
            &[
                ("app/Package.swift", LOGIC),
                ("app/Package.resolved", "{}\n"),
                ("app/Source/extra/extra.swift", ""),
                ("app/Sources/own/own.swift", ""),
                ("app/Tests/own.swift", ""),
            ],
            &["app/Package.swift"],
        )
        .unwrap();
        assert_eq!(logic.manifest, LOGIC_OUT);
        assert_eq!(
            left(&logic),
            [
                "app/Package.swift: the language standards c11, gnu++17",
                "app/Package.swift: the package near",
                "app/Package.swift: the products, platforms",
                "app/Package.swift: the targets tool, gone",
                "app/Package.swift: the build settings of own, extra",
                "app/Package.swift: the processed or embedded resources of run",
            ]
        );
        assert_eq!(
            logic.extra,
            [("Package.resolved".to_owned(), "{}\n".to_owned())].into()
        );

        let nested = import(
            &[("Package.swift", PARENT), ("sub/Package.swift", CHILD)],
            &["Package.swift", "sub/Package.swift"],
        )
        .unwrap();
        assert_eq!(nested.manifest, PARENT_OUT);
        assert_eq!(
            left(&nested),
            ["sub/Package.swift: https://github.com/apple/swift-log >= 1.0.0, < 2.0.0"]
        );
    }

    #[test]
    fn a_manifest_that_declares_by_system_is_not_rewritten_from_one_system() {
        let text = concat!(
            "// swift-tools-version: 6.0\nimport PackageDescription\n",
            "let package = Package(name: \"demo\", targets: [.target(name: \"Demo\")])\n",
            "#if os(macOS)\npackage.targets.append(.target(name: \"Mac\"))\n#endif\n",
        );
        let alone = import(&[("Package.swift", text)], &["Package.swift"]).unwrap();
        assert_eq!(alone.manifest, "");
        assert_eq!(
            left(&alone),
            ["Package.swift: what it declares only on some systems"]
        );

        let merged = import(
            &[("Package.swift", PARENT), ("sub/Package.swift", text)],
            &["Package.swift", "sub/Package.swift"],
        )
        .unwrap();
        assert!(left(&merged).contains(
            &"sub/Package.swift: the targets and dependencies it declares only on other systems"
                .to_owned()
        ));
    }

    #[test]
    fn a_package_swift_that_swift_refuses_is_an_error_that_names_it() {
        for (text, reason) in [("missing()\n", "missing"), ("", "package")] {
            let text = format!("// swift-tools-version: 6.0\nimport PackageDescription\n{text}");
            let error =
                import(&[("app/Package.swift", &text)], &["app/Package.swift"]).unwrap_err();
            assert!(error.starts_with("app/Package.swift: "), "{error}");
            assert!(error.contains(reason), "{error}");
        }
    }
}
