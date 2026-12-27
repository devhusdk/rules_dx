use crate::{
    CargoToml, ComposerJson, DEV, Error, Format, GoMod, NORMAL, New, PackageJson, PackagesProps,
    Pyproject,
};

const CARGO: &str = r#"[package]
name = "demo"

[dependencies]
# keep me
anyhow = "1" # errors
serde = { version = "1.0", features = ["derive"] }
zlib.workspace = true

[dev-dependencies]
serde = "1.0"

[dev-dependencies.insta]
version = "1"
features = ["json"]

[target.'cfg(unix)'.dependencies]
libc = "0.2"
"#;
const GO: &str = "module example.com/demo\n\ngo 1.24\n\nrequire (\n\texample.com/a v1.0.0 // indirect\n\texample.com/b v1.2.0\n)\n";
const NPM: &str = r#"{
  "name": "demo",
  "dependencies": {
    "react": "^19.0.0",
    "zod": "3"
  },
  "devDependencies": { "react": "19", "vitest": "1" },
  "type": "module"
}
"#;
const NUGET: &str = r#"<Project>
  <PropertyGroup>
    <TargetFramework>net10.0</TargetFramework>
    <XunitVersion>4.0.4</XunitVersion>
  </PropertyGroup>
  <ItemGroup>
    <PackageVersion Include="xunit.v3" Version="$(XunitVersion)" />
    <PackageVersion Include="NUnit" Version="[5.0.0]" /> <!-- why -->
  </ItemGroup>
</Project>
"#;
const COMPOSER: &str = r#"{
    "name": "acme/demo",
    "require": {
        "php": ">=8.2",
        "psr/log": "^1.1"
    },
    "require-dev": { "phpunit/phpunit": "~10.0.1" }
}
"#;
const PY: &str = r#"[project]
name = "demo"
dependencies = [
    "anyio>=4",  # io
    "Typing_Extensions[extra] >=4.0, <5 ; python_version < '3.12'",
]

[project.optional-dependencies]
web = ["flask==3.0.0"]

[dependency-groups]
dev = ["pytest==8.0.0", "ruff>=0.1"]
"#;

fn formats() -> [(&'static dyn Format, &'static str); 6] {
    [
        (&CargoToml, CARGO),
        (&ComposerJson, COMPOSER),
        (&GoMod, GO),
        (&PackageJson, NPM),
        (&PackagesProps, NUGET),
        (&Pyproject, PY),
    ]
}

type Edit = Box<dyn Fn(&dyn Format, &str) -> Result<String, Error>>;
type EditCase = (
    &'static dyn Format,
    &'static str,
    Edit,
    Vec<(&'static str, &'static str)>,
);

#[test]
fn reads_group_name_requirement_and_line() {
    let cases: [(&dyn Format, &str, &[&str]); 6] = [
        (
            &CargoToml,
            CARGO,
            &[
                "6||anyhow|1|",
                "7||serde|1.0|features = [\"derive\"]",
                "8||zlib||workspace = true",
                "11|dev|serde|1.0|",
                "13|dev|insta|1|features = [\"json\"]",
                "18||libc|0.2|target = cfg(unix)",
            ],
        ),
        (
            &ComposerJson,
            COMPOSER,
            &[
                "4||php|>=8.2|",
                "5||psr/log|^1.1|",
                "7|dev|phpunit/phpunit|~10.0.1|",
            ],
        ),
        (
            &GoMod,
            GO,
            &[
                "6||example.com/a|v1.0.0|// indirect",
                "7||example.com/b|v1.2.0|",
            ],
        ),
        (
            &PackageJson,
            NPM,
            &[
                "4||react|^19.0.0|",
                "5||zod|3|",
                "7|dev|react|19|",
                "7|dev|vitest|1|",
            ],
        ),
        (
            &PackagesProps,
            NUGET,
            &["7||xunit.v3|4.0.4|", "8||NUnit|[5.0.0]|"],
        ),
        (
            &Pyproject,
            PY,
            &[
                "4||anyio|>=4|",
                "5||Typing_Extensions|>=4.0, <5|[extra] ; python_version < '3.12'",
                "9|extra:web|flask|==3.0.0|",
                "12|dev|pytest|==8.0.0|",
                "12|dev|ruff|>=0.1|",
            ],
        ),
    ];
    for (format, text, expected) in cases {
        let manifest = format.read(text).expect("manifest");
        let found: Vec<String> = manifest
            .dependencies
            .iter()
            .map(|dep| {
                format!(
                    "{}|{}|{}|{}|{}",
                    dep.line,
                    dep.group,
                    dep.name,
                    dep.requirement,
                    dep.options.join(" ")
                )
            })
            .collect();
        assert_eq!(found, expected);
    }
}

#[test]
fn edits_change_only_the_named_package() {
    let add = |group, name, requirement| {
        move |format: &dyn Format, text: &str| {
            format.add(
                text,
                &New {
                    group,
                    name,
                    requirement,
                },
            )
        }
    };
    let remove = |name| move |format: &dyn Format, text: &str| format.remove(text, name);
    let set = |name, requirement| {
        move |format: &dyn Format, text: &str| format.set_requirement(text, name, requirement)
    };
    let cases: Vec<EditCase> = vec![
        (
            &CargoToml,
            CARGO,
            Box::new(add(NORMAL, "log", "0.4")),
            vec![("serde = { version", "log = \"0.4\"\nserde = { version")],
        ),
        (
            &CargoToml,
            CARGO,
            Box::new(add(DEV, "serde", "2")),
            vec![("serde = \"1.0\"", "serde = \"2\"")],
        ),
        (
            &CargoToml,
            "[package]\nname = \"a\"\n",
            Box::new(add(DEV, "log", "1")),
            vec![(
                "name = \"a\"\n",
                "name = \"a\"\n\n[dev-dependencies]\nlog = \"1\"\n",
            )],
        ),
        (
            &CargoToml,
            CARGO,
            Box::new(remove("anyhow")),
            vec![("anyhow = \"1\" # errors\n", "")],
        ),
        (
            &CargoToml,
            CARGO,
            Box::new(remove("zlib")),
            vec![("zlib.workspace = true\n", "")],
        ),
        (
            &CargoToml,
            CARGO,
            Box::new(remove("insta")),
            vec![(
                "[dev-dependencies.insta]\nversion = \"1\"\nfeatures = [\"json\"]\n",
                "",
            )],
        ),
        (
            &CargoToml,
            CARGO,
            Box::new(set("serde", "2.0")),
            vec![
                ("version = \"1.0\"", "version = \"2.0\""),
                ("serde = \"1.0\"", "serde = \"2.0\""),
            ],
        ),
        (
            &ComposerJson,
            COMPOSER,
            Box::new(add(NORMAL, "acme/a", "^1.2.0")),
            vec![("\"^1.1\"\n", "\"^1.1\",\n        \"acme/a\": \"^1.2.0\"\n")],
        ),
        (
            &ComposerJson,
            COMPOSER,
            Box::new(remove("psr/log")),
            vec![(",\n        \"psr/log\": \"^1.1\"", "")],
        ),
        (
            &GoMod,
            GO,
            Box::new(add(NORMAL, "example.com/c", "v0.1.0")),
            vec![("b v1.2.0\n", "b v1.2.0\n\texample.com/c v0.1.0\n")],
        ),
        (
            &GoMod,
            GO,
            Box::new(remove("example.com/b")),
            vec![("\texample.com/b v1.2.0\n", "")],
        ),
        (
            &GoMod,
            GO,
            Box::new(set("example.com/b", "v1.3.0")),
            vec![("b v1.2.0", "b v1.3.0")],
        ),
        (
            &PackageJson,
            NPM,
            Box::new(add(NORMAL, "vue", "3")),
            vec![("\"zod\": \"3\"\n", "\"zod\": \"3\",\n    \"vue\": \"3\"\n")],
        ),
        (
            &PackageJson,
            NPM,
            Box::new(add(DEV, "vue", "3")),
            vec![("\"1\" }", "\"1\", \"vue\": \"3\" }")],
        ),
        (
            &PackageJson,
            NPM,
            Box::new(add("peer", "vue", "3")),
            vec![(
                "\"1\" },\n",
                "\"1\" },\n  \"peerDependencies\": {\n    \"vue\": \"3\"\n  },\n",
            )],
        ),
        (
            &PackageJson,
            "{\n  \"name\": \"a\",\n  \"dependencies\": {}\n}\n",
            Box::new(add(NORMAL, "vue", "3")),
            vec![("{}", "{\n    \"vue\": \"3\"\n  }")],
        ),
        (
            &PackageJson,
            NPM,
            Box::new(remove("zod")),
            vec![(",\n    \"zod\": \"3\"", "")],
        ),
        (
            &PackageJson,
            NPM,
            Box::new(remove("react")),
            vec![
                ("    \"react\": \"^19.0.0\",\n", ""),
                ("\"react\": \"19\", ", ""),
            ],
        ),
        (
            &PackageJson,
            NPM,
            Box::new(remove("vitest")),
            vec![(", \"vitest\": \"1\"", "")],
        ),
        (
            &PackageJson,
            NPM,
            Box::new(set("react", "20")),
            vec![("\"^19.0.0\"", "\"20\""), ("\"19\"", "\"20\"")],
        ),
        (
            &PackagesProps,
            NUGET,
            Box::new(add(NORMAL, "Moq", "4.20.72")),
            vec![(
                "\"[5.0.0]\" />",
                "\"[5.0.0]\" />\n    <PackageVersion Include=\"Moq\" Version=\"4.20.72\" />",
            )],
        ),
        (
            &PackagesProps,
            "<Project>\n</Project>\n",
            Box::new(add(NORMAL, "Moq", "4.20.72")),
            vec![(
                "<Project>\n",
                "<Project>\n  <ItemGroup>\n    <PackageVersion Include=\"Moq\" Version=\"4.20.72\" />\n  </ItemGroup>\n",
            )],
        ),
        (
            &PackagesProps,
            NUGET,
            Box::new(add(NORMAL, "nunit", "5.1.0")),
            vec![("[5.0.0]", "[5.1.0]")],
        ),
        (
            &PackagesProps,
            NUGET,
            Box::new(set("xunit.v3", "4.1.0")),
            vec![("4.0.4", "4.1.0")],
        ),
        (
            &PackagesProps,
            NUGET,
            Box::new(remove("XUnit.v3")),
            vec![(
                "    <PackageVersion Include=\"xunit.v3\" Version=\"$(XunitVersion)\" />\n",
                "",
            )],
        ),
        (
            &PackagesProps,
            NUGET,
            Box::new(remove("NUnit")),
            vec![(
                "<PackageVersion Include=\"NUnit\" Version=\"[5.0.0]\" />",
                "",
            )],
        ),
        (
            &Pyproject,
            PY,
            Box::new(add(NORMAL, "attrs", ">=25")),
            vec![("'3.12'\",\n", "'3.12'\",\n    \"attrs>=25\",\n")],
        ),
        (
            &Pyproject,
            "[project]\ndependencies = [\n  \"a\" # why\n]\n",
            Box::new(add(NORMAL, "b", ">=1")),
            vec![("\"a\" # why\n", "\"a\", # why\n  \"b>=1\"\n")],
        ),
        (
            &Pyproject,
            PY,
            Box::new(add("lint", "mypy", ">=1")),
            vec![("0.1\"]\n", "0.1\"]\nlint = [\"mypy>=1\"]\n")],
        ),
        (
            &Pyproject,
            PY,
            Box::new(add("extra:web", "gunicorn", ">=23")),
            vec![("3.0.0\"]", "3.0.0\", \"gunicorn>=23\"]")],
        ),
        (
            &Pyproject,
            PY,
            Box::new(remove("typing-extensions")),
            vec![(
                "    \"Typing_Extensions[extra] >=4.0, <5 ; python_version < '3.12'\",\n",
                "",
            )],
        ),
        (
            &Pyproject,
            PY,
            Box::new(remove("anyio")),
            vec![("    \"anyio>=4\",  # io\n", "")],
        ),
        (
            &Pyproject,
            PY,
            Box::new(remove("flask")),
            vec![("\"flask==3.0.0\"", "")],
        ),
        (
            &Pyproject,
            PY,
            Box::new(set("typing.extensions", ">=4.9")),
            vec![("[extra] >=4.0, <5 ;", "[extra]>=4.9 ;")],
        ),
    ];
    for (format, text, edit, changes) in cases {
        let expected = changes
            .iter()
            .fold(text.to_owned(), |all, (old, new)| all.replacen(old, new, 1));
        assert_eq!(edit(format, text).expect("edit"), expected);
        let windows = text.replace('\n', "\r\n");
        assert_eq!(
            edit(format, &windows).expect("edit").replace("\r\n", "\n"),
            expected
        );
    }
}

#[test]
fn an_absent_package_and_a_broken_manifest_are_errors() {
    for (format, text) in formats() {
        for result in [
            format.remove(text, "absent"),
            format.set_requirement(text, "absent", "1"),
        ] {
            let error = result.expect_err("absent");
            assert_eq!(error.message, "\"absent\" is not in the manifest");
        }
        let broken = format!("{text}((");
        assert!(format.read(&broken).is_err(), "{broken}");
        assert!(format.remove(&broken, "absent").is_err(), "{broken}");
    }
}

#[test]
fn what_a_format_cannot_hold_is_refused() {
    let new = New {
        group: "nope",
        name: "a",
        requirement: "1",
    };
    let cases: [(&str, Result<String, Error>); 9] = [
        (
            "use one of: dev, build, workspace",
            CargoToml.add(CARGO, &new),
        ),
        ("use one of: dev", ComposerJson.add(COMPOSER, &new)),
        ("no dependency groups", GoMod.add(GO, &new)),
        (
            "use one of: dev, peer, optional",
            PackageJson.add(NPM, &new),
        ),
        ("no dependency groups", PackagesProps.add(NUGET, &new)),
        (
            "on line 9",
            PackagesProps.add(
                NUGET,
                &New {
                    group: NORMAL,
                    name: "a\"b",
                    requirement: "1.0.0",
                },
            ),
        ),
        (
            "inherits the workspace version",
            CargoToml.set_requirement(CARGO, "zlib", "1"),
        ),
        (
            "line 3: \"a\" is a direct reference",
            Pyproject.set_requirement(
                "[project]\n\ndependencies = [\"a @ https://example.com/a.whl\"]\n",
                "a",
                ">=1",
            ),
        ),
        (
            "requirement is not a string",
            PackageJson.set_requirement("{\"dependencies\": {\"a\": 1}}", "a", "1"),
        ),
    ];
    for (expected, result) in cases {
        let error = result.expect_err(expected).to_string();
        assert!(error.contains(expected), "{error}");
    }
}
