use super::*;
use crate::edit::request::EditPlanOutcome;

const MAVEN_HEAD: &str =
    "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\n";

fn parse(selector: &str, version: &str) -> UpdateRequest {
    let (head, _) = selector.split_once(':').expect("set prefix");
    let (kind, manifest) = match head {
        "cargo" => (
            ConfiguredKind::Cargo,
            "rust/tests/fixtures/hello/Cargo.toml",
        ),
        "go" => (ConfiguredKind::Go, "third_party/go/go.mod"),
        "maven" => (ConfiguredKind::Maven, "MODULE.bazel"),
        "npm" => (ConfiguredKind::Npm, "package.json"),
        "nuget" => (
            ConfiguredKind::Nuget,
            "third_party/dotnet/Directory.Packages.props",
        ),
        "uv" => (ConfiguredKind::Uv, "pyproject.toml"),
        "ruby" => (ConfiguredKind::Ruby, "Gemfile"),
        _ => return UpdateRequest::parse_grammar(selector, version).expect("update request"),
    };
    UpdateRequest::parse_configured_set(kind, head, &[manifest.to_owned()], None, selector, version)
        .expect("update request")
}

fn request(selector: &str, version: &str) -> AddRequest {
    AddRequest::from_request(&parse(selector, version))
}

fn add(selector: &str, version: &str, content: &str) -> Result<String, AddError> {
    request(selector, version).plan_insert(content)
}

fn assert_edit_round_trip(selector: &str, version: &str, higher: &str, written: &str) {
    let same = parse(selector, version);
    assert_eq!(
        same.plan_edit_outcome(same.target_manifest(), written),
        Ok(EditPlanOutcome::Unchanged),
        "{selector} at {version}"
    );
    let next = parse(selector, higher);
    assert!(
        matches!(
            next.plan_edit_outcome(next.target_manifest(), written),
            Ok(EditPlanOutcome::Changed(_))
        ),
        "{selector} to {higher}"
    );
}

fn assert_declared(selector: &str, content: &str, manifest: &str) {
    let error = add(selector, "9.9.9", content).expect_err("declared");
    assert_eq!(
        error,
        AddError::Declared {
            selector: selector.to_owned(),
            manifest: manifest.to_owned(),
        }
    );
    assert!(
        error
            .to_string()
            .contains(&format!("use `dx update {selector} <version>`")),
        "{error}"
    );
}

#[test]
fn bazel_inserts_after_the_last_dep() {
    let before = "module(name = \"m\")\n\nbazel_dep(name = \"a\", version = \"1.0.0\")\n\nuse_repo(x, \"y\")\n";
    let after = add("bazel:demo", "1.2.3", before).expect("insert");
    assert_eq!(
        after,
        "module(name = \"m\")\n\nbazel_dep(name = \"a\", version = \"1.0.0\")\nbazel_dep(name = \"demo\", version = \"1.2.3\")\n\nuse_repo(x, \"y\")\n"
    );
    assert_edit_round_trip("bazel:demo", "1.2.3", "2.0.0", &after);
    assert_declared("bazel:a", before, "MODULE.bazel");
    assert_declared(
        "bazel:a",
        "bazel_dep(name = \"a\", version = \"1\")\nbazel_dep(name = \"a\", version = \"1\")\n",
        "MODULE.bazel",
    );
    assert!(matches!(
        add("bazel:demo", "1.2.3", "bazel_dep(name = \"a\""),
        Err(AddError::UnsupportedManifest { .. })
    ));
}

#[test]
fn configured_bazel_sets_insert_into_their_manifest() {
    let request = AddRequest::from_request(
        &UpdateRequest::parse_configured("tools", "tools/MODULE.bazel", "tools:demo", "1.2.3")
            .expect("request"),
    );
    assert_eq!(request.target_manifest(), "tools/MODULE.bazel");
    assert!(request.needs_update_refresh());
    assert_eq!(request.target.refresh_command(), "bazel mod deps");
    let after = request
        .plan_insert("module(name = \"t\")\n")
        .expect("insert");
    assert_eq!(
        after,
        "module(name = \"t\")\n\nbazel_dep(name = \"demo\", version = \"1.2.3\")\n"
    );
    assert_eq!(
        request
            .plan_insert("bazel_dep(name = \"demo\", version = \"1.0.0\")\n")
            .expect_err("declared"),
        AddError::Declared {
            selector: "tools:demo".to_owned(),
            manifest: "tools/MODULE.bazel".to_owned(),
        }
    );
}

#[test]
fn maven_appends_to_the_default_install() {
    let before = format!(
        "{MAVEN_HEAD}maven.install(\n    artifacts = [\n        \"junit:junit:4.13.2\",\n    ],\n)\n"
    );
    let after = add("maven:com.example:demo", "1.2.3", &before).expect("insert");
    assert_eq!(
        after,
        format!(
            "{MAVEN_HEAD}maven.install(\n    artifacts = [\n        \"junit:junit:4.13.2\",\n        \"com.example:demo:1.2.3\",\n    ],\n)\n"
        )
    );
    assert_edit_round_trip("maven:com.example:demo", "1.2.3", "2.0.0", &after);
    assert_declared("maven:junit:junit", &before, "MODULE.bazel");
    assert!(matches!(
        add(
            "maven:com.example:demo",
            "1.2.3",
            &format!("{MAVEN_HEAD}maven.install(artifacts = ARTIFACTS)\n")
        ),
        Err(AddError::UnsupportedManifest { .. })
    ));
}

#[test]
fn cargo_inserts_into_dependencies_and_keeps_sorted_tables_sorted() {
    let before = "[package]\nname = \"hello\"\n\n[dependencies]\nanyhow = \"1\"\nzeta = \"1\" # pinned\n\n[lib]\nname = \"hello\"\n";
    let after = add("cargo:demo", "1.2.3", before).expect("insert");
    assert_eq!(
        after,
        "[package]\nname = \"hello\"\n\n[dependencies]\nanyhow = \"1\"\ndemo = \"1.2.3\"\nzeta = \"1\" # pinned\n\n[lib]\nname = \"hello\"\n"
    );
    assert_edit_round_trip("cargo:demo", "1.2.3", "2.0.0", &after);
    let unsorted = "[dependencies]\nzeta = \"1\"\nanyhow = \"1\"\n";
    assert_eq!(
        add("cargo:demo", "1.2.3", unsorted).as_deref(),
        Ok("[dependencies]\nzeta = \"1\"\nanyhow = \"1\"\ndemo = \"1.2.3\"\n")
    );
    let missing = add("cargo:demo", "1.2.3", "[package]\nname = \"hello\"\n").expect("insert");
    assert_eq!(
        missing,
        "[package]\nname = \"hello\"\n\n[dependencies]\ndemo = \"1.2.3\"\n"
    );
    assert_edit_round_trip("cargo:demo", "1.2.3", "2.0.0", &missing);
    assert_declared(
        "cargo:anyhow",
        before,
        "rust/tests/fixtures/hello/Cargo.toml",
    );
    assert_declared(
        "cargo:demo",
        "[dev-dependencies]\ndemo = \"1\"\n",
        "rust/tests/fixtures/hello/Cargo.toml",
    );
    assert_declared(
        "cargo:demo",
        "[target.'cfg(unix)'.dependencies]\ndemo = { version = \"1\" }\n",
        "rust/tests/fixtures/hello/Cargo.toml",
    );
    assert!(matches!(
        add("cargo:demo", "1.2.3", "[dependencies\n"),
        Err(AddError::UnsupportedManifest { .. })
    ));
    assert!(matches!(
        add("cargo:demo", "1.2.3", "dependencies = 1\n"),
        Err(AddError::UnsupportedManifest { .. })
    ));
}

#[test]
fn npm_inserts_into_dependencies_keeping_indentation() {
    let before = "{\n  \"name\": \"x\",\n  \"dependencies\": {\n    \"a\": \"1.0.0\"\n  },\n  \"devDependencies\": {\n    \"b\": \"1.0.0\"\n  }\n}\n";
    let after = add("npm:demo", "1.2.3", before).expect("insert");
    assert_eq!(
        after,
        "{\n  \"name\": \"x\",\n  \"dependencies\": {\n    \"a\": \"1.0.0\",\n    \"demo\": \"1.2.3\"\n  },\n  \"devDependencies\": {\n    \"b\": \"1.0.0\"\n  }\n}\n"
    );
    assert_edit_round_trip("npm:demo", "1.2.3", "2.0.0", &after);
    assert_declared("npm:b", before, "package.json");

    let missing = "{\r\n    \"name\": \"x\",\r\n    \"devDependencies\": {\r\n        \"b\": \"1.0.0\"\r\n    }\r\n}\r\n";
    let created = add("npm:@scope/demo", "1.2.3", missing).expect("insert");
    assert_eq!(
        created,
        "{\r\n    \"name\": \"x\",\r\n    \"dependencies\": {\r\n        \"@scope/demo\": \"1.2.3\"\r\n    },\r\n    \"devDependencies\": {\r\n        \"b\": \"1.0.0\"\r\n    }\r\n}\r\n"
    );
    assert_edit_round_trip("npm:@scope/demo", "1.2.3", "2.0.0", &created);

    let last = add("npm:demo", "1.2.3", "{\n  \"name\": \"x\"\n}\n").expect("insert");
    assert_eq!(
        last,
        "{\n  \"name\": \"x\",\n  \"dependencies\": {\n    \"demo\": \"1.2.3\"\n  }\n}\n"
    );
    let empty = add(
        "npm:demo",
        "1.2.3",
        "{\n  \"name\": \"x\",\n  \"dependencies\": {}\n}\n",
    )
    .expect("insert");
    assert_eq!(
        empty,
        "{\n  \"name\": \"x\",\n  \"dependencies\": {\n    \"demo\": \"1.2.3\"\n  }\n}\n"
    );
    let inline = add("npm:demo", "1.2.3", "{\"dependencies\": {\"a\": \"1\"}}").expect("insert");
    assert_eq!(
        inline,
        "{\"dependencies\": {\"a\": \"1\", \"demo\": \"1.2.3\"}}"
    );
    for section in ["peerDependencies", "optionalDependencies"] {
        assert_declared(
            "npm:demo",
            &format!("{{\"{section}\": {{\"demo\": \"1\"}}}}"),
            "package.json",
        );
    }
    for malformed in ["{", "[]", "{\"dependencies\": []}", "{}"] {
        assert!(
            matches!(
                add("npm:demo", "1.2.3", malformed),
                Err(AddError::UnsupportedManifest { .. })
            ),
            "{malformed}"
        );
    }
}

#[test]
fn go_inserts_a_direct_require() {
    let before = "module example.com/root\n\ngo 1.24\n\nrequire (\n\texample.com/a v1.0.0\n\texample.com/z v1.0.0\n)\n";
    let after = add("go:example.com/demo", "1.2.3", before).expect("insert");
    assert_eq!(
        after,
        "module example.com/root\n\ngo 1.24\n\nrequire (\n\texample.com/a v1.0.0\n\texample.com/demo v1.2.3\n\texample.com/z v1.0.0\n)\n"
    );
    assert_edit_round_trip("go:example.com/demo", "1.2.3", "2.0.0", &after);
    assert_declared("go:example.com/a", before, "third_party/go/go.mod");
    assert!(matches!(
        add("go:example.com/demo", "1.2.3", "module x\nrequire (\n"),
        Err(AddError::UnsupportedManifest { .. })
    ));
}

#[test]
fn nuget_inserts_after_the_last_package() {
    let before = "<Project>\n  <ItemGroup>\n    <PackageVersion Include=\"FSharp.Core\" Version=\"10.1.201\" />\n    <PackageVersion Include=\"xunit.v3\" Version=\"4.0.0\" />\n  </ItemGroup>\n</Project>\n";
    let after = add("nuget:Demo.Lib", "1.2.3", before).expect("insert");
    assert_eq!(
        after,
        "<Project>\n  <ItemGroup>\n    <PackageVersion Include=\"FSharp.Core\" Version=\"10.1.201\" />\n    <PackageVersion Include=\"xunit.v3\" Version=\"4.0.0\" />\n    <PackageVersion Include=\"Demo.Lib\" Version=\"1.2.3\" />\n  </ItemGroup>\n</Project>\n"
    );
    assert_edit_round_trip("nuget:Demo.Lib", "1.2.3", "2.0.0", &after);
    for declared in ["nuget:fsharp.core", "nuget:xunit.v3"] {
        assert_declared(
            declared,
            before,
            "third_party/dotnet/Directory.Packages.props",
        );
    }
    let first = add("nuget:Demo.Lib", "1.2.3", "<Project>\r\n</Project>\r\n").expect("insert");
    assert_eq!(
        first,
        "<Project>\n  <ItemGroup>\n    <PackageVersion Include=\"Demo.Lib\" Version=\"1.2.3\" />\n  </ItemGroup>\n</Project>\n".replace('\n', "\r\n")
    );
    for unsupported in [
        "<!-- only a comment -->\n",
        "<Project><ItemGroup></Project>\n",
        "<Project><ItemGroup><PackageVersion Include=\"Other\" /></ItemGroup></Project>\n",
    ] {
        assert!(
            matches!(
                add("nuget:Demo.Lib", "1.2.3", unsupported),
                Err(AddError::UnsupportedManifest { .. })
            ),
            "{unsupported}"
        );
    }
}

fn configured(
    kind: ConfiguredKind,
    repository: Option<&str>,
    selector: &str,
) -> Result<AddRequest, EditError> {
    UpdateRequest::parse_configured_set(
        kind,
        "tools",
        &["apps/tools/manifest".to_owned()],
        repository,
        selector,
        "1.2.3",
    )
    .map(|update| AddRequest::from_request(&update))
}

#[test]
fn configured_foreign_sets_insert_like_their_builtin_grammar() {
    for (kind, builtin, content) in [
        (
            ConfiguredKind::Cargo,
            "cargo:demo",
            "[package]\nname = \"hello\"\n\n[dependencies]\nanyhow = \"1\"\n",
        ),
        (
            ConfiguredKind::Go,
            "go:example.com/demo",
            "module x\n\nrequire example.com/a v1.0.0\n",
        ),
        (
            ConfiguredKind::Npm,
            "npm:demo",
            "{\n  \"dependencies\": {\n    \"a\": \"1.0.0\"\n  }\n}\n",
        ),
        (
            ConfiguredKind::Nuget,
            "nuget:Demo.Lib",
            "<Project>\n  <ItemGroup>\n    <PackageVersion Include=\"Other.Lib\" Version=\"1.0.0\" />\n  </ItemGroup>\n</Project>\n",
        ),
    ] {
        let package = builtin.split_once(':').expect("head").1;
        let request = configured(kind, None, &format!("tools:{package}")).expect("request");
        assert_eq!(request.target_manifest(), "apps/tools/manifest");
        assert!(request.target.configured.is_some());
        assert_eq!(
            request.plan_insert(content),
            add(builtin, "1.2.3", content),
            "{builtin}"
        );
        assert!(matches!(
            request.plan_insert(&request.plan_insert(content).expect("insert")),
            Err(AddError::Declared { .. })
        ));
    }
}

#[test]
fn configured_maven_adds_to_the_named_repository_install() {
    let content = format!(
        "{MAVEN_HEAD}maven.install(artifacts = [\"junit:junit:4.13.2\"])\nmaven.install(name = \"tools\", artifacts = [\"x:y:1\"])\n"
    );
    let named = configured(
        ConfiguredKind::Maven,
        Some("tools"),
        "tools:com.example:demo",
    )
    .expect("request")
    .plan_insert(&content)
    .expect("insert");
    assert_eq!(
        named,
        format!(
            "{MAVEN_HEAD}maven.install(artifacts = [\"junit:junit:4.13.2\"])\nmaven.install(name = \"tools\", artifacts = [\"x:y:1\", \"com.example:demo:1.2.3\"])\n"
        )
    );
    let missing = configured(
        ConfiguredKind::Maven,
        Some("other"),
        "tools:com.example:demo",
    )
    .expect("request")
    .plan_insert(&content);
    assert!(matches!(missing, Err(AddError::UnsupportedManifest { .. })));
}

#[test]
fn uv_inserts_a_lower_bound_requirement() {
    let before = "[project]\nname = \"demo\"\ndependencies = [\"requests>=2\"]\n";
    let after = add("uv:numpy", "1.26.4", before).expect("insert");
    assert_eq!(
        after,
        "[project]\nname = \"demo\"\ndependencies = [\"requests>=2\", \"numpy>=1.26.4\"]\n"
    );
    assert_declared("uv:numpy", &after, "pyproject.toml");
    assert_eq!(
        add("uv:packaging", "25.0", before).expect("two-part version"),
        "[project]\nname = \"demo\"\ndependencies = [\"requests>=2\", \"packaging>=25.0\"]\n"
    );
}

#[test]
fn uv_keeps_a_multiline_array_and_creates_a_missing_one() {
    let before = "[project]\nname = \"demo\"\ndependencies = [\n    \"requests>=2\",\n]\n";
    let after = add("uv:numpy", "1.26.4", before).expect("insert");
    assert_eq!(
        after,
        "[project]\nname = \"demo\"\ndependencies = [\n    \"requests>=2\",\n    \"numpy>=1.26.4\",\n]\n"
    );
    let created = add("uv:numpy", "1.26.4", "[project]\nname = \"demo\"\n").expect("create");
    assert_eq!(
        created,
        "[project]\nname = \"demo\"\ndependencies = [\"numpy>=1.26.4\"]\n"
    );
}

#[test]
fn ruby_inserts_after_the_last_top_level_gem() {
    let before = "source \"https://rubygems.org\"\ngem \"rake\", \"~> 13.0\"\n\ngroup :test do\n  gem \"rspec\", \"~> 3.0\"\nend\n";
    let after = add("ruby:rails", "7.0.8.1", before).expect("insert");
    assert_eq!(
        after,
        "source \"https://rubygems.org\"\ngem \"rake\", \"~> 13.0\"\ngem \"rails\", \"~> 7.0\"\n\ngroup :test do\n  gem \"rspec\", \"~> 3.0\"\nend\n"
    );
    assert_declared("ruby:rails", &after, "Gemfile");
}

#[test]
fn ruby_inserts_after_a_gem_that_spans_lines() {
    for gem in [
        "gem \"rake\",\n  \"~> 13.0\"\n",
        "gem \"rake\",\n  # why\n  \"~> 13.0\", # low\n  require: false\n",
        "gem \"rake\", [\n  \">= 13\",\n  \"< 14\",\n]\n",
    ] {
        for eol in ["\n", "\r\n"] {
            let rest = "\ngroup :test do\n  gem \"rspec\"\nend\n";
            let before = format!("{gem}{rest}").replace('\n', eol);
            let want = format!("{gem}gem \"rails\", \"~> 7.0\"\n{rest}").replace('\n', eol);
            assert_eq!(add("ruby:rails", "7.0.8.1", &before).expect(gem), want);
        }
    }
}

#[test]
fn ruby_never_inserts_inside_a_block() {
    let new = "gem \"rails\", \"~> 7.0\"\n";
    let group = "group :test do\ngem \"rspec\"\nend\n";
    let nested = "if ENV[\"CI\"]\ngroup :test do\ngem \"rspec\"\nend\ngem \"rake\"\nend\n";
    let braces = "group(:test) {\ngem \"rspec\"\n}\n";
    for block in [group, nested, braces] {
        let after = format!("gem \"rake\" if true\n{block}");
        assert_eq!(
            add("ruby:rails", "7.0.8.1", &after).expect(block),
            format!("gem \"rake\" if true\n{new}{block}")
        );
        assert_eq!(
            add("ruby:rails", "7.0.8.1", block).expect(block),
            format!("{block}{new}")
        );
    }
}

#[test]
fn ruby_stays_outside_every_form_that_ruby_can_nest() {
    let new = "gem \"rails\", \"~> 7.0\"\n";
    let first = "source \"https://rubygems.org\"\nruby \"3.4\"\n\n# build\ngem \"rake\"\n";
    for rest in [
        "group :test do\n  v = if ENV[\"CI\"] then \"3.0\" else \"3.1\" end\n  gem \"rspec\", v\nend\n",
        "group :test do\nv = if ENV[\"CI\"] then \"3.0\" else \"3.1\" end\ngem \"rspec\", v\nend\n",
        "group :test do\nv = case ENV[\"CI\"] when nil then \"3.0\" else \"3.1\" end\ngem \"rspec\", v\nend\n",
        "group :test do\nv = begin\n\"3.0\"\nend\ngem \"rspec\", v\nend\n",
        "group :test do\nv = 1\nwhile v < 3 do\nv += 1\nend\ngem \"rspec\"\nend\n",
        "group :test do\nputs \"end\" if ENV[\"CI\"]\ngem \"rspec\"\nend\n",
        "group :test do\nputs <<~TEXT\nend\nTEXT\ngem \"rspec\"\nend\n",
        "group :test do\nputs %q(\nend\n)\ngem \"rspec\"\nend\n",
        "source \"https://example.com\" do\ngem \"rspec\"\nend\n",
        "source(\"https://example.com\") {\ngem \"rspec\"\n}\n",
        "__END__\ngem \"rspec\"\n",
    ] {
        let before = format!("{first}{rest}");
        assert_eq!(
            add("ruby:rails", "7.0.8.1", &before).expect(rest),
            format!("{first}{new}{rest}")
        );
    }
    for whole in [
        "v = if ENV[\"CI\"]\ngem \"rake\"\n\"1\"\nend\n",
        "begin\ngem \"rake\"\nend\n",
        "while x do\ngem \"rake\"\nend\n",
        "text = <<~TEXT\ngem \"rake\"\nTEXT\n",
        "=begin\ngem \"rake\"\n=end\n",
        "%w[a b].each do |name|\ngem \"rspec\"\nend\n",
        "gem \"rake\", if ENV[\"CI\"]\n  \"1\"\nelse\n  \"2\"\nend\n",
        "gem \"rake\",\nrequire: false\n",
        "gem \"rake\",\ngroup: :test\n",
        "gem \"rake\"; group :test do\ngem \"rspec\"\nend\n",
        "gem \"rake\"\n%w[a b].each do |name|\ngem \"rspec\"\nend\n",
        "gem \"rake\"\n  if ENV[\"CI\"]\ngem \"rspec\"\n  end\n",
    ] {
        assert_eq!(
            add("ruby:rails", "7.0.8.1", whole).expect(whole),
            format!("{whole}{new}")
        );
    }
}

#[test]
fn ruby_appends_before_the_data_of_the_file() {
    let new = "gem \"rails\", \"~> 7.0\"\n";
    for eol in ["\n", "\r\n"] {
        for code in [
            "source \"https://rubygems.org\"\ngit_source(:github) { |repo| \"https://github.com/#{repo}\" }\ngem \"rake\"\n",
            "source \"https://rubygems.org\"\n",
            "",
        ] {
            let data = "__END__\nnotes\n";
            let before = format!("{code}{data}").replace('\n', eol);
            let want = format!("{code}{new}{data}").replace('\n', eol);
            assert_eq!(add("ruby:rails", "7.0.8.1", &before).expect(code), want);
        }
    }
}

#[test]
fn ruby_appends_when_no_gem_exists() {
    let after = add("ruby:rails", "7", "source \"https://rubygems.org\"").expect("insert");
    assert_eq!(
        after,
        "source \"https://rubygems.org\"\ngem \"rails\", \"~> 7\"\n"
    );
}
