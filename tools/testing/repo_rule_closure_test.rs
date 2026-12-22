#[cfg(test)]
#[path = "starlark_source.rs"]
mod starlark_source;

#[cfg(test)]
mod tests {
    use crate::starlark_source::{
        bzl_files, parse, resolve_load, statements, string_literal, visit_exprs,
    };
    use starlark_syntax::syntax::ast::{
        ArgumentP, AssignTargetP, AstArgument, AstExpr, AstStmt, ExprP, StmtP,
    };
    use starlark_syntax::syntax::uniplate::Visit;
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    const AGGREGATE_DOC: &str = "Generated from every ";

    const PINS_DATA: &str = "core/pins_data.bzl";

    const PIN_ENTRIES: &str = "core/pins";

    const CLOSURES: &[(&str, &[&str])] = &[
        (
            "android/private/sdk/archives.bzl",
            &["core/fetch.bzl", "core/host.bzl"],
        ),
        (
            "android/private/sdk/repos.bzl",
            &[
                "core/cells.bzl",
                "core/host.bzl",
                "core/modules/platform_keys.bzl",
                "core/platform_table.bzl",
                "core/pins/dx_android.bzl",
            ],
        ),
        (
            "android/private/toolchain/repos.bzl",
            &[
                "android/private/platforms/defs.bzl",
                "android/private/platforms/validate.bzl",
                "android/private/sdk/archives.bzl",
                "android/private/sdk/repos.bzl",
                "core/cell_archive.bzl",
                "core/cells.bzl",
                "core/fetch.bzl",
                "core/ghcr.bzl",
                "core/host.bzl",
                "core/modules/platform_keys.bzl",
                "core/modules/platforms.bzl",
                "core/platform_table.bzl",
                "core/pins/dx_android.bzl",
                "core/private/toolchain_target.bzl",
                "core/toolchain_hub.bzl",
            ],
        ),
        (
            "ansible/private/lock/collections_repo.bzl",
            &["core/fetch.bzl"],
        ),
        (
            "appimage/private/repos.bzl",
            &[
                "appimage/private/pins.bzl",
                "core/fetch.bzl",
                "core/host.bzl",
                "core/pins/dx_appimage.bzl",
            ],
        ),
        ("avro/extensions.bzl", &[]),
        ("bicep/private/registry.bzl", &["core/fetch.bzl"]),
        (
            "cc/private/toolchain/gcc_repo/archives.bzl",
            &["core/fetch.bzl"],
        ),
        (
            "cc/private/toolchain/gcc_repo/defs.bzl",
            &[
                "cc/private/toolchain/gcc_repo/archives.bzl",
                "core/fetch.bzl",
                "core/private/platform_constraints.bzl",
                "core/private/toolchain_target.bzl",
            ],
        ),
        ("cc/private/toolchain/hub_repo.bzl", &[]),
        (
            "cc/private/toolchain/runtime_notice.bzl",
            &["core/fetch.bzl"],
        ),
        (
            "cli/bep/proto/repo.bzl",
            &["core/fetch.bzl", "tools/bazelisk/release.bzl"],
        ),
        ("cli/sbom/schema/extensions.bzl", &["core/fetch.bzl"]),
        ("cli/tests/entrypoint/repos.bzl", &["cli/prebuilt/pins.bzl"]),
        ("config/rust_settings.bzl", &[]),
        (
            "core/cell_archive.bzl",
            &["core/fetch.bzl", "core/ghcr.bzl"],
        ),
        ("core/lock_repo.bzl", &["core/fetch.bzl"]),
        ("core/msys2/sh/extensions.bzl", &[]),
        (
            "core/pinned_archive.bzl",
            &["core/fetch.bzl", "core/package_metadata.bzl"],
        ),
        ("core/quality/artifacts/tests/hub/repos.bzl", &[]),
        (
            "core/quality/artifacts/tool_repo.bzl",
            &["core/fetch.bzl", "core/quality/artifacts/acquire.bzl"],
        ),
        ("cuda/private/license.bzl", &[]),
        (
            "d/private/toolchain/archives.bzl",
            &[
                "core/deb_closure.bzl",
                "core/fetch.bzl",
                "core/fetch_files.bzl",
                "core/host.bzl",
                "core/pins/dx_seven_zip.bzl",
                "core/seven_zip.bzl",
            ],
        ),
        (
            "deploy/private/release/inventory_texts.bzl",
            &["core/fetch.bzl", "core/fetch_files.bzl"],
        ),
        ("elixir/private/hex.bzl", &["core/fetch.bzl"]),
        ("elixir/private/lock/hex_repo.bzl", &["core/fetch.bzl"]),
        (
            "elixir/private/toolchain/repos.bzl",
            &["core/fetch.bzl", "elixir/private/hex.bzl"],
        ),
        (
            "erlang/private/toolchain/archives.bzl",
            &[
                "core/deb_closure.bzl",
                "core/fetch.bzl",
                "core/fetch_files.bzl",
            ],
        ),
        ("fortran/private/toolchain/repos.bzl", &["core/fetch.bzl"]),
        (
            "haskell/private/toolchain/hackage_package.bzl",
            &["core/fetch.bzl", "haskell/private/toolchain/packages.bzl"],
        ),
        (
            "haskell/private/toolchain/repos.bzl",
            &[
                "core/deb_closure.bzl",
                "core/fetch.bzl",
                "core/fetch_files.bzl",
                "core/host.bzl",
                "haskell/private/toolchain/package_db.bzl",
            ],
        ),
        (
            "java/private/grpc/repo.bzl",
            &[
                "core/deb_closure.bzl",
                "core/fetch.bzl",
                "core/fetch_files.bzl",
                "core/host.bzl",
                "core/jammy_runtime.bzl",
                "core/pins/dx_jammy.bzl",
            ],
        ),
        ("javascript/private/dev_hub.bzl", &[]),
        ("ocaml/private/quality/repos.bzl", &["core/fetch.bzl"]),
        ("ocaml/private/toolchain/archives.bzl", &["core/fetch.bzl"]),
        ("perl/private/hub.bzl", &[]),
        ("php/private/coverage/repos.bzl", &["core/fetch.bzl"]),
        (
            "php/private/toolchain/archives.bzl",
            &["core/fetch.bzl", "core/package_metadata.bzl"],
        ),
        (
            "python/private/interpreters.bzl",
            &[
                "core/cell_archive.bzl",
                "core/fetch.bzl",
                "core/ghcr.bzl",
                "core/modules/platform_keys.bzl",
                "core/platform_table.bzl",
                "core/private/toolchain_target.bzl",
                "core/toolchain_hub.bzl",
                "python/private/pbs_stripped.bzl",
            ],
        ),
        ("python/tests/sdist_cargo_vendor.bzl", &["core/fetch.bzl"]),
        (
            "qt/private/toolchain/archives.bzl",
            &[
                "core/fetch.bzl",
                "core/fetch_files.bzl",
                "core/host.bzl",
                "core/pins/dx_qt.bzl",
                "core/pins/dx_seven_zip.bzl",
                "core/seven_zip.bzl",
                "qt/private/toolchain/layout_linux.bzl",
                "qt/private/toolchain/layout_macos.bzl",
                "qt/private/toolchain/layout_windows.bzl",
                "qt/private/toolchain/sdk.bzl",
            ],
        ),
        ("qt/private/toolchain/hub_repo.bzl", &[]),
        (
            "ruby/private/coverage/repos.bzl",
            &[
                "core/fetch.bzl",
                "core/pins/dx_ruby.bzl",
                "ruby/private/coverage/pins.bzl",
            ],
        ),
        (
            "ruby/private/gems_repo.bzl",
            &["core/fetch.bzl", "core/pins/dx_ruby.bzl"],
        ),
        ("rust/private/crate_licenses_repo.bzl", &[]),
        (
            "scala/private/toolchain/config_extension.bzl",
            &[
                "core/cell_archive.bzl",
                "core/fetch.bzl",
                "core/ghcr.bzl",
                "core/hub.bzl",
                "core/modules/platform_keys.bzl",
                "core/platform_table.bzl",
                "core/private/toolchain_target.bzl",
                "core/toolchain_hub.bzl",
            ],
        ),
        ("swift/private/toolchain/archives.bzl", &["core/fetch.bzl"]),
        (
            "swift/private/toolchain/repos.bzl",
            &[
                "core/fetch.bzl",
                "core/host.bzl",
                "swift/private/toolchain/archives.bzl",
            ],
        ),
        ("terraform/private/provider_repo.bzl", &["core/fetch.bzl"]),
        ("tools/bazelrc/repos.bzl", &[]),
        ("tools/ci/repos.bzl", &[]),
        ("tools/docs/ruby/repos.bzl", &["core/fetch.bzl"]),
        ("tools/docs/site/browser/archives.bzl", &["core/fetch.bzl"]),
        (
            "typescript/private/playwright/archives.bzl",
            &[
                "core/deb_closure.bzl",
                "core/fetch.bzl",
                "core/fetch_files.bzl",
                "core/jammy_runtime.bzl",
                "core/pins/dx_jammy.bzl",
                "typescript/private/playwright/closure.bzl",
            ],
        ),
    ];

    const NOT_REPRODUCIBLE: &[(&str, &str, &str)] = &[
        (
            "core/quality/artifacts/acquire_test/repos.bzl",
            "acquire_fixture_repo",
            "fails on the host PATH, an environment input",
        ),
        (
            "core/archive_starlark.bzl",
            "archive_starlark",
            "copies files of other repositories, which are its inputs but not its key",
        ),
        (
            "core/quality/bundle_repo.bzl",
            "dx_quality_repo",
            "reads DX_QUALITY_SET from the environment",
        ),
        (
            "core/repo.bzl",
            "hub_repo",
            "hubs are read while other repositories fetch, so they stay uncached",
        ),
        (
            "tools/testing/hermetic/host_facts.bzl",
            "dx_isolation_host",
            "lists host directories, which are environment inputs",
        ),
        (
            "haskell/private/toolchain/hub.bzl",
            "haskell_hub",
            "writes the hub for the host os and arch",
        ),
        (
            "platforms/private/hub.bzl",
            "platforms_hub",
            "writes the platform name of the host",
        ),
        (
            "ruby/private/seven_zip.bzl",
            "ruby_seven_zip",
            "fetches the 7-Zip extractor of the host",
        ),
    ];

    const PENDING_LANGUAGE_LOADS: &[(&str, &str)] = &[
        (
            "core/private/toolchains_hub.bzl",
            "ocaml/private/toolchain/repos.bzl",
        ),
        (
            "core/quality/artifacts/extension.bzl",
            "ocaml/private/quality/repos.bzl",
        ),
        (
            "core/quality/artifacts/ocaml_duniverse.bzl",
            "ocaml/private/toolchain/pins.bzl",
        ),
        (
            "core/quality/families/avro.bzl",
            "avro/private/providers.bzl",
        ),
        (
            "core/quality/families/capnproto.bzl",
            "capnproto/private/providers.bzl",
        ),
        (
            "core/quality/families/flatbuffers.bzl",
            "flatbuffers/private/defs.bzl",
        ),
        ("core/quality/families/php.bzl", "php/private/providers.bzl"),
        (
            "core/quality/families/thrift.bzl",
            "thrift/private/defs.bzl",
        ),
    ];

    const STABLE_VISIBILITY: [&str; 3] = ["public", "private", "//..."];

    const BANNED_COMMANDS: [&str; 3] = ["ln", "rm", "cp"];

    struct ForeignLoads {
        repo: &'static str,
        rule: &'static str,
        labels: &'static [&'static str],
        reason: &'static str,
        upstream: &'static str,
    }

    const ARCHIVE_FOREIGN_LOADS: &[ForeignLoads] = &[
        ForeignLoads {
            repo: "dx_windows_support",
            rule: "windows/private/extensions/msvc_runtime.bzl",
            labels: &["@bazel_tools//tools/build_defs/repo:utils.bzl"],
            reason: "loads update_attrs from @bazel_tools, so an edit to that file re-keys the MSVC runtime downloads",
            upstream: "hermeticbuild/windows_support",
        },
        ForeignLoads {
            repo: "dx_windows_support",
            rule: "windows/private/extensions/windows_sdk.bzl",
            labels: &[
                "@bazel_tools//tools/build_defs/repo:cache.bzl",
                "@bazel_tools//tools/build_defs/repo:utils.bzl",
            ],
            reason: "loads update_attrs and get_default_canonical_id from @bazel_tools, so an edit to either file re-keys the Windows SDK downloads",
            upstream: "hermeticbuild/windows_support",
        },
        ForeignLoads {
            repo: "rules_dotnet",
            rule: "dotnet/private/rules/nuget/nuget_archive.bzl",
            labels: &[
                "@bazel_skylib//lib:sets.bzl",
                "@bazel_skylib//lib:shell.bzl",
                "@bazel_skylib//rules:common_settings.bzl",
                "@bazel_tools//tools/build_defs/repo:utils.bzl",
            ],
            reason: "loads the netrc helpers from @bazel_tools, and skylib through BuildSettingInfo and dotnet/private/common.bzl, so an edit to any of those files re-keys every NuGet package",
            upstream: "bazel-contrib/rules_dotnet",
        },
        ForeignLoads {
            repo: "rules_scala",
            rule: "scala/scala_maven_import_external.bzl",
            labels: &["@bazel_tools//tools/build_defs/repo:utils.bzl"],
            reason: "loads the netrc helpers from @bazel_tools, so an edit to that file re-keys every Maven jar",
            upstream: "bazel-contrib/rules_scala",
        },
        ForeignLoads {
            repo: "rules_zig",
            rule: "zig/private/repo/zig_repository.bzl",
            labels: &["@bazel_tools//tools/build_defs/repo:utils.bzl"],
            reason: "loads update_attrs from @bazel_tools, so an edit to that file re-keys the Zig toolchain download",
            upstream: "hermeticbuild/rules_zig",
        },
    ];

    const CACHED_RULE: &str = "lang_repo = repository_rule(implementation = _impl)\n\ndef _impl(rctx):\n    return rctx.repo_metadata(reproducible = True)\n";

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Reproducible {
        True,
        False,
        Computed,
    }

    #[derive(Default)]
    struct Function {
        sets_reproducible: bool,
        calls: BTreeSet<String>,
    }

    #[derive(Default)]
    struct Bzl {
        aggregate: bool,
        loads: Vec<String>,
        rules: Vec<(String, String)>,
        functions: BTreeMap<String, Function>,
        metadata: Vec<Reproducible>,
        strings: Vec<String>,
        executed: Vec<String>,
        visible_to: Vec<String>,
    }

    type Files = BTreeMap<String, Bzl>;

    fn stmt_exprs<'ast>(stmt: &'ast AstStmt, visit: &mut impl FnMut(&'ast AstExpr)) {
        stmt.visit_children(|child| match child {
            Visit::Stmt(inner) => stmt_exprs(inner, visit),
            Visit::Expr(expr) => visit_exprs(expr, visit),
        });
    }

    fn identifier(expr: &AstExpr) -> Option<&str> {
        let ExprP::Identifier(ref ident) = expr.node else {
            return None;
        };
        Some(ident.node.ident.as_str())
    }

    fn callee_name(callee: &AstExpr) -> Option<&str> {
        match callee.node {
            ExprP::Dot(_, ref name) => Some(name.node.as_str()),
            _ => identifier(callee),
        }
    }

    fn named<'ast>(args: &'ast [AstArgument], name: &str) -> Option<&'ast AstExpr> {
        args.iter().find_map(|arg| match arg.node {
            ArgumentP::Named(ref key, ref value) if key.node == name => Some(value),
            _ => None,
        })
    }

    fn first_positional(args: &[AstArgument]) -> Option<&AstExpr> {
        args.iter().find_map(|arg| match arg.node {
            ArgumentP::Positional(ref value) => Some(value),
            _ => None,
        })
    }

    fn reproducible(value: &AstExpr) -> Reproducible {
        match identifier(value) {
            Some("True") => Reproducible::True,
            Some("False") => Reproducible::False,
            _ => Reproducible::Computed,
        }
    }

    impl Bzl {
        fn parse(path: &str, text: &str) -> Self {
            Self::read(path, text).unwrap_or_else(|error| panic!("{error}"))
        }

        fn read(path: &str, text: &str) -> starlark_syntax::Result<Self> {
            let module = parse(path, text)?;
            let top = statements(module.statement());
            let mut bzl = Self {
                aggregate: top.first().is_some_and(|first| {
                    matches!(first.node, StmtP::Expression(ref doc)
                        if string_literal(doc).is_some_and(|value| value.starts_with(AGGREGATE_DOC)))
                }),
                ..Self::default()
            };
            for stmt in top {
                match stmt.node {
                    StmtP::Load(ref load) => bzl.loads.push(load.module.node.clone()),
                    StmtP::Def(ref def) => {
                        let mut function = Function::default();
                        stmt_exprs(&def.body, &mut |expr| {
                            let ExprP::Call(ref callee, ref args) = expr.node else {
                                return;
                            };
                            if let Some(name) = identifier(callee) {
                                let _new = function.calls.insert(name.to_owned());
                            }
                            if named(&args.args, "reproducible")
                                .is_some_and(|value| reproducible(value) == Reproducible::True)
                            {
                                function.sets_reproducible = true;
                            }
                        });
                        let _previous = bzl.functions.insert(def.name.node.ident.clone(), function);
                    }
                    StmtP::Assign(ref assign) => {
                        if let AssignTargetP::Identifier(ref name) = assign.lhs.node
                            && let ExprP::Call(ref callee, ref args) = assign.rhs.node
                            && identifier(callee) == Some("repository_rule")
                        {
                            let implementation = named(&args.args, "implementation")
                                .or_else(|| first_positional(&args.args))
                                .and_then(identifier)
                                .unwrap_or_default();
                            bzl.rules
                                .push((name.node.ident.clone(), implementation.to_owned()));
                        }
                    }
                    _ => {}
                }
            }
            stmt_exprs(module.statement(), &mut |expr| {
                if let Some(value) = string_literal(expr) {
                    bzl.strings.push(value.to_owned());
                }
                let ExprP::Call(ref callee, ref args) = expr.node else {
                    return;
                };
                match callee_name(callee) {
                    Some("repo_metadata") => {
                        if let Some(value) = named(&args.args, "reproducible") {
                            bzl.metadata.push(reproducible(value));
                        }
                    }
                    Some("visibility") => {
                        if let Some(packages) = first_positional(&args.args) {
                            visit_exprs(packages, &mut |item| {
                                if let Some(package) = string_literal(item) {
                                    bzl.visible_to.push(package.to_owned());
                                }
                            });
                        }
                    }
                    Some("execute") => {
                        if let Some(argv) = first_positional(&args.args) {
                            visit_exprs(argv, &mut |item| {
                                if let Some(word) = string_literal(item) {
                                    bzl.executed.push(word.to_owned());
                                }
                            });
                        }
                    }
                    _ => {}
                }
            });
            Ok(bzl)
        }
    }

    fn closure(start: &str, files: &Files) -> BTreeSet<String> {
        let mut seen = BTreeSet::from([start.to_owned()]);
        let mut stack = vec![start.to_owned()];
        while let Some(file) = stack.pop() {
            let Some(bzl) = files.get(&file) else {
                continue;
            };
            for label in &bzl.loads {
                if let Some(loaded) = resolve_load(label, &file)
                    && seen.insert(loaded.clone())
                {
                    stack.push(loaded);
                }
            }
        }
        seen
    }

    fn defines_cached_repository_rule(bzl: &Bzl) -> bool {
        !bzl.rules.is_empty() && bzl.metadata.contains(&Reproducible::True)
    }

    fn offenders(files: &Files) -> (usize, Vec<String>) {
        let aggregates: BTreeSet<&String> = files
            .iter()
            .filter(|(_, bzl)| bzl.aggregate)
            .map(|(file, _)| file)
            .collect();
        let mut rules = 0_usize;
        let mut found = Vec::new();
        for (file, bzl) in files {
            if !defines_cached_repository_rule(bzl) {
                continue;
            }
            rules = rules.saturating_add(1);
            for reached in closure(file, files) {
                if aggregates.contains(&reached) {
                    found.push(format!("{file} loads {reached}"));
                }
            }
        }
        (rules, found)
    }

    fn family(file: &str) -> Option<String> {
        let parts: Vec<&str> = file.split('/').collect();
        let depth = if parts.first() == Some(&"core") { 2 } else { 1 };
        (parts.len() > depth)
            .then(|| parts.get(..depth).map(|own| own.join("/")))
            .flatten()
    }

    fn cached_rule_files(files: &Files) -> Vec<&String> {
        files
            .iter()
            .filter(|entry| defines_cached_repository_rule(entry.1))
            .map(|entry| entry.0)
            .collect()
    }

    fn load_set(file: &str, files: &Files) -> BTreeSet<String> {
        closure(file, files)
            .into_iter()
            .filter(|reached| reached != file && files.contains_key(reached))
            .collect()
    }

    fn consumer_lists(files: &Files) -> Vec<String> {
        cached_rule_files(files)
            .into_iter()
            .flat_map(|rule| closure(rule, files))
            .filter(|file| file.starts_with("core/"))
            .collect::<BTreeSet<String>>()
            .into_iter()
            .filter(|file| {
                files.get(file).is_some_and(|bzl| {
                    bzl.visible_to
                        .iter()
                        .any(|package| !STABLE_VISIBILITY.contains(&package.as_str()))
                })
            })
            .collect()
    }

    fn closure_drift(files: &Files, expected: &[(&str, &[&str])]) -> Vec<String> {
        let mut found = Vec::new();
        for file in cached_rule_files(files) {
            let actual = load_set(file, files);
            let Some(pair) = expected.iter().find(|pair| pair.0 == file.as_str()) else {
                found.push(format!(
                    "{file} is a cached repository rule missing from CLOSURES: {actual:?}"
                ));
                continue;
            };
            let allowed: BTreeSet<String> = pair.1.iter().map(|path| (*path).to_owned()).collect();
            for grown in actual.difference(&allowed) {
                found.push(format!("{file} now loads {grown}"));
            }
            for shrunk in allowed.difference(&actual) {
                found.push(format!(
                    "{file} no longer loads {shrunk}; remove it from CLOSURES"
                ));
            }
        }
        for pair in expected {
            let rule = pair.0;
            if !files.get(rule).is_some_and(defines_cached_repository_rule) {
                found.push(format!(
                    "{rule} in CLOSURES is not a cached repository rule file; remove it"
                ));
            }
        }
        found
    }

    fn language_dirs(root: &Path, files: &Files) -> BTreeSet<String> {
        files
            .keys()
            .filter_map(|file| file.split_once('/'))
            .map(|(dir, _)| dir)
            .filter(|dir| root.join(dir).join("lang.json").is_file())
            .map(str::to_owned)
            .collect()
    }

    fn is_test(file: &str) -> bool {
        file.ends_with("_tests.bzl") || file.contains("/tests/")
    }

    fn core_language_loads(
        files: &Files,
        languages: &BTreeSet<String>,
    ) -> BTreeSet<(String, String)> {
        let mut found = BTreeSet::new();
        for (file, bzl) in files {
            if !file.starts_with("core/") || is_test(file) {
                continue;
            }
            for loaded in bzl
                .loads
                .iter()
                .filter_map(|label| resolve_load(label, file))
            {
                if loaded
                    .split_once('/')
                    .is_some_and(|(dir, _)| languages.contains(dir))
                {
                    let _new = found.insert((file.clone(), loaded));
                }
            }
        }
        found
    }

    fn language_load_drift(
        files: &Files,
        languages: &BTreeSet<String>,
        pending: &[(&str, &str)],
    ) -> Vec<String> {
        let actual = core_language_loads(files, languages);
        let listed: BTreeSet<(String, String)> = pending
            .iter()
            .map(|pair| (pair.0.to_owned(), pair.1.to_owned()))
            .collect();
        let mut found: Vec<String> = actual
            .difference(&listed)
            .map(|pair| format!("{} loads {}", pair.0, pair.1))
            .collect();
        found.extend(listed.difference(&actual).map(|pair| {
            format!(
                "{} no longer loads {}; remove it from PENDING_LANGUAGE_LOADS",
                pair.0, pair.1
            )
        }));
        found
    }

    type Repos = BTreeMap<String, Files>;

    fn archive_texts() -> Repos {
        let keys = dx_testing::env_text("DX_ARCHIVE_BZLS");
        let mut repos = Repos::new();
        for key in keys.split_whitespace() {
            let path = dx_testing::rlocation(key).unwrap_or_else(|error| panic!("{key}: {error}"));
            let Some((repo, rel)) = key
                .split_once('/')
                .and_then(|(_, copied)| copied.split_once('/'))
            else {
                panic!("{key} is no <copy repository>/<archive>/<path>");
            };
            let _previous = repos.entry(repo.to_owned()).or_default().insert(
                rel.to_owned(),
                Bzl::read(key, &dx_testing::read(&path)).unwrap_or_default(),
            );
        }
        repos
    }

    fn archive_names() -> BTreeSet<String> {
        let key = dx_testing::env_text("DX_ARCHIVES");
        let path =
            dx_testing::rlocation(key.trim()).unwrap_or_else(|error| panic!("{key}: {error}"));
        let names: serde_json::Value =
            dx_testing::read_json(&path).unwrap_or_else(|error| panic!("{key}: {error}"));
        names
            .as_array()
            .unwrap_or_else(|| panic!("{key} is no JSON list"))
            .iter()
            .map(|name| {
                name.as_str()
                    .unwrap_or_else(|| panic!("{key} lists {name}, which is no string"))
                    .to_owned()
            })
            .collect()
    }

    fn may_return_reproducible(bzl: &Bzl) -> bool {
        !bzl.rules.is_empty()
            && bzl
                .metadata
                .iter()
                .any(|value| *value != Reproducible::False)
    }

    fn own_label<'label>(label: &'label str, repo: &str) -> Option<&'label str> {
        match label.strip_prefix('@') {
            None => Some(label),
            Some(apparent) => apparent
                .strip_prefix(repo)
                .filter(|rest| rest.starts_with("//")),
        }
    }

    fn archive_walk(repo: &str, rule: &str, files: &Files) -> (BTreeSet<String>, Vec<String>) {
        let mut foreign = BTreeSet::new();
        let mut missing = Vec::new();
        let mut seen = BTreeSet::from([rule.to_owned()]);
        let mut stack = vec![rule.to_owned()];
        while let Some(file) = stack.pop() {
            let Some(bzl) = files.get(&file) else {
                continue;
            };
            for label in &bzl.loads {
                let Some(local) = own_label(label, repo) else {
                    let _new = foreign.insert(label.clone());
                    continue;
                };
                match resolve_load(local, &file) {
                    Some(loaded) if files.contains_key(&loaded) => {
                        if seen.insert(loaded.clone()) {
                            stack.push(loaded);
                        }
                    }
                    _ => missing.push(format!(
                        "@{repo}//{rule}: {file} loads {label}, which is no Starlark file of @{repo}"
                    )),
                }
            }
        }
        (foreign, missing)
    }

    fn archive_closure_leaks(repos: &Repos, allowed: &[ForeignLoads]) -> (usize, Vec<String>) {
        let mut rules = 0_usize;
        let mut found = Vec::new();
        for (repo, files) in repos {
            for (rule, bzl) in files {
                if !may_return_reproducible(bzl) {
                    continue;
                }
                rules = rules.saturating_add(1);
                let (foreign, missing) = archive_walk(repo, rule, files);
                found.extend(missing);
                let expected: BTreeSet<String> = allowed
                    .iter()
                    .filter(|entry| entry.repo == repo && entry.rule == rule)
                    .flat_map(|entry| entry.labels.iter().map(|label| (*label).to_owned()))
                    .collect();
                found.extend(
                    foreign
                        .difference(&expected)
                        .map(|label| format!("@{repo}//{rule} loads {label}")),
                );
                found.extend(expected.difference(&foreign).map(|label| {
                    format!("@{repo}//{rule} no longer loads {label}; remove it from ARCHIVE_FOREIGN_LOADS")
                }));
            }
        }
        for entry in allowed {
            if !repos
                .get(entry.repo)
                .and_then(|files| files.get(entry.rule))
                .is_some_and(may_return_reproducible)
            {
                found.push(format!(
                    "@{}//{} in ARCHIVE_FOREIGN_LOADS defines no cached repository rule; remove it",
                    entry.repo, entry.rule
                ));
            }
        }
        (rules, found)
    }

    fn uncovered_archive_loads(
        rules_dx: &[(String, Vec<String>)],
        repos: &Repos,
        archives: &BTreeSet<String>,
    ) -> Vec<String> {
        let archive_loads = repos.iter().flat_map(|(repo, files)| {
            files
                .iter()
                .map(move |(file, bzl)| (format!("@{repo}//{file}"), bzl.loads.clone()))
        });
        let mut found = Vec::new();
        for (file, labels) in rules_dx.iter().cloned().chain(archive_loads) {
            for label in labels {
                let Some(repo) = label
                    .strip_prefix('@')
                    .and_then(|rest| rest.split_once("//"))
                    .map(|split| split.0)
                else {
                    continue;
                };
                if archives.contains(repo) && !repos.contains_key(repo) {
                    found.push(format!(
                        "{file} loads {label}; set starlark on the {repo} dx_pins.archive"
                    ));
                }
            }
        }
        found
    }

    fn json_labels(bzl: &Bzl, file: &str) -> Vec<String> {
        bzl.strings
            .iter()
            .filter(|quoted| {
                Path::new(quoted)
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
            })
            .filter_map(|label| resolve_load(label, file))
            .collect()
    }

    fn foreign_json_reads(files: &Files) -> Vec<String> {
        let mut found = Vec::new();
        for rule in cached_rule_files(files) {
            let own = family(rule);
            let mut reached = load_set(rule, files);
            let _new = reached.insert(rule.clone());
            for file in reached {
                let Some(bzl) = files.get(&file) else {
                    continue;
                };
                for json in json_labels(bzl, &file) {
                    if family(&json) != own {
                        found.push(format!("{rule} reads {json} through {file}"));
                    }
                }
            }
        }
        found
    }

    fn stale_pin_entries(files: &Files) -> Vec<String> {
        let loaded: BTreeSet<String> = files
            .get(PINS_DATA)
            .map(|bzl| {
                bzl.loads
                    .iter()
                    .filter_map(|label| resolve_load(label, PINS_DATA))
                    .collect()
            })
            .unwrap_or_default();
        files
            .keys()
            .filter(|file| {
                file.rsplit_once('/')
                    .is_some_and(|(dir, _)| dir == PIN_ENTRIES)
                    && !loaded.contains(*file)
            })
            .cloned()
            .collect()
    }

    fn returns_reproducible(bzl: &Bzl, function: &str, seen: &mut BTreeSet<String>) -> bool {
        if !seen.insert(function.to_owned()) {
            return false;
        }
        let Some(found) = bzl.functions.get(function) else {
            return false;
        };
        found.sets_reproducible
            || found
                .calls
                .iter()
                .any(|name| returns_reproducible(bzl, name, seen))
    }

    fn banned_executes(bzl: &Bzl) -> Vec<&'static str> {
        let mut found = Vec::new();
        let words = bzl.executed.iter().flat_map(|text| {
            text.split(|ch: char| !(ch.is_alphanumeric() || matches!(ch, '_' | '-' | '/' | '.')))
        });
        for word in words {
            let command = word.rsplit('/').next().unwrap_or_default();
            if let Some(banned) = BANNED_COMMANDS.iter().find(|name| **name == command)
                && !found.contains(banned)
            {
                found.push(*banned);
            }
        }
        found
    }

    fn cache_misses(files: &Files, allowed: &[(&str, &str, &str)]) -> Vec<String> {
        let mut found = Vec::new();
        for (file, bzl) in files {
            if bzl.rules.is_empty() {
                continue;
            }
            for (rule, implementation) in &bzl.rules {
                let listed = allowed
                    .iter()
                    .any(|entry| entry.0 == file && entry.1 == rule);
                if !listed && !returns_reproducible(bzl, implementation, &mut BTreeSet::new()) {
                    found.push(format!("{file} {rule} does not return reproducible = True"));
                }
            }
            for command in banned_executes(bzl) {
                found.push(format!("{file} executes {command}"));
            }
        }
        found
    }

    fn source_texts() -> (std::path::PathBuf, Files) {
        let root = dx_testing::rules_dx_source().unwrap();
        let files = bzl_files(&root)
            .into_iter()
            .map(|(path, text)| {
                let bzl = Bzl::parse(&path, &text);
                (path, bzl)
            })
            .collect();
        (root, files)
    }

    #[test]
    fn cached_repository_rules_load_no_aggregate() {
        let (root, files) = source_texts();
        assert!(
            files.values().any(|bzl| bzl.aggregate),
            "no .bzl file under {} has a docstring starting with {AGGREGATE_DOC}",
            root.display()
        );
        let (rules, found) = offenders(&files);
        assert!(
            rules > 0,
            "no .bzl file under {} defines a cached repository_rule",
            root.display()
        );
        assert!(
            found.is_empty(),
            "any tool's or language's change would re-key these cached repository rules; pass the one value the rule needs as an attribute from its module extension, or load the entry from //core/pins:<name>.bzl:\n{}",
            found.join("\n")
        );
    }

    #[test]
    fn cached_repository_rule_load_sets_match_the_allowlist() {
        let (_, files) = source_texts();
        let found = closure_drift(&files, CLOSURES);
        assert!(
            found.is_empty(),
            "a cached repository rule's key covers every .bzl file it loads, so each change below re-fetches the download whenever one of them changes; load less, or pass the value the rule needs as an attribute, then update CLOSURES to the exact set:\n{}",
            found.join("\n")
        );
    }

    #[test]
    fn no_core_file_in_a_cached_rules_key_lists_its_consumers() {
        let (_, files) = source_texts();
        let found = consumer_lists(&files);
        assert!(
            found.is_empty(),
            "a cached repository rule's key covers the visibility line of every .bzl file it loads, so adding a consumer to one of these files re-fetches every download that loads it; use visibility(\"//...\"):\n{}",
            found.join("\n")
        );
    }

    #[test]
    fn no_core_file_loads_a_language_file() {
        let (root, files) = source_texts();
        let languages = language_dirs(&root, &files);
        assert!(
            !languages.is_empty(),
            "no directory under {} has a lang.json",
            root.display()
        );
        let found = language_load_drift(&files, &languages, PENDING_LANGUAGE_LOADS);
        assert!(
            found.is_empty(),
            "every consumer of a core .bzl file also loads what it loads, so a repo with one language would load another; move the code to the language's directory or read it from lang.json, and never add to PENDING_LANGUAGE_LOADS:\n{}",
            found.join("\n")
        );
    }

    #[test]
    fn no_cached_repository_rule_reads_another_families_json() {
        let (_, files) = source_texts();
        let found = foreign_json_reads(&files);
        assert!(
            found.is_empty(),
            "a cached repository rule's key covers every file it reads, so reading another family's JSON re-fetches it on every edit there; move the entry into a core/<name>/pins.json loaded as //core/pins:dx_<name>.bzl:\n{}",
            found.join("\n")
        );
    }

    #[test]
    fn every_repository_rule_is_reproducible_or_allowlisted() {
        let (_, files) = source_texts();
        let found = cache_misses(&files, NOT_REPRODUCIBLE);
        assert!(
            found.is_empty(),
            "a repository rule that is not reproducible misses the repository contents cache, and ln, rm and cp are not reproducible; return rctx.repo_metadata(reproducible = True) from pinned inputs, or list the rule in NOT_REPRODUCIBLE with its reason:\n{}",
            found.join("\n")
        );
    }

    #[test]
    fn cached_repository_rules_of_pinned_archives_load_only_their_own_repository() {
        let repos = archive_texts();
        let archives = archive_names();
        let unknown: Vec<&String> = repos
            .keys()
            .filter(|repo| !archives.contains(*repo))
            .collect();
        assert!(
            unknown.is_empty(),
            "these repositories are no dx_pins.archive: {unknown:?}"
        );
        let unexplained: Vec<String> = ARCHIVE_FOREIGN_LOADS
            .iter()
            .filter(|entry| entry.reason.is_empty() || !entry.upstream.contains('/'))
            .map(|entry| format!("@{}//{}", entry.repo, entry.rule))
            .collect();
        assert!(
            unexplained.is_empty(),
            "every ARCHIVE_FOREIGN_LOADS entry needs a reason and the upstream repository whose rule loads it: {unexplained:?}"
        );
        let (rules, found) = archive_closure_leaks(&repos, ARCHIVE_FOREIGN_LOADS);
        assert!(
            rules > 0,
            "no pinned archive defines a cached repository rule"
        );
        assert!(
            found.is_empty(),
            "a cached repository rule's key covers every .bzl file it loads, so a load from another repository re-fetches its downloads whenever a loaded file of that repository changes; move the rule into a file of its own that loads only what it reads:\n{}",
            found.join("\n")
        );
    }

    #[test]
    fn every_pinned_archive_rules_dx_loads_lists_its_starlark_files() {
        let (_, files) = source_texts();
        let rules_dx: Vec<(String, Vec<String>)> = files
            .iter()
            .map(|(file, bzl)| (file.clone(), bzl.loads.clone()))
            .collect();
        let found = uncovered_archive_loads(&rules_dx, &archive_texts(), &archive_names());
        assert!(
            found.is_empty(),
            "only archives with starlark set have their cached repository rules checked:\n{}",
            found.join("\n")
        );
    }

    const fn allow(rule: &'static str, labels: &'static [&'static str]) -> ForeignLoads {
        ForeignLoads {
            repo: "own",
            rule,
            labels,
            reason: "test",
            upstream: "test",
        }
    }

    #[test]
    fn an_archive_rule_reaching_another_repository_through_a_load_is_found() {
        let files = texts(&[
            (
                "r/rule.bzl",
                "load(\":helper.bzl\", \"H\")\n\npinned = repository_rule(implementation = _impl)\n\ndef _impl(rctx):\n    return rctx.repo_metadata(reproducible = True)\n",
            ),
            ("r/helper.bzl", "load(\"@other//:x.bzl\", \"X\")\n"),
            (
                "r/clean.bzl",
                "load(\"//r:leaf.bzl\", \"L\")\nload(\"@own//r:leaf.bzl\", \"M\")\n\nclean = repository_rule(implementation = _impl)\n\ndef _impl(rctx):\n    return rctx.repo_metadata(reproducible = pinned(rctx))\n",
            ),
            ("r/leaf.bzl", ""),
            (
                "r/uncached.bzl",
                "load(\"@other//:x.bzl\", \"X\")\n\nhub = repository_rule(implementation = _impl)\n\ndef _impl(rctx):\n    return rctx.repo_metadata(reproducible = False)\n",
            ),
        ]);
        let repos = Repos::from([("own".to_owned(), files)]);
        assert_eq!(
            archive_closure_leaks(&repos, &[]),
            (2, vec!["@own//r/rule.bzl loads @other//:x.bzl".to_owned()])
        );
        assert_eq!(
            archive_closure_leaks(&repos, &[allow("r/rule.bzl", &["@other//:x.bzl"])]),
            (2, Vec::new())
        );
        assert_eq!(
            archive_closure_leaks(
                &repos,
                &[
                    allow("r/rule.bzl", &["@other//:x.bzl", "@other//:y.bzl"]),
                    allow("r/clean.bzl", &["@other//:x.bzl"]),
                    allow("r/gone.bzl", &["@other//:x.bzl"]),
                ]
            )
            .1,
            [
                "@own//r/clean.bzl no longer loads @other//:x.bzl; remove it from ARCHIVE_FOREIGN_LOADS",
                "@own//r/rule.bzl no longer loads @other//:y.bzl; remove it from ARCHIVE_FOREIGN_LOADS",
                "@own//r/gone.bzl in ARCHIVE_FOREIGN_LOADS defines no cached repository rule; remove it",
            ]
        );
        assert_eq!(
            archive_closure_leaks(&repos, &[allow("r/rule.bzl", &["@other//:y.bzl"])]).1,
            [
                "@own//r/rule.bzl loads @other//:x.bzl",
                "@own//r/rule.bzl no longer loads @other//:y.bzl; remove it from ARCHIVE_FOREIGN_LOADS",
            ]
        );
    }

    #[test]
    fn an_archive_rule_loading_a_file_outside_its_starlark_files_fails_even_when_listed() {
        let rule = "load(\"//other/pkg:gone.bzl\", \"G\")\nload(\"@other//:x.bzl\", \"X\")\n\nr = repository_rule(implementation = _impl)\n\ndef _impl(rctx):\n    return rctx.repo_metadata(reproducible = True)\n";
        let repos = Repos::from([("own".to_owned(), texts(&[("r/rule.bzl", rule)]))]);
        let missing = "@own//r/rule.bzl: r/rule.bzl loads //other/pkg:gone.bzl, which is no Starlark file of @own";
        assert_eq!(
            archive_closure_leaks(&repos, &[]).1,
            [missing, "@own//r/rule.bzl loads @other//:x.bzl"]
        );
        assert_eq!(
            archive_closure_leaks(&repos, &[allow("r/rule.bzl", &["@other//:x.bzl"])]).1,
            [missing]
        );
    }

    #[test]
    fn a_load_from_an_archive_not_marked_starlark_is_found() {
        let rules_dx = vec![(
            "lang/extensions.bzl".to_owned(),
            [
                "@covered//:defs.bzl",
                "@bare//lang:repos.bzl",
                "@not_pinned//:x.bzl",
                "//lang:own.bzl",
            ]
            .map(str::to_owned)
            .to_vec(),
        )];
        let repos = Repos::from([(
            "covered".to_owned(),
            texts(&[("defs.bzl", "load(\"@hidden//:y.bzl\", \"Y\")\n")]),
        )]);
        let archives: BTreeSet<String> = ["covered", "bare", "hidden"].map(str::to_owned).into();
        assert_eq!(
            uncovered_archive_loads(&rules_dx, &repos, &archives),
            [
                "lang/extensions.bzl loads @bare//lang:repos.bzl; set starlark on the bare dx_pins.archive",
                "@covered//defs.bzl loads @hidden//:y.bzl; set starlark on the hidden dx_pins.archive",
            ]
        );
    }

    #[test]
    fn every_pin_entry_file_is_a_pins_data_entry() {
        let (_, files) = source_texts();
        assert!(files.contains_key(PINS_DATA), "{PINS_DATA} is missing");
        let stale = stale_pin_entries(&files);
        assert!(
            stale.is_empty(),
            "these files are no dx_pins.data entry of {PINS_DATA}; delete them:\n{}",
            stale.join("\n")
        );
    }

    fn texts(files: &[(&str, &str)]) -> Files {
        files
            .iter()
            .map(|(file, text)| ((*file).to_owned(), Bzl::parse(file, text)))
            .collect()
    }

    fn loads(text: &str) -> Vec<String> {
        Bzl::parse("a.bzl", text).loads
    }

    #[test]
    fn an_aggregate_reached_through_a_load_chain_is_found() {
        let repos =
            format!("\"\"\"Repos.\"\"\"\n\nload(\":names.bzl\", \"NAMES\")\n\n{CACHED_RULE}");
        let uncached = "\"\"\"Uncached.\"\"\"\n\nload(\"//core/modules:langs.bzl\", \"LANGS\")\n\nother_repo = repository_rule(implementation = _impl)\n";
        let found = offenders(&texts(&[
            ("lang/private/repos.bzl", &repos),
            ("lang/private/uncached.bzl", uncached),
            (
                "lang/private/names.bzl",
                "\"\"\"Names.\"\"\"\n\nload(\n    \"@rules_dx//core/modules:langs.bzl\",\n    \"LANGS\",\n)\n",
            ),
            (
                "core/modules/langs.bzl",
                "\"\"\"Generated from every <lang>/lang.json by //core/modules:lang_projections.\"\"\"\n",
            ),
        ]));
        assert_eq!(
            found,
            (
                1,
                vec!["lang/private/repos.bzl loads core/modules/langs.bzl".to_owned()]
            )
        );
    }

    #[test]
    fn a_rule_that_loads_one_entry_or_one_source_passes() {
        let repos = format!(
            "\"\"\"Repos.\"\"\"\n\nload(\"//core/pins:dx_lang.bzl\", \"DATA\")\nload(\"//core/modules:platforms.bzl\", \"HOST_PLATFORMS\")\n\n{CACHED_RULE}"
        );
        let found = offenders(&texts(&[
            ("lang/private/repos.bzl", &repos),
            (
                "core/pins/dx_lang.bzl",
                "\"\"\"Generated by //core/modules:pins_data.\"\"\"\n",
            ),
            (
                "core/modules/platforms.bzl",
                "\"\"\"Generated from platforms/platforms.json by //core/modules:lang_projections.\"\"\"\n",
            ),
        ]));
        assert_eq!(found, (1, Vec::new()));
    }

    #[test]
    fn a_pin_entry_pins_data_no_longer_loads_is_stale() {
        let stale = stale_pin_entries(&texts(&[
            (
                PINS_DATA,
                "\"\"\"Generated from every dx_pins tag.\"\"\"\n\nload(\"//core/pins:dx_kept.bzl\", _dx_kept = \"DATA\")\n",
            ),
            ("core/pins/dx_kept.bzl", "DATA = {}\n"),
            ("core/pins/dx_gone.bzl", "DATA = {}\n"),
        ]));
        assert_eq!(stale, ["core/pins/dx_gone.bzl"]);
    }

    #[test]
    fn a_load_set_that_grows_or_shrinks_is_found() {
        let repos = format!(
            "\"\"\"Repos.\"\"\"\n\nload(\"//core:fetch.bzl\", \"fetch_pinned\")\nload(\"//core:toolchain.bzl\", \"pin_checks\")\nload(\":own.bzl\", \"Y\")\n\n{CACHED_RULE}"
        );
        let files = texts(&[
            ("lang/private/repos.bzl", &repos),
            (
                "lang/private/own.bzl",
                "\"\"\"Own.\"\"\"\nload(\"//core:deep.bzl\", \"D\")\n",
            ),
            ("core/fetch.bzl", "\"\"\"Stable.\"\"\"\n"),
            ("core/toolchain.bzl", "\"\"\"Churns.\"\"\"\n"),
            ("core/deep.bzl", "\"\"\"Deep.\"\"\"\n"),
        ]);
        let exact: &[&str] = &[
            "core/deep.bzl",
            "core/fetch.bzl",
            "core/toolchain.bzl",
            "lang/private/own.bzl",
        ];
        assert_eq!(
            closure_drift(&files, &[("lang/private/repos.bzl", exact)]),
            Vec::<String>::new()
        );
        let grown = closure_drift(
            &files,
            &[(
                "lang/private/repos.bzl",
                &["core/fetch.bzl", "core/deep.bzl", "lang/private/own.bzl"],
            )],
        );
        assert_eq!(
            grown,
            ["lang/private/repos.bzl now loads core/toolchain.bzl"]
        );
        let shrunk = closure_drift(
            &files,
            &[(
                "lang/private/repos.bzl",
                &[
                    "core/deep.bzl",
                    "core/fetch.bzl",
                    "core/gone.bzl",
                    "core/toolchain.bzl",
                    "lang/private/own.bzl",
                ],
            )],
        );
        assert_eq!(
            shrunk,
            ["lang/private/repos.bzl no longer loads core/gone.bzl; remove it from CLOSURES"]
        );
    }

    #[test]
    fn a_cached_rule_missing_from_or_wrongly_listed_in_the_allowlist_is_found() {
        let repos = format!("\"\"\"Repos.\"\"\"\n\n{CACHED_RULE}");
        let files = texts(&[
            ("lang/private/repos.bzl", &repos),
            ("lang/private/plain.bzl", "\"\"\"Plain.\"\"\"\n"),
        ]);
        let found = closure_drift(&files, &[("lang/private/plain.bzl", &[])]);
        assert_eq!(
            found,
            [
                "lang/private/repos.bzl is a cached repository rule missing from CLOSURES: {}",
                "lang/private/plain.bzl in CLOSURES is not a cached repository rule file; remove it"
            ]
        );
    }

    #[test]
    fn a_core_file_listing_its_consumers_is_found_only_in_a_cached_rules_key() {
        let rule = format!("load(\"//core:fetch.bzl\", \"fetch\")\n{CACHED_RULE}");
        let listed = "visibility([\"//core/...\", \"//lang/...\"])\n";
        assert_eq!(
            consumer_lists(&texts(&[
                ("lang/private/repos.bzl", rule.as_str()),
                ("core/fetch.bzl", listed),
                ("core/unrelated.bzl", listed),
            ])),
            ["core/fetch.bzl"]
        );
        assert_eq!(
            consumer_lists(&texts(&[
                ("lang/private/repos.bzl", rule.as_str()),
                ("core/fetch.bzl", "visibility(\"//...\")\n"),
            ])),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_core_file_loading_a_language_file_is_found_outside_tests() {
        let loads = "load(\"@rules_dx//lang/private:providers.bzl\", \"P\")\nload(\"//tools:shared.bzl\", \"S\")\nload(\":own.bzl\", \"O\")\n";
        let files = texts(&[
            ("core/family.bzl", loads),
            ("core/family_tests.bzl", loads),
            ("core/tests/family.bzl", loads),
            ("lang/private/quality.bzl", loads),
        ]);
        let languages = BTreeSet::from(["lang".to_owned()]);
        let kept = ("core/family.bzl", "lang/private/providers.bzl");
        assert_eq!(
            language_load_drift(&files, &languages, &[]),
            ["core/family.bzl loads lang/private/providers.bzl"]
        );
        assert_eq!(
            language_load_drift(&files, &languages, &[kept]),
            Vec::<String>::new()
        );
        assert_eq!(
            language_load_drift(
                &files,
                &languages,
                &[kept, ("core/family.bzl", "lang/defs.bzl")]
            ),
            [
                "core/family.bzl no longer loads lang/defs.bzl; remove it from PENDING_LANGUAGE_LOADS"
            ]
        );
    }

    #[test]
    fn a_rule_reading_another_families_json_through_a_load_is_found() {
        let repos = format!(
            "\"\"\"Repos.\"\"\"\n\nload(\"//core:shared.bzl\", \"S\")\nload(\":own.bzl\", \"O\")\n\n{CACHED_RULE}"
        );
        let found = foreign_json_reads(&texts(&[
            ("lang/private/repos.bzl", &repos),
            (
                "lang/private/own.bzl",
                "\"\"\"Own.\"\"\"\nX = Label(\"//lang:pins.json\")\n",
            ),
            (
                "core/shared.bzl",
                "\"\"\"Shared.\"\"\"\nY = Label(\"//other:pins.json\")\n",
            ),
        ]));
        assert_eq!(
            found,
            ["lang/private/repos.bzl reads other/pins.json through core/shared.bzl"]
        );
    }

    #[test]
    fn a_repository_rule_without_repo_metadata_is_found() {
        let plain = "\"\"\"Plain.\"\"\"\n\nplain_repo = repository_rule(\n    implementation = _plain,\n)\n\ndef _plain(rctx):\n    rctx.file(\"BUILD.bazel\", \"\")\n";
        let files = texts(&[
            (
                "lang/private/repos.bzl",
                &format!("\"\"\"Repos.\"\"\"\n\n{CACHED_RULE}"),
            ),
            ("lang/private/plain.bzl", plain),
        ]);
        assert_eq!(
            cache_misses(&files, &[]),
            ["lang/private/plain.bzl plain_repo does not return reproducible = True"]
        );
        assert_eq!(
            cache_misses(
                &files,
                &[("lang/private/plain.bzl", "plain_repo", "reason")]
            ),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_rule_returning_reproducible_through_a_helper_passes_and_false_does_not() {
        let helper = "\"\"\"Repos.\"\"\"\n\nr = repository_rule(implementation = _impl)\n\ndef _impl(rctx):\n    return _done(rctx)\n\ndef _done(rctx):\n    return rctx.repo_metadata(reproducible = True)\n";
        assert_eq!(
            cache_misses(&texts(&[("a.bzl", helper)]), &[]),
            Vec::<String>::new()
        );
        let off = helper.replace("True", "False");
        assert_eq!(
            cache_misses(&texts(&[("a.bzl", &off)]), &[]),
            ["a.bzl r does not return reproducible = True"]
        );
    }

    #[test]
    fn a_template_at_column_zero_does_not_end_the_implementation() {
        let template = "\"\"\"Repos.\"\"\"\n\nr = repository_rule(implementation = _impl)\n\ndef _impl(rctx):\n    rctx.file(\"BUILD.bazel\", \"\"\"load(\":a.bzl\", \"a\")\n\na(\n    name = \"a\",\n)\n\"\"\")\n    return rctx.repo_metadata(reproducible = True)\n";
        assert_eq!(
            cache_misses(&texts(&[("a.bzl", template)]), &[]),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_repository_rule_executing_ln_rm_or_cp_is_found() {
        let repos = format!(
            "\"\"\"Repos.\"\"\"\n\n{CACHED_RULE}\ndef _link(rctx):\n    rctx.execute([\"/bin/ln\", \"-s\", \"a\", \"b\"])\n    rctx.execute([\"sh\", \"-c\", \"rm -rf x && cp a b\"])\n    rctx.execute([\"tar\", \"xf\", \"a.tar\"])\n"
        );
        assert_eq!(
            cache_misses(&texts(&[("lang/private/repos.bzl", &repos)]), &[]),
            [
                "lang/private/repos.bzl executes ln",
                "lang/private/repos.bzl executes rm",
                "lang/private/repos.bzl executes cp"
            ]
        );
    }

    #[test]
    fn a_triple_quote_inside_a_string_does_not_hide_the_next_load() {
        let text = "\"\"\"Repos.\"\"\"\n\nX = '\"\"\"'\n\nload(\":a.bzl\", \"A\")\n";
        assert_eq!(loads(text), [":a.bzl"]);
    }

    #[test]
    fn a_triple_quote_inside_a_comment_does_not_hide_the_next_load() {
        let text = "\"\"\"Repos.\"\"\"\n\n# a \"\"\" comment\n\nload(\":a.bzl\", \"A\")\n";
        assert_eq!(loads(text), [":a.bzl"]);
    }

    #[test]
    fn a_load_inside_a_docstring_or_template_is_not_a_load() {
        let text = "\"\"\"Repos.\"\"\"\n\nload(\":a.bzl\", \"A\")\n\nBUILD = \"\"\"\nload(\"//core:b.bzl\", \"B\")\n\"\"\"\n\nload(\n    \":c.bzl\",\n    \"C\",\n)\n";
        assert_eq!(loads(text), [":a.bzl", ":c.bzl"]);
    }
}
