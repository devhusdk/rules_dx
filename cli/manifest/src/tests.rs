use crate::{
    Cabal, CargoToml, CatalogBundle, CatalogLibrary, ComposerJson, DEV, Error, Format, GoMod,
    JuliaProject, NORMAL, New, Opam, PackageJson, PackagesProps, Pubspec, Pyproject,
    VersionCatalog, amend_catalog,
};

const CABAL: &str = "cabal-version: 3.0
name: demo
library
  build-depends:
      base >=4 && <5
    , aeson ^>=2.2 -- json
    , text

test-suite spec
  build-depends: base, hspec ==2.*";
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
const JULIA: &str = r#"name = "Demo"

[deps]
JSON = "682c06a0-de6a-54ab-a142-c8b1cf79cde6"
Test = "8dfed614-e22c-5e08-85e1-65c5234f0b40"

[compat]
JSON = "0.21" # data
julia = "1.10"
"#;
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
const OPAM: &str = r#"opam-version: "2.0"
depends: [
  "ocaml"
  "fmt" {>= "0.9"} # print
  "alcotest" {with-test & >= "1.7"}
  "lwt" {>= "5" & < "6"}
]
build: ["dune" "build"]
"#;
const PUB: &str = r#"name: demo
dependencies:
  # keep me
  args: ^2.4.0 # flags
  flutter:
    sdk: flutter
  http:
    hosted: https://pub.example.com
    version: '>=1.0.0 <2.0.0'

dev_dependencies:
  test: "1.25.0"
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
const CATALOG: &str = r#"[versions]
# shared
junit = "5.11.0"
kotlin = "2.0.0"

[libraries]
guava = "com.google.guava:guava:33.0.0-jre"
junit-api = { module = "org.junit.jupiter:junit-jupiter-api", version.ref = "junit" }
kotlin-stdlib = { group = "org.jetbrains.kotlin", name = "kotlin-stdlib", version.ref = "kotlin" }
slf4j-api = { module = "org.slf4j:slf4j-api", version = "2.0.0", classifier = "x" } # logs

[bundles]
test = ["junit-api", "guava"]

[plugins]
kotlin-jvm = { id = "org.jetbrains.kotlin.jvm", version.ref = "kotlin" }
"#;

fn formats() -> [(&'static dyn Format, &'static str); 11] {
    [
        (&Cabal, CABAL),
        (&CargoToml, CARGO),
        (&ComposerJson, COMPOSER),
        (&GoMod, GO),
        (&JuliaProject, JULIA),
        (&Opam, OPAM),
        (&PackageJson, NPM),
        (&PackagesProps, NUGET),
        (&Pubspec, PUB),
        (&Pyproject, PY),
        (&VersionCatalog, CATALOG),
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
    let cases: [(&dyn Format, &str, &[&str]); 11] = [
        (
            &Cabal,
            CABAL,
            &[
                "5||base|>=4 && <5|",
                "6||aeson|^>=2.2|",
                "7||text||",
                "10|dev|base||",
                "10|dev|hspec|==2.*|",
            ],
        ),
        (
            &JuliaProject,
            JULIA,
            &[
                "4||JSON|0.21|682c06a0-de6a-54ab-a142-c8b1cf79cde6",
                "5||Test||8dfed614-e22c-5e08-85e1-65c5234f0b40",
            ],
        ),
        (
            &Opam,
            OPAM,
            &[
                "3||ocaml||",
                "4||fmt|>= 0.9|",
                "5|dev|alcotest|>= 1.7|with-test & >= \"1.7\"",
                "6||lwt|>= 5 < 6|>= \"5\" & < \"6\"",
            ],
        ),
        (
            &Pubspec,
            PUB,
            &[
                "4||args|^2.4.0|",
                "5||flutter||sdk: flutter",
                "7||http|>=1.0.0 <2.0.0|hosted: https://pub.example.com",
                "12|dev|test|1.25.0|",
            ],
        ),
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
        (
            &VersionCatalog,
            CATALOG,
            &[
                "7||com.google.guava:guava|33.0.0-jre|",
                "8||org.junit.jupiter:junit-jupiter-api|5.11.0|",
                "9||org.jetbrains.kotlin:kotlin-stdlib|2.0.0|",
                "10||org.slf4j:slf4j-api|2.0.0|classifier = \"x\"",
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
                    id: "uuid",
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
            &Cabal,
            CABAL,
            Box::new(add(NORMAL, "lens", "^>=5.3")),
            vec![("    , text\n", "    , text\n    , lens ^>=5.3\n")],
        ),
        (
            &Cabal,
            CABAL,
            Box::new(add(DEV, "lens", "^>=5.3")),
            vec![("==2.*", "==2.*, lens ^>=5.3")],
        ),
        (
            &Cabal,
            CABAL,
            Box::new(add(NORMAL, "aeson", "^>=2.3")),
            vec![("^>=2.2", "^>=2.3")],
        ),
        (
            &Cabal,
            "cabal-version: >= 1.10\nlibrary\n  build-depends: base\n",
            Box::new(add(NORMAL, "lens", "^>=0.8.1")),
            vec![("base\n", "base, lens >=0.8.1 && <0.9\n")],
        ),
        (
            &Cabal,
            "library\n  build-depends:\n    base,\n    text -- why\n",
            Box::new(add(NORMAL, "lens", ">=5")),
            vec![("text -- why\n", "text, -- why\n    lens >=5\n")],
        ),
        (
            &Cabal,
            CABAL,
            Box::new(remove("aeson")),
            vec![("    , aeson ^>=2.2 -- json\n", "")],
        ),
        (
            &Cabal,
            CABAL,
            Box::new(remove("base")),
            vec![("base >=4 && <5\n    , ", ""), ("base, ", "")],
        ),
        (
            &Cabal,
            "library\n  build-depends:\n    base, -- why\n    text\n",
            Box::new(remove("text")),
            vec![("base, -- why\n    text\n", "base -- why\n")],
        ),
        (
            &Cabal,
            "library\n  build-depends: base\n  ghc-options: -Wall\n",
            Box::new(remove("base")),
            vec![("  build-depends: base\n", "")],
        ),
        (
            &Cabal,
            CABAL,
            Box::new(set("text", ">=2")),
            vec![(", text\n", ", text >=2\n")],
        ),
        (
            &JuliaProject,
            JULIA,
            Box::new(add(NORMAL, "CSV", "0.10")),
            vec![
                ("[deps]\n", "[deps]\nCSV = \"uuid\"\n"),
                ("[compat]\n", "[compat]\nCSV = \"0.10\"\n"),
            ],
        ),
        (
            &JuliaProject,
            "name = \"Demo\"\n",
            Box::new(add(NORMAL, "CSV", "0.10")),
            vec![(
                "Demo\"\n",
                "Demo\"\n\n[deps]\nCSV = \"uuid\"\n\n[compat]\nCSV = \"0.10\"\n",
            )],
        ),
        (
            &JuliaProject,
            JULIA,
            Box::new(remove("JSON")),
            vec![
                ("JSON = \"682c06a0-de6a-54ab-a142-c8b1cf79cde6\"\n", ""),
                ("JSON = \"0.21\" # data\n", ""),
            ],
        ),
        (
            &JuliaProject,
            JULIA,
            Box::new(set("JSON", "0.22")),
            vec![("\"0.21\" # data", "\"0.22\" # data")],
        ),
        (
            &Opam,
            OPAM,
            Box::new(add(NORMAL, "dune", ">= 3.0")),
            vec![("< \"6\"}\n", "< \"6\"}\n  \"dune\" {>= \"3.0\"}\n")],
        ),
        (
            &Opam,
            OPAM,
            Box::new(add(DEV, "dune", ">= 3.0")),
            vec![(
                "< \"6\"}\n",
                "< \"6\"}\n  \"dune\" {with-test & >= \"3.0\"}\n",
            )],
        ),
        (
            &Opam,
            "depends: [\"a\" \"b\" {= \"1\"}]\n",
            Box::new(add(NORMAL, "c", ">= 3")),
            vec![("\"1\"}]", "\"1\"} \"c\" {>= \"3\"}]")],
        ),
        (
            &Opam,
            "depends: [\"a\" \"b\" {= \"1\"}]\n",
            Box::new(remove("a")),
            vec![("\"a\" ", "")],
        ),
        (
            &Opam,
            "depends: \"a\"\n",
            Box::new(remove("a")),
            vec![("\"a\"", "[]")],
        ),
        (
            &Opam,
            "synopsis: \"a\"\n",
            Box::new(add(NORMAL, "c", ">= 3")),
            vec![("\"a\"\n", "\"a\"\ndepends: [\n  \"c\" {>= \"3\"}\n]\n")],
        ),
        (
            &Opam,
            OPAM,
            Box::new(remove("fmt")),
            vec![("  \"fmt\" {>= \"0.9\"} # print\n", "")],
        ),
        (
            &Opam,
            OPAM,
            Box::new(set("alcotest", "= 1.8")),
            vec![(">= \"1.7\"", "= \"1.8\"")],
        ),
        (
            &Opam,
            OPAM,
            Box::new(set("ocaml", ">= 5")),
            vec![("\"ocaml\"", "\"ocaml\" {>= \"5\"}")],
        ),
        (
            &Pubspec,
            PUB,
            Box::new(add(NORMAL, "collection", "^1.19.0")),
            vec![("# flags\n", "# flags\n  collection: ^1.19.0\n")],
        ),
        (
            &Pubspec,
            PUB,
            Box::new(add(DEV, "test", "^1.26.0")),
            vec![("\"1.25.0\"", "\"^1.26.0\"")],
        ),
        (
            &Pubspec,
            "name: demo\ndependencies:\n",
            Box::new(add(NORMAL, "a", ">=1.0.0 <2.0.0")),
            vec![("dependencies:\n", "dependencies:\n  a: '>=1.0.0 <2.0.0'\n")],
        ),
        (
            &Pubspec,
            "name: demo\n",
            Box::new(add(DEV, "a", "^1.0.0")),
            vec![("demo\n", "demo\n\ndev_dependencies:\n  a: ^1.0.0\n")],
        ),
        (
            &Pubspec,
            PUB,
            Box::new(remove("http")),
            vec![(
                "  http:\n    hosted: https://pub.example.com\n    version: '>=1.0.0 <2.0.0'\n",
                "",
            )],
        ),
        (
            &Pubspec,
            PUB,
            Box::new(set("http", "^1.2.0")),
            vec![("'>=1.0.0 <2.0.0'", "'^1.2.0'")],
        ),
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
        (
            &VersionCatalog,
            CATALOG,
            Box::new(add(NORMAL, "commons-io:commons-io", "2.22.0")),
            vec![(
                "[libraries]\n",
                "[libraries]\ncommons-io = { module = \"commons-io:commons-io\", version = \"2.22.0\" }\n",
            )],
        ),
        (
            &VersionCatalog,
            CATALOG,
            Box::new(add(NORMAL, "a.b:Guava", "1")),
            vec![(
                "[libraries]\n",
                "[libraries]\na-b-guava = { module = \"a.b:Guava\", version = \"1\" }\n",
            )],
        ),
        (
            &VersionCatalog,
            "",
            Box::new(add(NORMAL, "org.example:plugins", "1")),
            vec![(
                "",
                "[libraries]\norg-example-plugins = { module = \"org.example:plugins\", version = \"1\" }\n",
            )],
        ),
        (
            &VersionCatalog,
            CATALOG,
            Box::new(add(NORMAL, "org.slf4j:slf4j-api", "2.1.0")),
            vec![("2.0.0\", classifier", "2.1.0\", classifier")],
        ),
        (
            &VersionCatalog,
            CATALOG,
            Box::new(set("com.google.guava:guava", "34.0.0-jre")),
            vec![("33.0.0", "34.0.0")],
        ),
        (
            &VersionCatalog,
            CATALOG,
            Box::new(set("org.junit.jupiter:junit-jupiter-api", "5.12.0")),
            vec![("5.11.0", "5.12.0")],
        ),
        (
            &VersionCatalog,
            CATALOG,
            Box::new(remove("org.junit.jupiter:junit-jupiter-api")),
            vec![
                ("junit = \"5.11.0\"\n", ""),
                (
                    "junit-api = { module = \"org.junit.jupiter:junit-jupiter-api\", version.ref = \"junit\" }\n",
                    "",
                ),
                ("\"junit-api\", ", ""),
            ],
        ),
        (
            &VersionCatalog,
            CATALOG,
            Box::new(remove("org.jetbrains.kotlin:kotlin-stdlib")),
            vec![(
                "kotlin-stdlib = { group = \"org.jetbrains.kotlin\", name = \"kotlin-stdlib\", version.ref = \"kotlin\" }\n",
                "",
            )],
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
        id: "",
        name: "a",
        requirement: "1",
    };
    let cases: [(&str, Result<String, Error>); 21] = [
        (
            "use one of: dev, build, workspace",
            CargoToml.add(CARGO, &new),
        ),
        (
            "workspace root with no package",
            CargoToml.add(
                "[workspace]\nmembers = [\"app\"]\n",
                &New {
                    group: NORMAL,
                    ..new
                },
            ),
        ),
        ("use one of: dev", Cabal.add(CABAL, &new)),
        ("use one of: dev", ComposerJson.add(COMPOSER, &new)),
        ("no dependency groups", JuliaProject.add(JULIA, &new)),
        ("use one of: dev", Opam.add(OPAM, &new)),
        ("use one of: dev", Pubspec.add(PUB, &new)),
        (
            "line 6: \"lwt\" has more than one version",
            Opam.set_requirement(OPAM, "lwt", ">= 6"),
        ),
        (
            "line 5: \"flutter\" has no version to change",
            Pubspec.set_requirement(PUB, "flutter", "^1.0.0"),
        ),
        (
            "line 1: the packages are in braces",
            Pubspec.remove("dependencies: {a: ^1.0.0}\n", "a"),
        ),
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
                    id: "",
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
        ("no dependency groups", VersionCatalog.add(CATALOG, &new)),
        (
            "\"a\" is not group:artifact",
            VersionCatalog.add(
                CATALOG,
                &New {
                    group: NORMAL,
                    ..new
                },
            ),
        ),
        (
            "\"a:b\" has no single version to change",
            VersionCatalog.set_requirement(
                "[libraries]\nab = { module = \"a:b\", version.strictly = \"1\" }\n",
                "a:b",
                "2",
            ),
        ),
        (
            "\"a-b-guava\" already names another library",
            VersionCatalog.add(
                "[libraries]\nguava = \"x:guava:1\"\na_b_guava = \"x:y:1\"\n",
                &New {
                    group: NORMAL,
                    id: "",
                    name: "a.b:guava",
                    requirement: "1",
                },
            ),
        ),
    ];
    for (expected, result) in cases {
        let error = result.expect_err(expected).to_string();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn a_new_version_keeps_the_operator() {
    let cases: [(&dyn Format, &str, &str, Option<&str>); 78] = [
        (&CargoToml, "1", "1.2.4", Some("1.2.4")),
        (&CargoToml, "=1.2.3", "1.2.4", Some("=1.2.4")),
        (&CargoToml, "= 1.2.3-rc.1", "1.2.4", Some("= 1.2.4")),
        (&CargoToml, "^1.2", "1.2.4", Some("^1.2.4")),
        (&CargoToml, "~1.2", "1.2.4", Some("~1.2.4")),
        (&CargoToml, ">=1.2", "1.2.4", Some(">=1.2.4")),
        (&CargoToml, ">=1.2, <1.5", "1.2.4", None),
        (&CargoToml, ">=1.2,<1.5", "1.2.4", None),
        (&CargoToml, "<2", "1.2.4", None),
        (&CargoToml, ">1", "1.2.4", None),
        (&CargoToml, "1.2.*", "1.2.4", None),
        (&CargoToml, "*", "1.2.4", None),
        (&GoMod, "v1.2.3", "1.2.4", Some("v1.2.4")),
        (&PackageJson, "18.2.0", "18.3.1", Some("18.3.1")),
        (&PackageJson, "^18", "18.3.1", Some("18.3.1")),
        (&PackageJson, "~18.2.0-rc.1", "18.3.1", Some("18.3.1")),
        (&PackageJson, "=18.2.0", "18.3.1", Some("18.3.1")),
        (&PackageJson, "npm:react@18.2.0", "18.3.1", None),
        (&PackageJson, "github:me/lib#v1", "18.3.1", None),
        (&PackageJson, "me/lib", "18.3.1", None),
        (&PackageJson, "2me/lib", "18.3.1", None),
        (&PackageJson, "git+https://example.com/lib.git", "1", None),
        (&PackageJson, "file:../lib", "18.3.1", None),
        (&PackageJson, "latest", "18.3.1", None),
        (&PackageJson, "18.x", "18.3.1", None),
        (&PackageJson, ">=17 <19", "18.3.1", None),
        (&PackageJson, "17||18", "18.3.1", None),
        (&PackagesProps, "1.2.3", "1.2.4", Some("1.2.4")),
        (&Pyproject, "", "2.32.0", Some(">=2.32.0")),
        (&Pyproject, "==2.31.0", "2.32.0", Some("==2.32.0")),
        (&Pyproject, "===2.31.0", "2.32.0", Some("===2.32.0")),
        (&Pyproject, "~=2.31", "2.32.0", Some("~=2.32.0")),
        (&Pyproject, ">= 2.31", "2.32.0", Some(">= 2.32.0")),
        (&Pyproject, ">=2,<3", "2.32.0", None),
        (&Pyproject, "==2.31.*", "2.32.0", None),
        (&Pyproject, "<3", "2.32.0", None),
        (&Pyproject, "!=2.31.0", "2.32.0", None),
        (&Pyproject, "@ https://example.com/a.whl", "2.32.0", None),
        (
            &VersionCatalog,
            "33.5.0-jre",
            "33.6.0-jre",
            Some("33.6.0-jre"),
        ),
        (
            &VersionCatalog,
            "Finchley.SR1",
            "2020.0.1",
            Some("2020.0.1"),
        ),
        (&VersionCatalog, "[1.0,2.0)", "1.5", None),
        (&VersionCatalog, "]1.0,2.0]", "1.5", None),
        (&VersionCatalog, "(,2.0)", "1.5", None),
        (&VersionCatalog, "1.+", "1.5", None),
        (&VersionCatalog, "latest.release", "1.5", None),
        (&Cabal, "^>=2.2", "2.3.1", Some("^>=2.3.1")),
        (&Cabal, "==2.2.*", "2.3.1", Some("==2.3.*")),
        (
            &Cabal,
            ">=4.18 && <4.21",
            "4.22.0.0",
            Some(">=4.18 && <4.23"),
        ),
        (&Cabal, ">=4 && <5", "5", Some(">=4 && <6")),
        (&Cabal, ">=4 && <=5", "5", None),
        (&Cabal, "", "5", None),
        (&JuliaProject, "", "1.2.3", Some("1.2.3")),
        (&JuliaProject, "^1", "1.2.3", Some("1.2.3")),
        (&JuliaProject, "~1", "1.2.3", Some("~1.2.3")),
        (&JuliaProject, "=1", "1.2.3", Some("=1.2.3")),
        (&JuliaProject, "1, 2", "1.2.3", None),
        (&JuliaProject, ">1", "1.2.3", None),
        (&Opam, ">= 1.7", "1.8", Some(">= 1.8")),
        (&Opam, "= v0.16", "v0.17", Some("= v0.17")),
        (&Opam, ">= 5 < 6", "7", None),
        (&Opam, "", "7", None),
        (&Pubspec, "^1.0.0", "2.0.0", Some("^2.0.0")),
        (&Pubspec, "1.0.0", "2.0.0", Some("2.0.0")),
        (&Pubspec, ">=1.0.0", "2.0.0", Some(">=2.0.0")),
        (&Pubspec, ">=1.0.0 <3.0.0", "2.0.0", Some(">=2.0.0 <3.0.0")),
        (&Pubspec, ">=1.0.0 <2.0.0", "2.1.0", Some(">=2.1.0 <3.0.0")),
        (&Pubspec, ">=1.0.0 <2.0.0", "2.0.0", Some(">=2.0.0 <3.0.0")),
        (
            &Pubspec,
            ">=1.0.0 <2.0.0",
            "2.0.0-dev",
            Some(">=2.0.0-dev <3.0.0"),
        ),
        (&Pubspec, ">=0.1.0 <0.2.0", "0.3.1", Some(">=0.3.1 <0.4.0")),
        (
            &Pubspec,
            ">=1.0.0 <=2.0.0",
            "2.0.0",
            Some(">=2.0.0 <=2.0.0"),
        ),
        (&Pubspec, ">=1.0.0 <=2.0.0", "2.1.0", Some(">=2.1.0 <3.0.0")),
        (
            &Pubspec,
            ">= 1.0.0 < 2.0.0",
            "1.5.0",
            Some(">=1.5.0 < 2.0.0"),
        ),
        (&Pubspec, ">=1.0.0 !=1.5.0", "1.6.0", None),
        (&Opam, "< 13", "13.2.1", None),
        (&Opam, "> 1.0", "2.1", None),
        (&Opam, "<= 13", "13.2.1", Some("<= 13.2.1")),
        (&Pubspec, "any", "2.0.0", None),
        (&Pubspec, "", "2.0.0", None),
    ];
    for (format, requirement, version, expected) in cases {
        assert_eq!(
            format.moved(requirement, version).as_deref(),
            expected,
            "{requirement}"
        );
    }
}

#[test]
fn amending_a_catalog_adds_what_it_lacks_and_marks_its_boms() {
    let library = |module: &str, fields: &[(&'static str, &str)]| CatalogLibrary {
        module: module.to_owned(),
        fields: fields
            .iter()
            .map(|(name, value)| (*name, (*value).to_owned()))
            .collect(),
        pinned: false,
    };
    let pinned = |module: &str| CatalogLibrary {
        pinned: true,
        ..library(module, &[("version", "9")])
    };
    let text = "[libraries]
bare = { module = \"g:bare\" }
bom = \"g:bom:1\"
tool = { module = \"g:tool\" }

[libraries.compose]
module = \"g:compose\"
version = \"2\"
";
    let wanted = [
        library("g:bom", &[("version", "9"), ("is_bom", "true")]),
        library("g:compose", &[("version", "9"), ("is_bom", "true")]),
        library("g:tool", &[("version", "9")]),
        library("g:tool", &[("version", "9"), ("classifier", "tests")]),
        library("h:tool", &[("version", "9")]),
        pinned("g:bare"),
        pinned("g:compose"),
    ];
    let amended = amend_catalog(text, &wanted, &[], &[]).unwrap();
    assert_eq!(
        amended,
        "[libraries]
bare = { module = \"g:bare\", version = \"9\" }
bom = { module = \"g:bom\", version = \"1\", is_bom = \"true\" }
tool = { module = \"g:tool\" }
g-tool = { module = \"g:tool\", version = \"9\", classifier = \"tests\" }
h-tool = { module = \"h:tool\", version = \"9\" }

[libraries.compose]
module = \"g:compose\"
version = \"2\"
is_bom = \"true\"
"
    );
    assert_eq!(amend_catalog(&amended, &wanted, &[], &[]).unwrap(), amended);
}

#[test]
fn amending_a_catalog_adds_the_bundles_it_lacks_under_the_names_it_uses() {
    let library = |module: &str| CatalogLibrary {
        module: module.to_owned(),
        fields: vec![("version", "9".to_owned())],
        pinned: false,
    };
    let bundle = |name: &str, members: &[usize]| CatalogBundle {
        name: name.to_owned(),
        members: members.to_vec(),
    };
    let text = "[libraries]
kept = \"g:old:1\"

[bundles]
runtime = []
";
    let wanted = [library("g:old"), library("g:new")];
    let bundles = [bundle("runtime", &[1]), bundle("testRuntime", &[1, 0])];
    let amended = amend_catalog(text, &wanted, &bundles, &[]).unwrap();
    assert_eq!(
        amended,
        "[libraries]
kept = \"g:old:1\"
new = { module = \"g:new\", version = \"9\" }

[bundles]
runtime = []
testRuntime = [\"kept\", \"new\"]
"
    );
    assert_eq!(
        amend_catalog(&amended, &wanted, &bundles, &[]).unwrap(),
        amended
    );
}

#[test]
fn amending_a_catalog_adds_the_excluded_artifacts_it_lacks() {
    let text = "excluded_artifacts = [\"g:kept\"]

[libraries]
";
    let excluded = ["g:kept".to_owned(), "g:new".to_owned()];
    let amended = amend_catalog(text, &[], &[], &excluded).unwrap();
    assert_eq!(
        amended,
        "excluded_artifacts = [\"g:kept\", \"g:new\"]

[libraries]
"
    );
    assert_eq!(
        amend_catalog(&amended, &[], &[], &excluded).unwrap(),
        amended
    );
}

fn crlf_marked(text: &str) -> String {
    format!("\u{feff}{}", text.replace('\n', "\r\n"))
}

#[test]
fn edits_keep_crlf_line_ends_and_a_byte_order_mark() {
    let cases: [(&dyn Format, &str, &str); 6] = [
        (&CargoToml, "[dependencies]\nserde = \"1\"\n", "serde"),
        (
            &JuliaProject,
            "[deps]\nJSON = \"682c06a0-de6a-54ab-a142-c8b1cf79cde6\"\n\n[compat]\nJSON = \"0.21\"\n",
            "JSON",
        ),
        (
            &VersionCatalog,
            "[libraries]\nguava = \"com.google.guava:guava:33.0.0-jre\"\n",
            "com.google.guava:guava",
        ),
        (
            &PackageJson,
            "{\n  \"dependencies\": {\n    \"left\": \"1.0.0\"\n  }\n}\n",
            "left",
        ),
        (
            &ComposerJson,
            "{\n  \"require\": {\n    \"a/left\": \"^1.0\"\n  }\n}\n",
            "a/left",
        ),
        (&Pubspec, "dependencies:\n  left: ^1.0.0\n", "left"),
    ];
    for (format, text, name) in cases {
        let marked = crlf_marked(text);
        let set = format.set_requirement(&marked, name, "2.0.0").expect(name);
        assert!(set.starts_with('\u{feff}'), "{set:?}");
        assert_eq!(
            set.matches('\n').count(),
            set.matches("\r\n").count(),
            "{set:?}"
        );
        assert_eq!(
            format.read(&set).expect(name).dependencies.len(),
            1,
            "{set:?}"
        );
        assert!(set.contains("2.0.0"), "{set:?}");
    }
}

#[test]
fn an_opam_package_added_after_a_choice_is_not_part_of_it() {
    for (text, expected) in [
        (
            "depends: [\n  (\"a\" | \"b\")\n]\n",
            "depends: [\n  (\"a\" | \"b\")\n  \"c\" {>= \"1\"}\n]\n",
        ),
        (
            "depends: [ (\"a\" | \"b\") ]\n",
            "depends: [ (\"a\" | \"b\") \"c\" {>= \"1\"} ]\n",
        ),
        (
            "depends: [\n  \"z\"\n  (\"a\" |\n   \"b\") # (x)\n]\n",
            "depends: [\n  \"z\"\n  (\"a\" |\n   \"b\") # (x)\n  \"c\" {>= \"1\"}\n]\n",
        ),
    ] {
        let new = New {
            group: NORMAL,
            id: "",
            name: "c",
            requirement: ">= 1",
        };
        assert_eq!(Opam.add(text, &new).expect(text), expected);
    }
}

#[test]
fn a_json_manifest_with_no_members_or_a_repeated_name_can_be_edited() {
    let new = New {
        group: NORMAL,
        id: "",
        name: "left",
        requirement: "2.0.0",
    };
    let added = PackageJson.add("{}\n", &new).expect("empty root");
    assert_eq!(
        added,
        "{\n  \"dependencies\": {\n    \"left\": \"2.0.0\"\n  }\n}\n"
    );
    let twice = "{\"dependencies\": {\"left\": \"1\", \"left\": \"1\", \"b\": \"1\"}}";
    let removed = PackageJson.remove(twice, "left").expect("remove both");
    assert_eq!(removed, "{\"dependencies\": {\"b\": \"1\"}}");
    let replaced = PackageJson.add(twice, &new).expect("replace both");
    assert_eq!(replaced.matches("2.0.0").count(), 2, "{replaced}");
}

#[test]
fn a_removal_that_would_break_the_manifest_is_refused() {
    let anchored = "dependencies:\n  a: &v ^1.0.0\n  d: *v\n";
    let error = Pubspec.remove(anchored, "a").expect_err("anchor");
    assert!(error.message.contains("invalid YAML"), "{error}");
    let cargo = "[dependencies]\nserde = { version = \"1\", optional = true }\n";
    for feature in ["dep:serde", "serde/derive", "serde?/derive", "serde"] {
        let text = format!("{cargo}\n[features]\njson = [\"{feature}\"]\n");
        let refused = CargoToml.remove(&text, "serde").expect_err(feature);
        assert!(refused.message.contains("\"json\""), "{refused}");
    }
    let named = format!("{cargo}\n[features]\nserde = []\njson = [\"serde\"]\n");
    let removed = CargoToml
        .remove(&named, "serde")
        .expect("a feature of that name");
    assert!(removed.contains("json = [\"serde\"]"), "{removed}");
}

#[test]
fn an_inline_cargo_dependency_table_is_refused_with_its_line() {
    let new = New {
        group: NORMAL,
        id: "",
        name: "anyhow",
        requirement: "1",
    };
    let inline = "dependencies = { serde = \"1\" }\n";
    let target =
        "[package]\nname = \"a\"\n\n[target.'cfg(unix)']\ndependencies = { libc = \"1\" }\n";
    for (text, line) in [(inline, 1), (target, 5)] {
        for refused in [
            CargoToml.add(text, &new).map(drop),
            CargoToml.remove(text, "serde").map(drop),
            CargoToml.set_requirement(text, "serde", "2").map(drop),
            CargoToml.read(text).map(drop),
        ] {
            let error = refused.expect_err(text);
            assert_eq!(error.line, Some(line), "{error}");
            assert!(error.message.contains("inline table"), "{error}");
        }
    }
}
