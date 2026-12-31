use super::{MODULE, expand, lock_stanza, paths, plan, unlocked};
use crate::lock_hubs::unlocked::unsupported_mix_lock;
use crate::lock_hubs::{MODULE_FILE, Unlocked, lock_of, manifest_of, state_of, unlocked_manifests};
use crate::source_tree::SourceTree;
use crate::{AdoptError, UnlockedManifest};
use dx_test_scratch::{tempdir, write};
use std::fs;

#[test]
fn a_maven_manifest_without_its_lock_is_unlocked() {
    assert_eq!(
        unlocked(&[(expand("<maven:manifest>"), "")]),
        [expand("<maven:manifest>")]
    );
    assert_eq!(
        unlocked(&[
            (expand("<maven:manifest>"), ""),
            (expand("<maven:lock>"), "")
        ]),
        Vec::<&str>::new()
    );
}

#[test]
fn a_missing_or_empty_cargo_lock_is_unlocked() {
    assert_eq!(
        unlocked(&[(expand("<cargo:manifest>"), "")]),
        [expand("<cargo:manifest>")]
    );
    assert_eq!(
        unlocked(&[
            (expand("<cargo:manifest>"), ""),
            (expand("<cargo:lock>"), "")
        ]),
        [expand("<cargo:manifest>")]
    );
    assert_eq!(
        unlocked(&[
            (expand("<cargo:manifest>"), ""),
            (expand("<cargo:lock>"), "version = 4\n")
        ]),
        Vec::<&str>::new()
    );
    assert_eq!(
        unlocked(&[(expand("<cargo:lock>"), "")]),
        Vec::<&str>::new()
    );
}

#[test]
fn a_mix_project_is_unlocked_with_a_mix_lock_or_a_package() {
    let manifest = expand("<hex:manifest>");
    let state = state_of("hex").expect("hub");
    let listed = |deps: &str| {
        format!(
            "defmodule Own.MixProject do\n  use Mix.Project\n\n  def project do\n    [app: :own, deps: [{deps}]]\n  end\nend\n"
        )
    };
    assert_eq!(unlocked(&[(manifest, ""), (state, "%{}\n")]), [manifest]);
    assert_eq!(
        unlocked(&[(manifest, &listed("{:jason, \"~> 1.4\"}"))]),
        [manifest]
    );
    let bare = listed("");
    for files in [
        vec![(manifest, bare.as_str())],
        vec![(state, "%{}\n")],
        vec![(manifest, ""), (state, "%{}\n"), (expand("<hex:lock>"), "")],
    ] {
        assert_eq!(unlocked(&files), Vec::<&str>::new(), "{files:?}");
    }
}

#[test]
fn a_mix_project_beside_a_declared_hex_lock_is_not_unlocked() {
    let root = [
        (expand("<hex:manifest>"), ""),
        (state_of("hex").expect("hub"), "%{}\n"),
    ];
    let stanza = lock_stanza("hex", "hex", "apps/api");
    let direct = format!("{MODULE}{stanza}");
    let including = format!("{MODULE}include(\"//:hex.MODULE.bazel\")\n");
    for module in [
        vec![(MODULE_FILE, direct.as_str())],
        vec![
            (MODULE_FILE, including.as_str()),
            ("hex.MODULE.bazel", stanza.as_str()),
        ],
    ] {
        let files = [module, root.to_vec()].concat();
        assert_eq!(unlocked(&files), Vec::<&str>::new(), "{files:?}");
    }
    assert_eq!(
        unlocked(&[&[(MODULE_FILE, MODULE)], root.as_slice()].concat()),
        [expand("<hex:manifest>")]
    );
}

#[test]
fn a_mix_lock_dx_cannot_turn_into_a_lock_gets_a_note() {
    let manifest = expand("<hex:manifest>");
    let state = state_of("hex").expect("hub");
    let lock = expand("<hex:lock>");
    for (text, reason) in [
        (
            "%{\"own\": {:git, \"https://git.example/own.git\", \"abc\", []}}\n",
            "entry own is not from https://github.com/, and dx locks git packages only from there",
        ),
        (
            "%{\"own\": {:hex, :own, \"1.0.0\", \"\", [:mix], [], \"acme\", \"\"}}\n",
            "entry own is not from the hexpm repository",
        ),
    ] {
        let files = [(manifest, ""), (state, text)];
        assert_eq!(unlocked(&files), Vec::<&str>::new(), "{text}");
        let hubs = plan(&files);
        assert!(hubs.edit.is_none(), "{text}");
        assert_eq!(
            hubs.notes,
            [format!("{lock} not created: {state}: {reason}")]
        );
    }
    let broken = [(manifest, ""), (state, "%{")];
    assert_eq!(unlocked(&broken), [manifest]);
    assert_eq!(plan(&broken).notes, Vec::<String>::new());
}

#[test]
fn a_pubspec_without_its_lock_is_unlocked() {
    let manifest = "name: app\ndependencies:\n  path: ^1.9.0\n";
    assert_eq!(
        unlocked(&[(expand("<pub:manifest>"), manifest)]),
        [expand("<pub:manifest>")]
    );
    assert_eq!(
        unlocked(&[(
            expand("<pub:manifest>"),
            "name: app\ndev_dependencies:\n  test: ^1.25.0\n"
        )]),
        [expand("<pub:manifest>")]
    );
    assert_eq!(
        unlocked(&[
            (expand("<pub:manifest>"), manifest),
            (expand("<pub:lock>"), "")
        ]),
        Vec::<&str>::new()
    );
}

#[test]
fn a_rockspec_without_its_lock_is_unlocked() {
    let needs = "package = \"app\"\nversion = \"1.0-1\"\ndependencies = { \"lpeg >= 1.0\" }\n";
    let bare = "package = \"app\"\nversion = \"1.0-1\"\n";
    let glob = manifest_of("luarocks").expect("hub");
    for (files, wanted) in [
        (vec![("app-1.0-1.rockspec", needs)], vec![glob]),
        (
            vec![("a-1.0-1.rockspec", bare), ("b-1.0-1.rockspec", needs)],
            vec![glob],
        ),
        (vec![("a-1.0-1.rockspec", bare)], vec![]),
        (
            vec![
                ("app-1.0-1.rockspec", needs),
                (expand("<luarocks:lock>"), ""),
            ],
            vec![],
        ),
        (vec![(".rockspec", needs)], vec![]),
    ] {
        assert_eq!(unlocked(&files), wanted, "{files:?}");
    }
}

#[test]
fn a_cpanfile_that_requires_a_module_is_unlocked_without_a_snapshot() {
    let manifest = manifest_of("cpan").expect("hub");
    assert_eq!(
        unlocked(&[(manifest, "requires 'Mojolicious', '9.0';\n")]),
        [manifest]
    );
}

#[test]
fn an_unparsable_pubspec_is_unlocked_so_the_resolver_reports_it() {
    assert_eq!(
        unlocked(&[(expand("<pub:manifest>"), "dependencies: [\n")]),
        [expand("<pub:manifest>")]
    );
}

#[test]
fn a_manifest_that_declares_nothing_is_unlocked_beside_its_state_file() {
    for ecosystem in ["cpan", "opam"] {
        let manifest = manifest_of(ecosystem).expect("hub").replace('*', "app");
        let state = state_of(ecosystem).expect("hub").replace('*', "app");
        let wanted = manifest_of(ecosystem).expect("hub");
        assert_eq!(
            unlocked(&[(manifest.as_str(), "")]),
            Vec::<&str>::new(),
            "{ecosystem}"
        );
        assert_eq!(
            unlocked(&[(manifest.as_str(), ""), (state.as_str(), "")]),
            [wanted],
            "{ecosystem}"
        );
    }
}

#[test]
fn a_cabal_project_is_unlocked_until_a_module_file_binds_the_extension() {
    let manifest = manifest_of("cabal").expect("hub");
    let nested = format!("{MODULE}{}", lock_stanza("cabal", "hackage", "nested"));
    for (files, wanted) in [
        (vec![(manifest, "packages: .\n")], vec![manifest]),
        (
            vec![
                (manifest, "packages: .\n"),
                (lock_of("cabal").expect("hub"), ""),
            ],
            vec![],
        ),
        (
            vec![(manifest, "packages: .\n"), (MODULE_FILE, nested.as_str())],
            vec![],
        ),
    ] {
        assert_eq!(unlocked(&files), wanted, "{files:?}");
    }
}

#[test]
fn a_manifest_of_a_resolver_language_is_unlocked_while_it_declares_a_package() {
    for (ecosystem, packages, none) in [
        (
            "ansible",
            "collections:\n  - name: community.general\n    version: 10.0.0\n",
            "roles:\n  - name: geerlingguy.docker\n",
        ),
        (
            "composer",
            "{\"require\": {\"monolog/monolog\": \"^3.0\"}}",
            "{\"require\": {\"php\": \">=8.2\"}}",
        ),
        (
            "dub",
            "{\"name\": \"app\", \"dependencies\": {\"mir-core\": \"~>1.7.0\"}}",
            "{\"name\": \"app\"}",
        ),
        (
            "nuget",
            "<Project>\n  <ItemGroup>\n    <PackageVersion Include=\"Serilog\" Version=\"4.0.0\" />\n  </ItemGroup>\n</Project>\n",
            "<Project>\n</Project>\n",
        ),
        (
            "ruby",
            "source \"https://rubygems.org\"\ngem \"rake\", \"13.2.1\"\n",
            "source \"https://rubygems.org\"\n",
        ),
        (
            "fpm",
            "name = \"app\"\n[dependencies]\nstdlib = \"*\"\n",
            "name = \"app\"\n",
        ),
        (
            "opam",
            "depends: [ \"ocaml\" \"fmt\" ]\n",
            "depends: [ \"ocaml\" \"dune\" {>= \"3.0\"} ]\n",
        ),
        ("powershell", "@{\n  Pester = '5.7.1'\n}\n", "@{\n}\n"),
        (
            "zig",
            ".{ .name = .app, .dependencies = .{ .clap = .{ .url = \"https://example.com/clap.tar.gz\", .hash = \"clap-1\" } } }\n",
            ".{ .name = .app, .dependencies = .{} }\n",
        ),
    ] {
        let pattern = manifest_of(ecosystem).expect("hub");
        let named = |name: &str| pattern.replace('*', name);
        let (manifest, other) = (&named("app"), &named("a"));
        let lock = lock_of(ecosystem).expect("hub");
        let nested = format!("{MODULE}{}", lock_stanza(ecosystem, ecosystem, "nested"));
        for (files, wanted) in [
            (vec![(manifest.as_str(), packages)], vec![pattern]),
            (vec![(other, none), (manifest, packages)], vec![pattern]),
            (vec![(manifest, none)], vec![]),
            (vec![(manifest, packages), (lock, "")], vec![]),
            (
                vec![(manifest, packages), (MODULE_FILE, nested.as_str())],
                vec![],
            ),
        ] {
            assert_eq!(unlocked(&files), wanted, "{ecosystem}: {files:?}");
        }
    }
    for ecosystem in ["fpm", "zig"] {
        let manifest = manifest_of(ecosystem).expect("hub");
        assert_eq!(unlocked(&[(manifest, "{ [ (")]), [manifest], "{ecosystem}");
    }
}

#[test]
fn a_terraform_project_is_unlocked_while_a_file_of_it_requires_a_provider() {
    let glob = manifest_of("terraform").expect("hub");
    let bare = "terraform {\n  required_version = \">= 1.0\"\n}\n";
    let needs = "terraform {\n  required_providers {\n    null = \"~> 3.0\"\n  }\n}\n";
    let json = "{\"terraform\": {\"required_providers\": {\"null\": \"~> 3.0\"}}}";
    let nested = format!(
        "{MODULE}{}",
        lock_stanza("terraform", "terraform", "nested")
    );
    for (files, wanted) in [
        (vec![("main.tf", bare)], vec![]),
        (vec![("main.tf", needs)], vec![glob]),
        (vec![("main.tf", bare), ("versions.tf", needs)], vec![glob]),
        (
            vec![("main.tf", bare), ("versions.tf.json", json)],
            vec![glob],
        ),
        (
            vec![("main.tf", bare), ("versions.tf.json", "{")],
            vec![glob],
        ),
        (
            vec![("main.tf", needs), (lock_of("terraform").expect("hub"), "")],
            vec![],
        ),
        (
            vec![("main.tf", needs), (MODULE_FILE, nested.as_str())],
            vec![],
        ),
    ] {
        assert_eq!(unlocked(&files), wanted, "{files:?}");
    }
}

#[test]
fn only_packages_that_pnpm_can_lock_are_unlocked() {
    assert_eq!(
        unlocked(&[(expand("<npm:manifest>"), NEEDS)]),
        [expand("<npm:manifest>")]
    );
    let members = "{\"workspaces\": [\"a\"], \"dependencies\": {\"a\": \"1\"}}";
    assert_eq!(
        unlocked(&[(expand("<npm:manifest>"), members)]),
        Vec::<String>::new()
    );
    let pnpm = "{\"packageManager\": \"pnpm@9.1.0\", \"dependencies\": {\"left-pad\": \"1.3.0\"}}";
    assert_eq!(
        unlocked(&[(expand("<npm:manifest>"), pnpm)]),
        [expand("<npm:manifest>")]
    );
    assert_eq!(
        unlocked(&[
            (expand("<npm:manifest>"), "{}"),
            ("pnpm-workspace.yaml", "")
        ]),
        [expand("<npm:manifest>")]
    );
    assert_eq!(
        unlocked(&[(expand("<npm:manifest>"), "{}")]),
        Vec::<&str>::new()
    );
    assert_eq!(
        unlocked(&[(
            expand("<npm:manifest>"),
            "{\"packageManager\": \"pnpm@9.1.0\"}"
        )]),
        Vec::<&str>::new()
    );
    assert_eq!(
        unlocked(&[(expand("<npm:manifest>"), "{\"packageManager\": \"yarn@4\"}")]),
        Vec::<&str>::new()
    );
    for lock in [expand("<npm:lock>"), "bun.lock", "yarn.lock"] {
        assert!(
            unlocked(&[(expand("<npm:manifest>"), pnpm), (lock, "")]).is_empty(),
            "{lock}"
        );
    }
}

#[test]
fn only_uv_pyprojects_without_a_lock_are_unlocked() {
    let project = "[project]\nname = \"app\"\n";
    assert_eq!(
        unlocked(&[(expand("<uv:manifest>"), project)]),
        [expand("<uv:manifest>")]
    );
    assert_eq!(
        unlocked(&[
            (expand("<uv:manifest>"), project),
            (expand("<uv:lock>"), "")
        ]),
        Vec::<&str>::new()
    );
    assert_eq!(
        unlocked(&[(expand("<uv:manifest>"), "[tool.ruff]\n")]),
        Vec::<&str>::new()
    );
    for tool in ["[tool.poetry]\n", "[tool.pdm]\n"] {
        let text = format!("{project}{tool}");
        assert!(
            unlocked(&[(expand("<uv:manifest>"), &text)]).is_empty(),
            "{tool}"
        );
    }
}

type ManifestCase<'input> = (
    &'input str,
    Vec<u8>,
    Option<&'input str>,
    Option<Vec<&'input str>>,
);

#[test]
fn a_manifest_it_cannot_read_or_parse_is_an_error_only_while_it_decides() {
    let npm = expand("<npm:manifest>");
    let uv = expand("<uv:manifest>");
    let pnpm = |text: &str| {
        format!("{text}{{\"packageManager\": \"pnpm@9\", \"dependencies\": {{\"a\": \"1\"}}}}")
    };
    let latin1 = b"[project]\nname = \"caf\xe9\"\n".to_vec();
    let lossy = b"{\"packageManager\": \"pnpm@9\", \"author\": \"caf\xe9\", \"dependencies\": {\"a\": \"1\"}}";
    let cases: [ManifestCase<'_>; 9] = [
        (npm, pnpm("<<<<<<< ours\n").into_bytes(), None, None),
        (
            npm,
            pnpm("<<<<<<< ours\n").into_bytes(),
            Some(expand("<npm:lock>")),
            Some(vec![]),
        ),
        (npm, pnpm("\u{feff}").into_bytes(), None, Some(vec![npm])),
        (npm, lossy.to_vec(), None, Some(vec![npm])),
        (npm, b"{\"name\": ".to_vec(), None, Some(vec![])),
        (uv, b"[project\n".to_vec(), None, None),
        (uv, latin1.clone(), None, None),
        (
            uv,
            b"[project\n".to_vec(),
            Some(expand("<uv:lock>")),
            Some(vec![]),
        ),
        (uv, latin1, Some(expand("<uv:lock>")), Some(vec![])),
    ];
    for (manifest, bytes, lock, want) in cases {
        let dir = tempdir("unlocked_unreadable");
        let shown = format!("{manifest} {} {lock:?}", String::from_utf8_lossy(&bytes));
        fs::write(dir.path().join(manifest), bytes).expect("manifest");
        if let Some(rel) = lock {
            fs::write(dir.path().join(rel), "").expect("lock");
        }
        match (unlocked_manifests(&SourceTree::changing(dir.path())), want) {
            (Ok(found), Some(wanted)) => assert_eq!(paths(&found), wanted, "{shown}"),
            (Err(AdoptError::ParseFile { path, .. }), None) => {
                assert_eq!(path, manifest, "{shown}");
            }
            (other, _) => panic!("{shown}: {other:?}"),
        }
    }
}

#[cfg(unix)]
#[test]
fn a_manifest_link_it_cannot_follow_still_needs_a_lock() {
    for ecosystem in ["composer", "pub"] {
        let dir = tempdir("unlocked_loop");
        let manifest = manifest_of(ecosystem).expect("hub");
        let looped = dir.path().join(manifest);
        std::os::unix::fs::symlink(&looped, &looped).expect("symlink loop");
        assert_eq!(
            paths(&unlocked_manifests(&SourceTree::changing(dir.path())).expect("unlocked")),
            [manifest]
        );
        let lock = dir.path().join(lock_of(ecosystem).expect("hub"));
        std::os::unix::fs::symlink(&lock, &lock).expect("symlink loop");
        let found =
            paths(&unlocked_manifests(&SourceTree::changing(dir.path())).expect("unlocked"));
        assert!(found.is_empty(), "{ecosystem}: {found:?}");
    }
}

const PROJECT: &str = "[project]\nname = \"app\"\n";
const PNPM: &str =
    "{\"packageManager\": \"pnpm@9.1.0\", \"dependencies\": {\"left-pad\": \"1.3.0\"}}";

#[test]
fn a_manifest_in_a_folder_is_unlocked_by_the_rules_of_the_root() {
    let poetry = format!("{PROJECT}[tool.poetry]\n");
    assert_eq!(
        unlocked(&[
            (MODULE_FILE, MODULE),
            (expand("one/<uv:manifest>"), PROJECT),
            (expand("examples/two/<uv:manifest>"), PROJECT),
            (expand("locked/<uv:manifest>"), PROJECT),
            (expand("locked/<uv:lock>"), ""),
            (expand("poetry/<uv:manifest>"), &poetry),
            (expand("lint/<uv:manifest>"), "[tool.ruff]\n"),
            (expand("web/<npm:manifest>"), PNPM),
            (expand("cargo/<cargo:manifest>"), ""),
        ]),
        [
            expand("examples/two/<uv:manifest>"),
            expand("one/<uv:manifest>"),
            expand("web/<npm:manifest>"),
        ]
    );
}

const CRATE: &str = "[package]\nname = \"one\"\nversion = \"0.1.0\"\n";

#[test]
fn a_cargo_manifest_in_a_folder_is_unlocked_when_its_own_workspace_needs_a_lock() {
    let uses_crate = format!("{CRATE}[dependencies]\nserde = \"1\"\n");
    let uses_path = format!("{CRATE}[dependencies]\nserde = {{ path = \"../serde\" }}\n");
    assert_eq!(
        unlocked(&[
            (MODULE_FILE, MODULE),
            (expand("alone/<cargo:manifest>"), &uses_crate),
            (expand("locked/<cargo:manifest>"), &uses_crate),
            (expand("locked/<cargo:lock>"), "version = 4\n"),
            (expand("paths/<cargo:manifest>"), &uses_path),
            (expand("plain/<cargo:manifest>"), CRATE),
            (expand("vendor/<cargo:manifest>"), &uses_crate),
            ("vendor/.cargo-checksum.json", "{}"),
            (
                expand("ws/<cargo:manifest>"),
                "[workspace]\nmembers = [\"a\"]\nexclude = [\"b\"]\n"
            ),
            (expand("ws/a/<cargo:manifest>"), &uses_crate),
            (expand("ws/b/<cargo:manifest>"), &uses_crate),
        ]),
        [
            expand("alone/<cargo:manifest>"),
            expand("ws/<cargo:manifest>"),
            expand("ws/b/<cargo:manifest>"),
        ]
    );
}

#[test]
fn a_pubspec_in_a_folder_is_unlocked_unless_a_workspace_or_a_lock_set_locks_it() {
    let uses = "name: app\ndependencies:\n  path: any\n";
    let member = "name: app\nresolution: workspace\ndependencies:\n  path: any\n";
    let flutter = "name: app\ndependencies:\n  flutter:\n    sdk: flutter\n";
    let hub = dx_families::hub("pub").expect("pub hub");
    let module = format!(
        "{MODULE}{e} = use_extension(\"{x}\", \"{e}\")\n{e}.{tag}(name = \"set\", lock = \"//set:{lock}\")\n",
        e = hub.extension_name(),
        x = hub.extension,
        tag = hub.tag.as_deref().expect("tag"),
        lock = hub.lock.as_deref().expect("lock"),
    );
    assert_eq!(
        unlocked(&[
            (MODULE_FILE, &module),
            (expand("uses/<pub:manifest>"), uses),
            (expand("flutter/<pub:manifest>"), flutter),
            (expand("plain/<pub:manifest>"), "name: app\n"),
            (expand("member/<pub:manifest>"), member),
            (expand("locked/<pub:manifest>"), uses),
            (expand("locked/<pub:lock>"), ""),
            (expand("set/<pub:manifest>"), uses),
        ]),
        [
            expand("flutter/<pub:manifest>"),
            expand("uses/<pub:manifest>"),
        ]
    );
}

#[test]
fn a_folder_the_generator_does_not_visit_gets_no_first_lock() {
    let found = unlocked(&[
        (MODULE_FILE, MODULE),
        ("BUILD.bazel", "# gazelle:exclude vendored\n"),
        (expand("vendored/<uv:manifest>"), PROJECT),
        (expand("a/testdata/<uv:manifest>"), PROJECT),
        (expand("node_modules/x/<npm:manifest>"), PNPM),
        ("sub/MODULE.bazel", ""),
        (expand("sub/<uv:manifest>"), PROJECT),
    ]);
    assert_eq!(found, Vec::<String>::new());
}

#[test]
fn a_member_of_a_workspace_above_it_gets_no_first_lock() {
    let workspace = format!("{PROJECT}[tool.uv.workspace]\nmembers = [\"libs/*\"]\n");
    let found = unlocked(&[
        (MODULE_FILE, MODULE),
        (expand("py/<uv:manifest>"), &workspace),
        (expand("py/<uv:lock>"), ""),
        (expand("py/libs/one/<uv:manifest>"), PROJECT),
        ("js/pnpm-workspace.yaml", "packages:\n  - apps/*\n"),
        (expand("js/<npm:manifest>"), PNPM),
        (expand("js/<npm:lock>"), ""),
        (expand("js/apps/web/<npm:manifest>"), PNPM),
        ("own/pnpm-workspace.yaml", "packages:\n  - .\n"),
        (expand("own/<npm:manifest>"), PNPM),
        (expand("own/<npm:lock>"), ""),
        (expand("own/web/<npm:manifest>"), PNPM),
    ]);
    assert_eq!(found, [expand("own/web/<npm:manifest>")]);
}

#[test]
fn a_manifest_it_cannot_parse_in_a_folder_is_noted_and_stops_no_other() {
    let dir = tempdir("unlocked_folder_unreadable");
    for (rel, text) in [
        (MODULE_FILE, MODULE),
        (expand("bad/<uv:manifest>"), "[project\n"),
        (expand("good/<uv:manifest>"), PROJECT),
    ] {
        write(dir.path(), rel, text).expect("write");
    }
    let found = unlocked_manifests(&SourceTree::changing(dir.path())).expect("unlocked");
    let [manifest] = found.manifests.as_slice() else {
        panic!("one manifest: {found:?}");
    };
    assert_eq!(manifest.path(), expand("good/<uv:manifest>"));
    let [note] = found.notes.as_slice() else {
        panic!("one note: {found:?}");
    };
    assert!(note.contains(expand("bad/<uv:manifest>")), "{note}");
    assert!(
        note.ends_with(expand("bad/<uv:lock> not created")),
        "{note}"
    );
}

const NEEDS: &str = "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}";
const YARN: &str =
    "{\"packageManager\": \"yarn@4.9.2\", \"dependencies\": {\"left-pad\": \"1.3.0\"}}";

#[test]
fn a_package_json_that_gets_no_lock_is_noted_with_the_step_that_makes_one() {
    const MEMBERS: &str = "{\"workspaces\": [\"libs/*\"], \"dependencies\": {\"a\": \"1\"}}";
    const IMPORT: &str = "Run `dx init --apply`";
    const MANAGER: &str = "names another package manager";
    type Pairs = &'static [(&'static str, &'static str)];
    let cases: [(Pairs, Pairs); 9] = [
        (
            &[("package.json", NEEDS), ("package-lock.json", "{}")],
            &[("package-lock.json: ", IMPORT)],
        ),
        (
            &[
                ("a/package.json", NEEDS),
                ("a/yarn.lock", ""),
                ("b/package.json", PNPM),
                ("b/bun.lock", ""),
            ],
            &[("a/yarn.lock, b/bun.lock: ", IMPORT)],
        ),
        (
            &[
                ("package.json", PNPM),
                ("pnpm-lock.yaml", ""),
                ("a/package.json", NEEDS),
                ("a/yarn.lock", ""),
            ],
            &[("a/yarn.lock: ", "Run `pnpm import`")],
        ),
        (
            &[("package.json", MEMBERS), ("libs/a/package.json", NEEDS)],
            &[("package.json: ", IMPORT)],
        ),
        (
            &[
                ("package.json", MEMBERS),
                ("yarn.lock", ""),
                ("libs/a/package.json", NEEDS),
            ],
            &[("yarn.lock: ", IMPORT)],
        ),
        (
            &[("package.json", YARN), ("web/package.json", YARN)],
            &[("package.json, web/package.json: ", MANAGER)],
        ),
        (
            &[
                ("package.json", PNPM),
                ("pnpm-lock.yaml", ""),
                ("pnpm-workspace.yaml", "packages:\n  - apps/*\n"),
                ("apps/web/package.json", NEEDS),
                ("tools/package.json", PNPM),
            ],
            &[("tools/package.json: ", "Add it to `packages`")],
        ),
        (
            &[("package.json", "{\"name\": \"bare\"}"), ("yarn.lock", "")],
            &[],
        ),
        (
            &[("package.json", "{\"name\": ")],
            &[("read package.json: ", "pnpm-lock.yaml not created")],
        ),
    ];
    for (files, wanted) in cases {
        let dir = tempdir("unread_npm");
        write(dir.path(), MODULE_FILE, MODULE).expect("module");
        for (rel, text) in files {
            write(dir.path(), rel, text).expect("write");
        }
        let Unlocked { manifests, notes } =
            unlocked_manifests(&SourceTree::changing(dir.path())).expect("unlocked");
        assert_eq!(manifests.len(), 0, "{files:?}");
        assert_eq!(notes.len(), wanted.len(), "{files:?}: {notes:?}");
        for (note, (paths, step)) in notes.iter().zip(wanted) {
            assert!(note.starts_with(paths) && note.contains(step), "{note}");
        }
    }
}

#[test]
fn a_package_under_another_package_managers_root_gets_no_pnpm_lock() {
    for (above, is_noted) in [
        ("{\"packageManager\": \"yarn@4.9.2\"}", true),
        ("{\"packageManager\": \"npm@11.0.0\"}", true),
        ("{}", false),
    ] {
        let dir = tempdir("manager_above");
        for (rel, text) in [
            (MODULE_FILE, MODULE),
            ("package.json", above),
            ("apps/web/package.json", NEEDS),
        ] {
            write(dir.path(), rel, text).expect("write");
        }
        let found = unlocked_manifests(&SourceTree::changing(dir.path())).expect("unlocked");
        let locked: Vec<_> = found.manifests.iter().map(UnlockedManifest::path).collect();
        let noted = found.notes.iter().any(|note| note.starts_with("apps/web/"));
        assert_eq!(noted, is_noted, "{above}: {:?}", found.notes);
        assert_eq!(locked.is_empty(), is_noted, "{above}: {locked:?}");
    }
}

#[test]
fn an_unreadable_mix_lock_is_an_error() {
    let dir = tempdir("unreadable_mix_lock");
    fs::create_dir_all(dir.path().join(state_of("hex").expect("hub"))).expect("directory");
    let _unreadable =
        unsupported_mix_lock(dir.path()).expect_err("a directory is not an absent lock");
}
