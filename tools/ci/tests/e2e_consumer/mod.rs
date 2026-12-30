#[cfg(test)]
mod tests {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use consumer_network::prebuilt_guard_test::{
        fetched_linter_of, foreign_linters, placeholder_inputs,
    };
    use dx_diff::{FilePatch, PatchKind, render_patch};
    use dx_nested::{Case, PATH_MAPPING_STRATEGIES, bazel_in, case, compose, shared_case};
    use dx_testing::Run;
    use dx_testing::cli::{events_of_kind, finished_event, json_events};
    use sha2::{Digest as _, Sha256};
    use std::collections::{BTreeMap, BTreeSet};
    use std::env;
    use std::env::consts::{ARCH, EXE_SUFFIX, OS};
    use std::fs;
    use std::iter;
    use std::path::{Path, PathBuf};
    use std::process::Stdio;
    use std::time::{SystemTime, UNIX_EPOCH};

    const ROOT_ONLY_PACKAGES: [&str; 8] = [
        "@@rules_dx++android+dx_android_sdk//:BUILD.bazel",
        "@@rules_dx++apple+dx_apple_xcode//:BUILD.bazel",
        "@@rules_dx++dx_gazelle+dx_gazelle//:BUILD.bazel",
        "@@rules_dx++dx_licenses+dx_licenses//:BUILD.bazel",
        "@@rules_dx++dx_prebuilt+dx_prebuilt//:BUILD.bazel",
        "@@rules_dx++python+dx_python_toolchains//:all",
        "@@rules_dx++qt+dx_qt//:BUILD.bazel",
        "@@rules_dx++scala+dx_scala_toolchains//:BUILD.bazel",
    ];

    const INIT: &[&str] = if cfg!(windows) {
        &[
            "init",
            "--apply",
            "--accept-license",
            "visual-studio-build-tools",
        ]
    } else {
        &["init", "--apply"]
    };

    const UPLOAD: &str = "--remote_upload_local_results";

    const MINIMAL: &str = "--remote_download_outputs=minimal";

    const SOURCE_DX: &str = "@rules_dx//cli/cli:dx";

    const SOURCE_DX_MODULE: &str = r#"include("//third_party/rules_dx:rules_dx.MODULE.bazel")

dx_licenses = use_extension("@rules_dx//core:extensions.bzl", "dx_licenses")
dx_licenses.accept(ids = ["visual-studio-build-tools"])
"#;

    const SEVERAL_LANGUAGES: [(&str, &str); 5] = [
        (
            ".github/workflows/ci.yml",
            "name: ci\non: push\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo test\n",
        ),
        (
            "lib/BUILD.bazel",
            "load(\"@rules_dx//lua:defs.bzl\", \"lua_library\")\n\nlua_library(\n    name = \"lib\",\n    srcs = [\"lib.lua\"],\n)\n",
        ),
        ("lib/lib.lua", "return {}\n"),
        ("settings.toml", "answer = 42\n"),
        ("site.css", "body {\n  color: black;\n}\n"),
    ];

    const LUA_FORMATTER: &str = r#"dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(language = "lua", format = ["+stylua"])
"#;

    const GEMFILE_WITH_LOGIC: [(&str, &str); 6] = [
        (
            "Gemfile",
            "source \"https://rubygems.org\"\n\ngemspec\ngem \"helper\", path: \"gems/helper\"\ngem \"rack\", \"3.1.8\" unless ENV[\"SHOP_WITHOUT_RACK\"]\n",
        ),
        (
            "shop.gemspec",
            "Gem::Specification.new do |s|\n  s.name = \"shop\"\n  s.version = \"0.1.0\"\n  s.summary = \"shop\"\n  s.authors = [\"shop\"]\n  s.add_dependency \"rainbow\", \"3.1.1\"\nend\n",
        ),
        (
            "lib/shop.rb",
            "require \"helper\"\nrequire \"rack\"\nrequire \"rainbow\"\n\nmodule Shop\n  def self.parts = [Helper.name_of(Rack), Rainbow(\"shop\").to_s]\nend\n",
        ),
        (
            "gems/helper/helper.gemspec",
            "Gem::Specification.new do |s|\n  s.name = \"helper\"\n  s.version = \"0.1.0\"\n  s.summary = \"helper\"\n  s.authors = [\"shop\"]\nend\n",
        ),
        (
            "gems/helper/lib/helper.rb",
            "module Helper\n  def self.name_of(value) = value.name\nend\n",
        ),
        (
            "test/shop_test.rb",
            "require \"shop\"\n\nraise Shop.parts.inspect unless Shop.parts.first == \"Rack\"\n",
        ),
    ];

    const UNRELATED_DX_EDIT: &str = "\n\ndef unrelated_dx_edit():\n    return None\n";

    const UPGRADED_FILE: &str = "core/platform_key.bzl";

    const STAMP_BUILD: &str = r#"load("@rules_dx//core:platform_key.bzl", "platform_key")

genrule(
    name = "stamp",
    outs = ["stamp.txt"],
    cmd = "echo stamp-{run} > $@",
    tags = [platform_key("linux_x86_64")[0]],
)
"#;

    const LINKED_CC_FILES: [(&str, &str); 4] = [
        (
            "linked_cc/BUILD.bazel",
            r#"load("@rules_dx//cc:defs.bzl", "cc_library", "cc_test")

cc_library(
    name = "answer",
    srcs = ["answer.cc"],
    hdrs = ["answer.h"],
)

cc_test(
    name = "answer_test",
    srcs = ["answer_test.cc"],
    deps = [":answer"],
)
"#,
        ),
        ("linked_cc/answer.h", "#pragma once\n\nint answer();\n"),
        (
            "linked_cc/answer.cc",
            "#include \"linked_cc/answer.h\"\n\nint answer() { return 42; }\n",
        ),
        (
            "linked_cc/answer_test.cc",
            "#include \"linked_cc/answer.h\"\n\nint main() { return answer() == 42 ? 0 : 1; }\n",
        ),
    ];

    const SCHEMA_FILES: [(&str, &str); 7] = [
        (
            "schema_check/BUILD.bazel",
            r#"load("@rules_dx//cloudformation:defs.bzl", "cloudformation_library")
load("@rules_dx//core:defs.bzl", "json_library", "toml_library", "yaml_library")
load("@rules_dx//kubernetes:defs.bzl", "kubernetes_library")

cloudformation_library(
    name = "cloudformation",
    srcs = ["named.template"],
    schemas = ["named.schema.json"],
)

kubernetes_library(
    name = "kubernetes",
    srcs = ["manifest.yaml"],
    schemas = ["named.schema.json"],
)

json_library(
    name = "json",
    srcs = ["named.json"],
    schemas = ["named.schema.json"],
)

toml_library(
    name = "toml",
    srcs = ["named.toml"],
    schemas = ["named.schema.json"],
)

yaml_library(
    name = "yaml",
    srcs = ["named.yaml"],
    schemas = ["named.schema.json"],
)
"#,
        ),
        (
            "schema_check/named.schema.json",
            r#"{"properties": {"a": {"type": "integer"}}}"#,
        ),
        (
            "schema_check/named.json",
            r#"{"$schema": "./named.schema.json", "a": "x"}"#,
        ),
        (
            "schema_check/named.toml",
            "#:schema ./named.schema.json\na = \"x\"\n",
        ),
        (
            "schema_check/named.yaml",
            "# yaml-language-server: $schema=./named.schema.json\na: x\n",
        ),
        (
            "schema_check/named.template",
            "# yaml-language-server: $schema=./named.schema.json\na: x\n",
        ),
        (
            "schema_check/manifest.yaml",
            "# yaml-language-server: $schema=./named.schema.json\napiVersion: v1\nkind: ConfigMap\na: x\n",
        ),
    ];

    const SCHEMA_LIBRARIES: &str = "set(//schema_check:cloudformation //schema_check:json //schema_check:kubernetes //schema_check:toml //schema_check:yaml)";

    const FAILED_VALIDATION_FILES: [(&str, &str); 3] = [
        (
            "failed_validation/BUILD.bazel",
            r#"load("@rules_dx//lua:defs.bzl", "lua_library")

lua_library(
    name = "invalid",
    srcs = ["invalid.lua"],
)

lua_library(
    name = "dependent_ü",
    srcs = ["dependent.lua"],
    deps = [":invalid"],
)
"#,
        ),
        (
            "failed_validation/invalid.lua",
            concat!("print(\"rec", "ieve\")\nbreak\n"),
        ),
        (
            "failed_validation/dependent.lua",
            concat!("print(\"rec", "ieve\")\n"),
        ),
    ];

    const EDITED_FILES: [(&str, &str); 4] = [
        (
            "edited/BUILD.bazel",
            r#"load("@rules_dx//core:defs.bzl", "starlark_library")
load("@rules_dx//lua:defs.bzl", "lua_library")

lua_library(
    name = "base",
    srcs = ["base.lua"],
)

lua_library(
    name = "dependent",
    srcs = ["dependent.lua"],
    deps = [":base"],
)

lua_library(
    name = "unrelated",
    srcs = ["unrelated.lua"],
)

starlark_library(
    name = "starlark_files",
    srcs = ["BUILD.bazel"],
    visibility = ["//visibility:public"],
)
"#,
        ),
        ("edited/base.lua", "return {}\n"),
        (
            "edited/dependent.lua",
            "local base = require(\"edited.base\")\n\nreturn base\n",
        ),
        ("edited/unrelated.lua", "return {}\n"),
    ];

    const EDITED_TEXT: &str = "return { 1 }\n";

    const TOML_BUILD: &str = r#"load("@rules_dx//core:defs.bzl", "toml_library")

toml_library(
    name = "toml",
    srcs = ["tables.toml"],
)
"#;

    const TOML_WRITTEN: &str =
        "[a]\nshort=[\n  \"x\",\n  \"y\",\n]\n\n[b]\nvalue = 1\n\n[a.c]\nvalue = 2\n";

    const TOML_SETTLED: &str =
        "[a]\nshort = [\n  \"x\",\n  \"y\",\n]\n\n[a.c]\nvalue = 2\n\n[b]\nvalue = 1\n";

    const LINKED_BUILD: &str = r#"load("@rules_dx//rust:defs.bzl", "rust_binary")

rust_binary(
    name = "linked",
    srcs = ["main.rs"],
)
"#;

    const LINKED_FLAGS: [&str; 2] = [
        "--output_groups=default,pdb_file",
        "--remote_download_outputs=toplevel",
    ];

    const LINKED: &str = "//linked:linked_upstream";

    const GENERATED: [&str; 3] = [".cache/dx/", ".dx/", "third_party/rules_dx/"];

    struct Setup {
        name: &'static str,
        workspaces: &'static [&'static str],
        rules: fn() -> Result<PathBuf, String>,
        assets: fn() -> String,
    }

    const SOURCE_GAZELLE: Setup = Setup {
        name: "e2e_source_gazelle",
        workspaces: &[""],
        rules: dx_testing::rules_dx_source,
        assets: dx_asset,
    };

    const SOURCE_TOOLS: Setup = Setup {
        name: "e2e_source",
        workspaces: &[""],
        rules: dx_testing::rules_dx_source,
        assets: dx_and_gazelle_assets,
    };

    const PREBUILT: Setup = Setup {
        name: "e2e",
        workspaces: &["root_only_tag"],
        rules: dx_testing::rules_dx_runfiles,
        assets: prebuilt_assets,
    };

    struct Consumer {
        case: Case,
        flags: Vec<String>,
        kept: BTreeMap<String, String>,
    }

    impl Consumer {
        fn new(setup: &Setup) -> Self {
            let (case, fresh) = shared_case(setup.name);
            let mut kept = BTreeMap::new();
            if fresh {
                kept = consumer_files(setup);
                for (rel, text) in &kept {
                    case.write(rel, text);
                }
            }
            let flags = iter::once(spawn_strategy())
                .chain(upload_flag(&case).map(str::to_owned))
                .collect();
            let consumer = Self { case, flags, kept };
            if fresh {
                for workspace in setup.workspaces {
                    consumer.generate(workspace);
                }
                consumer.case.keep(setup.name);
            }
            consumer
        }

        fn generate(&self, workspace: &str) {
            let done = self.dx(workspace, &["generate", "--apply"], &[MINIMAL]);
            assert!(
                done.status.success(),
                "dx generate in {workspace}:\n{}",
                done.combined()
            );
        }

        fn dx(&self, workspace: &str, verb: &[&str], rest: &[&str]) -> Run {
            let dir = self.case.join(workspace);
            let mut args: Vec<String> = verb.iter().map(|&arg| arg.to_owned()).collect();
            args.push("--".to_owned());
            args.extend(self.flags.iter().cloned());
            args.extend(rest.iter().map(|&arg| arg.to_owned()));
            let host = host_path();
            let mut command = self
                .case
                .command(&dx_testing::dx_binary(), &[("PATH", &host)]);
            let _configured = command.current_dir(&dir).args(&args).stdin(Stdio::null());
            self.case.capture(command, "dx")
        }

        fn bazel(&self, workspace: &str, verb: &str, rest: &[&str]) -> Run {
            let mut args = vec![verb];
            let builds = verb != "query";
            let strategy = spawn_strategy();
            args.extend(
                self.flags
                    .iter()
                    .map(String::as_str)
                    .filter(|&flag| builds || flag != strategy),
            );
            if builds {
                args.push(MINIMAL);
            }
            args.extend(rest);
            let wrapper = self.case.wrapper();
            let bin = wrapper.parent().expect("the wrapper sits in a bin dir");
            let path = dx_testing::path_prepended([bin]);
            let mut command = self.case.bazel_command(&args);
            let _configured = command
                .current_dir(self.case.join(workspace))
                .env("PATH", path)
                .stdin(Stdio::null());
            self.case.capture(command, "nested bazel")
        }

        fn ignores(&self, rel: &str) -> bool {
            self.kept[".gitignore"]
                .lines()
                .any(|line| line.strip_prefix('/') == Some(rel))
        }

        fn changed_kept_files(&self) -> Vec<String> {
            let mut changed = Vec::new();
            for (path, bytes) in self.case.files() {
                let rel = dx_path::posix(&path);
                if GENERATED.iter().any(|dir| rel.starts_with(dir)) {
                    continue;
                }
                match self.kept.get(&rel) {
                    Some(text) if text.as_bytes() == bytes => {}
                    Some(text) => {
                        changed.push(format!("changed {rel}\n{}", shown_diff(&rel, text, &bytes)));
                    }
                    None if self.ignores(&rel) => {}
                    None => changed.push(format!("added {rel}\n{}", shown_diff(&rel, "", &bytes))),
                }
            }
            for rel in self.kept.keys() {
                if !self.case.join(rel).is_file() {
                    changed.push(format!("removed {rel}"));
                }
            }
            changed
        }
    }

    fn shown_diff(rel: &str, before: &str, after: &[u8]) -> String {
        let [original, candidate] =
            [before, &String::from_utf8_lossy(after)].map(|text| text.replace('\r', "\\r"));
        render_patch(&[FilePatch {
            path: rel,
            kind: PatchKind::Modify,
            original: &original,
            candidate: &candidate,
        }])
        .unwrap_or_else(|error| error.to_string())
    }

    fn spawn_strategy() -> String {
        format!("--spawn_strategy={PATH_MAPPING_STRATEGIES}")
    }

    fn upload_flag(case: &Case) -> Option<&'static str> {
        case.seeds_remote_cache().then_some(UPLOAD)
    }

    fn assert_reads_only_analysis_inputs(workspace: &Path) {
        let base = bazel_in(workspace, &["info", "output_base"]);
        assert!(base.status.success(), "bazel info:\n{}", base.combined());
        let external = Path::new(base.stdout.trim()).join("external");
        let lock = workspace.join("MODULE.bazel.lock");
        let rules = dx_testing::rules_dx_runfiles().expect("rules_dx runfiles");
        assert_eq!(
            placeholder_inputs(&lock, &external, &rules),
            Vec::<String>::new(),
            "{} reads a rules_dx file that analysis_srcs drops",
            workspace.display()
        );
    }

    fn nonce() -> u128 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the clock is after the epoch")
            .as_nanos()
    }

    fn host_path() -> String {
        env::var("PATH").expect("the test env sets PATH")
    }

    fn file_url(path: &Path) -> String {
        let text = path.to_string_lossy().replace('\\', "/");
        if text.starts_with('/') {
            format!("file://{text}")
        } else {
            format!("file:///{text}")
        }
    }

    fn asset_tag(extension: &str, name: &str, path: &Path) -> String {
        let sha256 = dx_testing::sha256_file(path).expect("hash the prebuilt tool");
        let real = fs::canonicalize(path).expect("resolve the prebuilt tool");
        let url = file_url(&dx_path::without_verbatim(&real));
        format!(
            "{extension}.asset(\n    name = \"{name}\",\n    cpu = \"{ARCH}\",\n    os = \"{OS}\",\n    sha256 = \"{sha256}\",\n    url = \"{url}\",\n)\n"
        )
    }

    fn dx_asset() -> String {
        format!(
            "\ndx_prebuilt = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_prebuilt\")\n{}",
            asset_tag("dx_prebuilt", "dx", &dx_testing::dx_binary()),
        )
    }

    fn gazelle_asset() -> String {
        let gazelle = dx_testing::env_text("DX_E2E_GAZELLE");
        let gazelle = dx_testing::rlocation(gazelle.trim()).expect("DX_E2E_GAZELLE");
        format!(
            "\ndx_gazelle = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_gazelle\")\n{}",
            asset_tag("dx_gazelle", "gazelle", &gazelle),
        )
    }

    fn dx_and_gazelle_assets() -> String {
        [dx_asset(), gazelle_asset()].concat()
    }

    fn release_assets() -> String {
        dx_testing::env_text("DX_E2E_RELEASE_TOOLS")
            .split_whitespace()
            .map(|entry| {
                let (name, key) = entry.split_once('=').expect("DX_E2E_RELEASE_TOOLS");
                let path = dx_testing::rlocation(key).expect("DX_E2E_RELEASE_TOOLS");
                asset_tag("dx_prebuilt", name, &path)
            })
            .collect()
    }

    fn prebuilt_assets() -> String {
        [dx_asset(), release_assets(), gazelle_asset()].concat()
    }

    fn release_tools() -> BTreeMap<String, PathBuf> {
        let gazelle = dx_testing::env_text("DX_E2E_GAZELLE");
        let gazelle = dx_testing::rlocation(gazelle.trim()).expect("DX_E2E_GAZELLE");
        dx_testing::env_text("DX_E2E_RELEASE_TOOLS")
            .split_whitespace()
            .map(|entry| {
                let (name, key) = entry.split_once('=').expect("DX_E2E_RELEASE_TOOLS");
                let path = dx_testing::rlocation(key).expect("DX_E2E_RELEASE_TOOLS");
                (name.to_owned(), path)
            })
            .chain([
                ("dx".to_owned(), dx_testing::dx_binary()),
                ("gazelle".to_owned(), gazelle),
            ])
            .collect()
    }

    fn release_pins_bzl(pins_bzl: &str, assets: &Path) -> String {
        let platform = dx_adopt::platform_key(OS, ARCH).expect("a dx platform");
        let registry = fill_pins::parse_registry(fill_pins::REGISTRY).expect("prebuilt registry");
        let mut pins = BTreeMap::new();
        let asset = |tool: &str| {
            let entry = registry
                .iter()
                .find(|entry| entry.tool == tool && entry.key == platform)
                .unwrap_or_else(|| panic!("{tool} has no release asset for {platform}"));
            assets.join(&entry.asset)
        };
        let dx = fs::read(dx_testing::dx_binary()).expect("read dx");
        let archive = asset("dx_archive");
        dx_deploy_tools::archive_tree(&[(&format!("dx{EXE_SUFFIX}"), &dx, 0o755)], &archive)
            .expect("archive dx");
        let mut staged = vec![("dx_archive".to_owned(), archive)];
        for (tool, path) in release_tools() {
            let target = asset(&tool);
            let _bytes = fs::copy(&path, &target).expect("stage a release asset");
            staged.push((tool, target));
        }
        for (tool, path) in staged {
            let sha256 = dx_testing::sha256_file(&path).expect("hash a release asset");
            let _new = pins.insert(tool, BTreeMap::from([(platform.to_owned(), sha256)]));
        }
        let template = format!("{}/{{asset}}", file_url(assets));
        let lines = pins_bzl
            .lines()
            .take_while(|line| !line.starts_with("PINS = "))
            .map(|line| {
                if line.starts_with("URL_TEMPLATE = ") {
                    format!("URL_TEMPLATE = \"{template}\"\n")
                } else {
                    format!("{line}\n")
                }
            })
            .collect::<String>();
        let pins = serde_json::to_string(&pins).expect("pins");
        format!("{lines}PINS = {pins}\n")
    }

    fn files_from(root: &Path, dir: &Path, checkout: &Path, found: &mut Vec<(String, Vec<u8>)>) {
        for entry in fs::read_dir(dir).expect("list the rules_dx runfiles") {
            let entry = entry.expect("a runfiles entry");
            let path = entry.path();
            if dir == root && entry.file_name().to_string_lossy().starts_with("bazel-") {
                continue;
            }
            if path.is_dir() {
                files_from(root, &path, checkout, found);
                continue;
            }
            let real = dx_testing::must(
                fs::canonicalize(&path).map_err(|error| {
                    format!("{}: {error}: {:?}", path.display(), fs::read_link(&path))
                }),
                "resolve a runfile",
            );
            if !dx_path::without_verbatim(&real).starts_with(checkout) {
                continue;
            }
            let name = path.strip_prefix(root).expect("a file below the root");
            let name = name.to_string_lossy().replace('\\', "/");
            found.push((name, fs::read(&path).expect("read a runfile")));
        }
    }

    fn publish_release(scratch: &Path, checkout: &Path, version: &str) -> String {
        let assets = scratch.join("assets");
        fs::create_dir_all(&assets).expect("create the release dir");
        let rules = dx_testing::must(
            dx_testing::rules_dx_runfiles(),
            "find the rules_dx runfiles",
        );
        let mut files = Vec::new();
        files_from(&rules, &rules, checkout, &mut files);
        let prefix = format!("rules_dx-{version}");
        let members: Vec<(String, Vec<u8>)> = files
            .into_iter()
            .map(|(name, data)| {
                let data = if name == "cli/prebuilt/pins.bzl" {
                    release_pins_bzl(&String::from_utf8(data).expect("pins.bzl"), &assets)
                        .into_bytes()
                } else {
                    data
                };
                (format!("{prefix}/{name}"), data)
            })
            .collect();
        let members: Vec<(&str, &[u8], u32)> = members
            .iter()
            .map(|(name, data)| (name.as_str(), data.as_slice(), 0o755))
            .collect();
        let archive = assets.join(format!("{prefix}.tar.gz"));
        dx_deploy_tools::archive_tree(&members, &archive).expect("write the release archive");
        let image = fs::read(&archive).expect("read the release archive");
        let integrity = format!("sha256-{}", STANDARD.encode(Sha256::digest(&image)));
        let source_target = format!("/v{version}/source.json");
        let archive_target = format!("/v{version}/{prefix}.tar.gz");
        let base = std::sync::Arc::new(std::sync::OnceLock::<String>::new());
        let served_base = std::sync::Arc::clone(&base);
        let (url, _log) = dx_testing::http::serve(move |target| {
            if target == source_target {
                let source = serde_json::json!({
                    "integrity": integrity,
                    "strip_prefix": prefix,
                    "url": format!("{}{archive_target}", served_base.get()?),
                });
                return Some(dx_testing::http::Reply {
                    body: source.to_string().into_bytes(),
                    content_type: "application/json",
                });
            }
            (target == archive_target).then(|| dx_testing::http::Reply {
                body: image.clone(),
                content_type: "application/gzip",
            })
        })
        .expect("serve the release");
        base.get_or_init(|| url).clone()
    }

    fn first_run_files(name: &str) -> BTreeMap<String, String> {
        let fixture = format!("tools/ci/{name}/");
        dx_testing::env_text("DX_E2E_FIRST_RUN")
            .split_whitespace()
            .map(|key| {
                let rel = key
                    .split_once(&fixture)
                    .and_then(|(_, rel)| rel.rsplit_once('.'))
                    .expect("DX_E2E_FIRST_RUN");
                let path = dx_testing::rlocation(key).expect("DX_E2E_FIRST_RUN");
                (rel.0.to_owned(), dx_testing::read(&path))
            })
            .collect()
    }

    fn consumer_files(setup: &Setup) -> BTreeMap<String, String> {
        let rules = (setup.rules)().expect("rules_dx");
        let assets = (setup.assets)();
        let key = dx_testing::env_text("DX_E2E_JSON");
        let snapshot = dx_testing::rlocation(key.trim()).expect("DX_E2E_JSON");
        let files: BTreeMap<String, String> =
            serde_json::from_str(&dx_testing::read(&snapshot)).expect("e2e.json");
        files
            .into_iter()
            .map(|(rel, text)| {
                let mut text = with_local_rules_dx(&rel, &text, &rules);
                if setup
                    .workspaces
                    .iter()
                    .any(|workspace| Path::new(workspace).join("MODULE.bazel") == Path::new(&rel))
                {
                    text.push_str(&assets);
                }
                (rel, text)
            })
            .collect()
    }

    fn with_local_rules_dx(rel: &str, text: &str, rules: &Path) -> String {
        let up = vec![".."; rel.matches('/').count() + 1].join("/");
        let relative = format!(
            "local_path_override(\n    module_name = \"rules_dx\",\n    path = \"{up}\",\n)\n"
        );
        let local = text.replace(&relative, &dx_module_bazel::local_rules_dx(rules));
        assert!(
            local != text || !text.contains("module_name = \"rules_dx\""),
            "{rel} overrides rules_dx with a path other than {up}"
        );
        local
    }

    #[test]
    fn generate_with_a_gazelle_from_source_changes_no_kept_file() {
        let consumer = Consumer::new(&SOURCE_GAZELLE);
        let changed = consumer.changed_kept_files();
        assert!(
            changed.is_empty(),
            "dx generate changed files git keeps:\n{}",
            changed.join("\n")
        );
    }

    #[test]
    fn dx_check_passes_on_the_generated_consumer() {
        let consumer = Consumer::new(&SOURCE_TOOLS);
        let mut check = vec!["@rules_dx//dx/launch:dx", "--", "check", "--"];
        check.extend(consumer.flags.iter().map(String::as_str));
        let checked = consumer.bazel("", "run", &check);
        assert!(
            checked.status.success(),
            "dx check:\n{}",
            checked.combined()
        );
    }

    #[test]
    fn coverage_counts_the_lines_of_a_linked_cc_library() {
        let consumer = Consumer::new(&SOURCE_TOOLS);
        for (rel, text) in LINKED_CC_FILES {
            consumer.case.write(rel, text);
        }
        let covered = consumer.dx("", &["coverage", "//linked_cc:answer_test"], &[]);
        let report = consumer
            .case
            .join("bazel-testlogs/linked_cc/answer_test/coverage.dat");
        let report = dx_testing::read(&report);
        let () = dx_testing::must(
            fs::remove_dir_all(consumer.case.join("linked_cc")),
            "remove the linked C++ files",
        );
        assert!(
            covered.status.success(),
            "dx coverage:\n{}",
            covered.combined()
        );
        assert!(
            report.lines().any(|line| line == "SF:linked_cc/answer.cc"),
            "{report}"
        );
    }

    #[test]
    fn schemas_are_checked_without_a_setting() {
        let consumer = Consumer::new(&SOURCE_TOOLS);
        for (rel, text) in SCHEMA_FILES {
            consumer.case.write(rel, text);
        }
        let builds = [
            (SCHEMA_LIBRARIES, false),
            ("@rules_dx//config:tool_schema_check_default", true),
        ]
        .map(|(target, needs)| {
            let checker = format!("filter(quality_schema_check, deps({target}))");
            (consumer.bazel("", "cquery", &[&checker]), needs)
        });
        let checked = consumer.dx("", &["typecheck", "//schema_check:all"], &[]);
        let () = dx_testing::must(
            fs::remove_dir_all(consumer.case.join("schema_check")),
            "remove the files with a schema",
        );
        let output = checked.combined();
        assert!(!checked.status.success(), "the bad files pass:\n{output}");
        assert!(output.contains("is not of type"), "{output}");
        for name in [
            "named.json",
            "named.toml",
            "named.yaml",
            "named.template",
            "manifest.yaml",
        ] {
            assert!(output.contains(name), "{name} is not reported:\n{output}");
        }
        for (analyzed, needs) in builds {
            let queried = analyzed.combined();
            assert!(analyzed.status.success(), "cquery:\n{queried}");
            assert_eq!(!analyzed.stdout.trim().is_empty(), needs, "{queried}");
        }
    }

    #[test]
    fn check_apply_settles_a_file_that_two_toml_tools_lay_out_differently() {
        let consumer = Consumer::new(&SOURCE_TOOLS);
        consumer.case.write("toml_check/BUILD.bazel", TOML_BUILD);
        consumer.case.write("toml_check/tables.toml", TOML_WRITTEN);
        let runs = ["first", "second"].map(|name| {
            let checked = consumer.dx(
                "",
                &["check", "--apply", "//toml_check:all", "--output=json"],
                &[],
            );
            let text = dx_testing::read(&consumer.case.join("toml_check/tables.toml"));
            (name, checked, text)
        });
        let () = dx_testing::must(
            fs::remove_dir_all(consumer.case.join("toml_check")),
            "remove the TOML file",
        );
        for (name, checked, text) in &runs {
            let output = checked.combined();
            assert_eq!(text, TOML_SETTLED, "{name} run:\n{output}");
            assert!(checked.status.success(), "{name} run:\n{output}");
        }
    }

    #[test]
    fn a_windows_link_drops_the_build_directory() {
        let consumer = Consumer::new(&SOURCE_TOOLS);
        consumer.case.write("linked/BUILD.bazel", LINKED_BUILD);
        consumer.case.write(
            "linked/main.rs",
            &format!("fn main() {{\n    println!(\"{}\");\n}}\n", nonce()),
        );
        let [built, listed] = [vec!["build"], vec!["cquery", "--output=files"]].map(|verb| {
            let mut rest: Vec<&str> = verb.iter().skip(1).copied().collect();
            rest.extend(LINKED_FLAGS);
            rest.push(LINKED);
            consumer.bazel("", verb[0], &rest)
        });
        let info = bazel_in(
            consumer.case.root(),
            &["info", "output_base", "execution_root"],
        );
        let () = dx_testing::must(
            fs::remove_dir_all(consumer.case.join("linked")),
            "remove the linked program",
        );
        assert!(built.status.success(), "build:\n{}", built.combined());
        assert!(listed.status.success(), "cquery:\n{}", listed.combined());
        assert!(info.status.success(), "bazel info:\n{}", info.combined());
        let dir = |key: &str| {
            info.stdout
                .lines()
                .find_map(|line| line.strip_prefix(key))
                .expect("bazel info names the directory")
                .trim()
                .to_owned()
        };
        let build_dir = searchable(dir("output_base: ").as_bytes());
        let execroot = dir("execution_root: ");
        let mut extensions = BTreeSet::new();
        for rel in listed.stdout.lines().filter(|line| !line.is_empty()) {
            let file = Path::new(&execroot).join(rel);
            let bytes = fs::read(&file).expect("read the linked file");
            assert!(
                !searchable(&bytes).contains(&build_dir),
                "{rel} contains the build directory {build_dir}"
            );
            extensions.extend(
                file.extension()
                    .map(|ext| ext.to_string_lossy().into_owned()),
            );
        }
        assert_eq!(
            extensions,
            BTreeSet::from(["exe".to_owned(), "pdb".to_owned()]),
            "{}",
            listed.combined()
        );
    }

    fn searchable(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes)
            .replace('\\', "/")
            .to_ascii_lowercase()
    }

    #[test]
    fn a_failed_validation_keeps_the_findings_and_fails_the_lint() {
        let consumer = Consumer::new(&SOURCE_TOOLS);
        for (rel, text) in FAILED_VALIDATION_FILES {
            consumer.case.write(rel, text);
        }
        let built = consumer.bazel("", "build", &["//failed_validation:invalid"]);
        let linted = consumer.dx(
            "",
            &[
                "lint",
                "//failed_validation:invalid",
                "//failed_validation:dependent_ü",
                "--output=json",
            ],
            &[],
        );
        let () = dx_testing::must(
            fs::remove_dir_all(consumer.case.join("failed_validation")),
            "remove the files with a failed validation",
        );
        let invalid = built.combined();
        assert!(
            !built.status.success(),
            "the invalid target builds:\n{invalid}"
        );
        assert!(invalid.contains("LuacCheck"), "{invalid}");
        let output = linted.combined();
        assert!(!linted.status.success(), "the lint passes:\n{output}");
        let events = json_events(&linted.stdout);
        let found: BTreeSet<(&str, &str)> = events_of_kind(&events, "diagnostic")
            .into_iter()
            .filter(|event| event["tool"] == "typos")
            .filter_map(|event| {
                Some((
                    event["path"].as_str()?,
                    event["origins"][0]["target"].as_str()?,
                ))
            })
            .collect();
        assert_eq!(
            found,
            BTreeSet::from([
                (
                    "failed_validation/dependent.lua",
                    "//failed_validation:dependent_ü",
                ),
                (
                    "failed_validation/invalid.lua",
                    "//failed_validation:invalid",
                ),
            ]),
            "{output}"
        );
        assert_eq!(
            finished_event(&events)["results_complete"],
            false,
            "{output}"
        );
    }

    #[test]
    fn an_edit_reruns_only_the_checks_of_the_file_and_of_its_dependents() {
        let consumer = Consumer::new(&SOURCE_TOOLS);
        for (rel, text) in EDITED_FILES {
            consumer.case.write(rel, text);
        }
        let log = consumer.case.root().with_file_name("spawns.json");
        let log_flag = format!("--execution_log_json_file={}", log.display());
        let runs = [None, Some("base"), Some("dependent")].map(|edited| {
            if let Some(name) = edited {
                consumer
                    .case
                    .write(format!("edited/{name}.lua"), EDITED_TEXT);
            }
            let checked = consumer.dx("", &["check", "//edited:all"], &[&log_flag]);
            (checked, checks_run(&dx_testing::read(&log)))
        });
        let () = dx_testing::must(
            fs::remove_dir_all(consumer.case.join("edited")),
            "remove the edited files",
        );
        for (checked, _) in &runs {
            assert!(
                checked.status.success(),
                "dx check:\n{}",
                checked.combined()
            );
        }
        let [(_, first), (_, base), (_, dependent)] = runs;
        for name in ["base", "dependent", "unrelated"] {
            assert_eq!(first.get(name), Some(&every_check()), "{name}: {first:?}");
        }
        assert_eq!(
            base,
            BTreeMap::from([
                ("base".to_owned(), every_check()),
                (
                    "dependent".to_owned(),
                    BTreeSet::from(["DxRealQualityTypecheck".to_owned()]),
                ),
            ])
        );
        assert_eq!(
            dependent,
            BTreeMap::from([("dependent".to_owned(), every_check())])
        );
    }

    fn every_check() -> BTreeSet<String> {
        ["Format", "Lint", "Typecheck"]
            .map(|phase| format!("DxRealQuality{phase}"))
            .into()
    }

    fn checks_run(log: &str) -> BTreeMap<String, BTreeSet<String>> {
        let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for spawn in serde_json::Deserializer::from_str(log).into_iter::<serde_json::Value>() {
            let spawn = spawn.expect("a spawn of the execution log");
            let field = |name: &str| spawn[name].as_str().expect("a spawn has text here");
            let label = field("targetLabel");
            let target = label.strip_prefix("//edited:").unwrap_or(label);
            let checks = found
                .entry(target.trim_end_matches("_upstream").to_owned())
                .or_default();
            let mnemonic = field("mnemonic");
            if mnemonic.starts_with("DxRealQuality") {
                let _new = checks.insert(mnemonic.to_owned());
            }
        }
        found
    }

    fn allow_path_mapping(case: &Case) {
        // Why: the nested rc forces unsandboxed spawns, which cannot run the preset's path mapping.
        case.write(
            "user.bazelrc",
            &format!("build --strategy_regexp=.*={PATH_MAPPING_STRATEGIES}\n"),
        );
    }

    #[test]
    fn a_gemfile_with_logic_is_imported_locked_and_its_gems_resolve() {
        let case = case("gemfile_import");
        let checkout = dx_testing::must(dx_testing::rules_dx_source(), "find the rules_dx source");
        let version = dx_testing::must(
            dx_testing::rules_dx_version(&checkout),
            "read the rules_dx version",
        );
        for (rel, text) in GEMFILE_WITH_LOGIC {
            case.write(rel, text);
        }
        case.write(
            "MODULE.bazel",
            &format!(
                "module(name = \"shop\")\n\nbazel_dep(name = \"rules_dx\", version = \"{version}\")\n{}{}",
                dx_module_bazel::local_rules_dx(&checkout),
                dx_and_gazelle_assets(),
            ),
        );
        allow_path_mapping(&case);
        let flags = iter::once(spawn_strategy())
            .chain(upload_flag(&case).map(str::to_owned))
            .collect::<Vec<_>>();
        let host = host_path();
        let steps: [(&[&str], bool); 2] = [(INIT, false), (&["test", "//..."], true)];
        for (verb, takes_flags) in steps {
            let mut command = case.command(&dx_testing::dx_binary(), &[("PATH", &host)]);
            let _configured = command
                .current_dir(case.root())
                .args(verb)
                .stdin(Stdio::null());
            if takes_flags {
                let _flags = command.arg("--").args(&flags);
            }
            let done = case.capture(command, "dx");
            assert!(
                done.status.success(),
                "dx {}:\n{}",
                verb.join(" "),
                done.combined()
            );
        }
    }

    struct FirstRun {
        case: Case,
        release: String,
        flags: Vec<String>,
        host: String,
    }

    impl FirstRun {
        fn new(name: &str) -> Self {
            let case = case(name);
            let checkout =
                dx_testing::must(dx_testing::rules_dx_source(), "find the rules_dx source");
            let version = dx_testing::must(
                dx_testing::rules_dx_version(&checkout),
                "read the rules_dx version",
            );
            let release = PathBuf::from(dx_testing::env_text("TEST_TMPDIR"))
                .join("release")
                .join(name);
            let release = publish_release(&release, &checkout, &version);
            for (rel, text) in first_run_files(name) {
                case.write(rel, &text);
            }
            allow_path_mapping(&case);
            let flags = iter::once(spawn_strategy())
                .chain(upload_flag(&case).map(str::to_owned))
                .collect::<Vec<_>>();
            Self {
                case,
                release,
                flags,
                host: host_path(),
            }
        }

        fn dx(&self, verb: &[&str], takes_flags: bool) -> Run {
            let envs = [
                ("PATH", self.host.as_str()),
                ("DX_RELEASE_BASE_URL", self.release.as_str()),
            ];
            let mut command = self.case.command(&dx_testing::dx_binary(), &envs);
            let _configured = command
                .current_dir(self.case.root())
                .args(verb)
                .stdin(Stdio::null());
            if takes_flags {
                let _flags = command.arg("--").args(&self.flags);
            }
            self.case.capture(command, "dx")
        }

        fn passes(&self, verb: &[&str], takes_flags: bool) {
            let done = self.dx(verb, takes_flags);
            assert!(
                done.status.success(),
                "dx {}:\n{}",
                verb.join(" "),
                done.combined()
            );
        }
    }

    #[test]
    fn a_fresh_project_in_the_other_languages_passes_from_init_to_check() {
        let project = FirstRun::new("first_run_languages");
        project.passes(INIT, false);
        project.passes(&["generate", "--apply"], true);
        project.passes(&["build", "//..."], true);
        project.passes(&["test", "//..."], true);
        project.passes(&["check"], true);
    }

    #[test]
    fn a_fresh_project_passes_from_init_to_check_and_repairs_a_stale_include() {
        let project = FirstRun::new("first_run");
        project.passes(INIT, false);
        project.passes(&["generate", "--apply"], true);
        project.passes(&["build", "//..."], true);
        project.passes(&["test", "//..."], true);
        project.passes(&["check"], true);

        let include = project
            .case
            .root()
            .join("third_party/rules_dx/rules_dx.MODULE.bazel");
        let written = dx_testing::read(&include);
        let stale = written.replace(".patch\"", ".removed.patch\"");
        assert_ne!(stale, written, "the include names no patch");
        fs::write(&include, stale).expect("make the include stale");
        let broken = project.dx(&["build", "//..."], true);
        assert!(
            !broken.status.success(),
            "a stale include still builds:\n{}",
            broken.combined()
        );
        project.passes(&["generate", "--apply"], true);
        project.passes(&["check"], true);
    }

    #[test]
    fn the_root_only_tags_of_a_dependency_are_ignored() {
        let consumer = Consumer::new(&PREBUILT);
        for package in ROOT_ONLY_PACKAGES {
            let queried = consumer.bazel("root_only_tag", "query", &[package]);
            assert!(
                queried.status.success(),
                "bazel query {package}:\n{}",
                queried.combined()
            );
        }
        assert_reads_only_analysis_inputs(&consumer.case.join("root_only_tag"));
    }

    #[test]
    fn dx_check_passes_with_the_prebuilt_dx() {
        let consumer = Consumer::new(&PREBUILT);
        let mut check = vec!["@rules_dx//dx/launch:dx", "--", "check", "--"];
        check.extend(consumer.flags.iter().map(String::as_str));
        let checked = consumer.bazel("root_only_tag", "run", &check);
        assert!(
            checked.status.success(),
            "dx check:\n{}",
            checked.combined()
        );
        assert_reads_only_analysis_inputs(&consumer.case.join("root_only_tag"));
    }

    #[test]
    fn dx_phases_of_one_language_fetch_no_linter_of_another() {
        let rules = dx_testing::must(
            dx_testing::rules_dx_runfiles(),
            "find the rules_dx runfiles",
        );
        let module = format!(
            "{}\n{}\n{LUA_FORMATTER}",
            compose::RULES_DX_PATCHES_INCLUDE,
            prebuilt_assets()
        );
        let case = Case::consumer_at("one_language_check", &rules, &module);
        let _include = dx_testing::must(
            compose::write_user_patches(case.root()),
            "write the rules_dx patches",
        );
        for (rel, text) in SEVERAL_LANGUAGES {
            case.write(rel, text);
        }
        let consumer = Consumer {
            case,
            flags: vec!["--nobuild".to_owned()],
            kept: BTreeMap::new(),
        };
        for phase in ["format", "lint", "typecheck"] {
            let planned = consumer.dx("", &[phase, "//lib:all"], &[]);
            let output = planned.combined();
            assert!(planned.status.success(), "dx {phase}:\n{output}");
            assert!(
                fetched_linter_of(&consumer.case, "lua", phase),
                "dx {phase} fetched no {phase} tool of Lua:\n{output}"
            );
            assert_eq!(
                foreign_linters(&consumer.case, "lua"),
                Vec::<String>::new(),
                "dx {phase}:\n{output}"
            );
        }
    }

    #[test]
    fn the_source_dx_analyses_in_a_consumer() {
        let rules = dx_testing::must(
            dx_testing::rules_dx_runfiles(),
            "find the rules_dx runfiles",
        );
        let case = Case::consumer_at("source_dx_consumer", &rules, SOURCE_DX_MODULE);
        let _include = dx_testing::must(
            compose::write_user_patches(case.root()),
            "write the rules_dx patches",
        );
        let mut build = vec!["build", "--color=no", "--curses=no", "--nobuild"];
        build.extend(upload_flag(&case));
        build.push(SOURCE_DX);
        let analyzed = case.bazel(&build);
        assert!(
            analyzed.status.success(),
            "bazel build --nobuild {SOURCE_DX}:\n{}",
            analyzed.combined()
        );
        assert_reads_only_analysis_inputs(case.root());
    }

    #[test]
    fn upgrading_rules_dx_by_an_unrelated_edit_reruns_no_action() {
        let before = dx_testing::must(
            dx_testing::rules_dx_runfiles(),
            "find the rules_dx runfiles",
        );
        let file = before.join(UPGRADED_FILE);
        let edited = format!("{}{UNRELATED_DX_EDIT}", dx_testing::read(&file));
        let scratch = dx_test_scratch::tempdir("rules_dx_upgrade");
        let after = scratch.path();
        dx_testing::shadow_tree(&before, after, Path::new(UPGRADED_FILE), &edited);
        let case = Case::consumer_at("upgrade_consumer", &before, "");
        case.write(
            "BUILD.bazel",
            &STAMP_BUILD.replace("{run}", &nonce().to_string()),
        );
        let build = ["build", "--color=no", "--curses=no", "//:stamp"];
        let first = case.bazel(&build);
        assert!(first.status.success(), "first build:\n{}", first.combined());
        let module = dx_testing::read(&case.join("MODULE.bazel"));
        let upgraded = module.replace(
            &dx_module_bazel::local_rules_dx(&before),
            &dx_module_bazel::local_rules_dx(after),
        );
        assert_ne!(upgraded, module, "MODULE.bazel names no local rules_dx");
        case.write("MODULE.bazel", &upgraded);
        let second = case.bazel(&build);
        let output = second.combined();
        assert!(second.status.success(), "second build:\n{output}");
        assert!(
            first.combined().contains(", 1 local"),
            "the first build ran no action:\n{}",
            first.combined()
        );
        assert!(
            !output.contains(" local"),
            "the upgrade reran an action:\n{output}"
        );
    }
}
