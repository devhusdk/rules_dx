use super::resolve;
use crate::dependency_sets::validation::hub_set;
use crate::dependency_sets::{
    DependencySet, DependencySetsError, Ecosystem, Registry, ResolvedSet, check_backend_settings,
    go_settings, load,
};
use dx_testing::cli::strings;
use std::fs;

const GO_SUM: [&str; 1] = ["third_party/go/go.sum"];

const GO_MODULE: &str = "bazel_dep(name = \"rules_dx\", version = \"0.0.0\")\n";

const GO_MOD_TEXT: &str =
    "module example.com/m\n\ngo 1.22\n\nrequire github.com/google/go-cmp v0.7.0\n";

fn go_set(manifest: &str, locks: &[&str]) -> Result<DependencySet, DependencySetsError> {
    hub_set("go", Ecosystem::Go, strings(&[manifest]), strings(locks))
}

fn go_workspace(
    locks: &[&str],
    module: &str,
    go_mod: &str,
) -> (dx_test_scratch::TempDir, ResolvedSet) {
    let scratch = dx_test_scratch::tempdir("dx-dependency-sets-go-");
    let root = scratch.path();
    fs::write(root.join("MODULE.bazel"), module).expect("module");
    fs::create_dir_all(root.join("third_party/go")).expect("dir");
    fs::write(root.join("third_party/go/go.mod"), go_mod).expect("go.mod");
    let set = go_set("third_party/go/go.mod", locks).expect("valid");
    (scratch, ResolvedSet::of(&set))
}

fn go_detail(result: Result<(), DependencySetsError>) -> String {
    match result {
        Err(DependencySetsError::UnsupportedGoLayout {
            detail,
            name: _name,
        }) => detail,
        other => panic!("expected UnsupportedGoLayout, got {other:?}"),
    }
}

#[test]
fn go_sets_load_with_go_mod_manifests() {
    let registry = Registry {
        sets: vec![go_set("third_party/go/go.mod", &GO_SUM).expect("valid")],
    };
    let set = registry.find("go").expect("go");
    assert_eq!(set.ecosystem, Ecosystem::Go);
    assert_eq!(Ecosystem::parse("go"), Some(Ecosystem::Go));
    assert_eq!(Ecosystem::Go.manifest_name(), "go.mod");
    assert_eq!(Ecosystem::Go.supported_operations(), "check, update, audit");
    assert_eq!(Ecosystem::Go.advisory_family(), Some("go"));
    assert!(!Ecosystem::Go.uses_repository());
    assert!(matches!(
        go_set("third_party/go/go.work", &GO_SUM),
        Err(DependencySetsError::InvalidManifest {
            ecosystem: _ecosystem,
            name: _name,
            path: _path,
            want: _want
        })
    ));
    let _ok_9 = resolve(&registry, &["go:github.com/google/go-cmp".to_owned()]).unwrap();
    assert!(matches!(
        resolve(&registry, &["go:a b".to_owned()]),
        Err(DependencySetsError::InvalidPackage {
            package: _package,
            reason: _reason,
            set: _set
        })
    ));
}

#[test]
fn go_layout_accepts_one_go_mod_with_go_sum() {
    let (scratch, set) = go_workspace(&GO_SUM, GO_MODULE, GO_MOD_TEXT);
    assert_eq!(check_backend_settings(scratch.path(), &set), Ok(()));
}

#[test]
fn go_layout_refuses_what_staging_cannot_reproduce() {
    let (scratch, set) = go_workspace(&["third_party/go/go.work.sum"], GO_MODULE, GO_MOD_TEXT);
    assert!(matches!(
        check_backend_settings(scratch.path(), &set),
        Err(DependencySetsError::MissingPinnedLock {
            ecosystem: _ecosystem,
            name: _name,
            path: _path
        })
    ));
    let extra: &[&str] = &["third_party/go/go.sum", "third_party/go/go.work.sum"];
    let replaced = format!("{GO_MOD_TEXT}\nreplace example.com/x => ../x\n");
    let go_deps =
        format!("{GO_MODULE}go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\n");
    let with_env =
        format!("{go_deps}go_deps.config(go_env = {{\"GOPRIVATE\": \"corp.example.com\"}})\n");
    let inherited = format!("{go_deps}go_deps.config(go_env_inherit = [\"GOPRIVATE\"])\n");
    let cases: [(&[&str], &str, &str, &str); 5] = [
        (&GO_SUM, with_env.as_str(), GO_MOD_TEXT, "go_env"),
        (&GO_SUM, inherited.as_str(), GO_MOD_TEXT, "go_env"),
        (extra, GO_MODULE, GO_MOD_TEXT, "exactly"),
        (&GO_SUM, GO_MODULE, replaced.as_str(), "local path"),
        (&GO_SUM, GO_MODULE, "not a go.mod {", "cannot parse"),
    ];
    for (locks, module, go_mod, want) in cases {
        let (scratch_7, set_2) = go_workspace(locks, module, go_mod);
        let detail = go_detail(check_backend_settings(scratch_7.path(), &set_2));
        assert!(detail.contains(want), "{want}: {detail}");
    }
}

#[test]
fn go_layout_reads_private_settings_from_includes_and_the_bazelrc() {
    let go_deps = "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\n";
    let private =
        format!("{go_deps}go_deps.config(go_env = {{\"GOPRIVATE\": \"corp.example.com\"}})\n");
    let included = format!("{GO_MODULE}include(\"//:go.MODULE.bazel\")\n");
    let proxy = "common --repo_env=GOPROXY=https://proxy.golang.org|https://goproxy.io\n";
    for (module, include, bazelrc, want) in [
        (included.as_str(), go_deps, "", None),
        (included.as_str(), private.as_str(), "", Some("go_env")),
        (GO_MODULE, "", proxy, None),
        (
            GO_MODULE,
            "",
            "common --repo_env=GOPRIVATE=corp.example.com\n",
            Some("GOPRIVATE"),
        ),
        (
            GO_MODULE,
            "",
            "build --action_env GONOPROXY=corp.example.com\n",
            Some("GONOPROXY"),
        ),
        (
            GO_MODULE,
            "",
            "common --repo_env=GONOSUMDB\n",
            Some("GONOSUMDB"),
        ),
        (
            GO_MODULE,
            "",
            "common --repo_env=GOPROXY=https://go.example.com,direct\n",
            Some("GOPROXY"),
        ),
        (
            GO_MODULE,
            "",
            "common --repo_env=GOPROXY=https://proxy.golang.org|https://go.example.com\n",
            Some("GOPROXY"),
        ),
        (
            GO_MODULE,
            "",
            "common --repo_env=GOPROXY=direct\n",
            Some("GOPROXY"),
        ),
        (
            GO_MODULE,
            "",
            "common --repo_env=GOPROXY\n",
            Some("GOPROXY"),
        ),
        (
            GO_MODULE,
            "",
            "common --action_env=GOSUMDB=sum.example.com\n",
            Some("GOSUMDB"),
        ),
        (
            GO_MODULE,
            "",
            "common --repo_env=GOSUMDB=off\n",
            Some("GOSUMDB"),
        ),
        (
            GO_MODULE,
            "",
            "common --repo_env=GOSUMDB=sum.golang.org\n",
            None,
        ),
        (
            GO_MODULE,
            "",
            "# common --repo_env=GOPRIVATE=corp.example.com\n",
            None,
        ),
    ] {
        let (scratch, set) = go_workspace(&GO_SUM, module, GO_MOD_TEXT);
        fs::write(scratch.path().join("go.MODULE.bazel"), include).expect("include");
        fs::write(scratch.path().join(".bazelrc"), bazelrc).expect("bazelrc");
        let result = check_backend_settings(scratch.path(), &set);
        match want {
            None => assert_eq!(result, Ok(()), "{include}{bazelrc}"),
            Some(name) => {
                let detail = go_detail(result);
                assert!(detail.contains(name), "{include}{bazelrc}: {detail}");
            }
        }
    }
}

#[test]
fn go_settings_refuse_a_bazelrc_file_that_cannot_be_read() {
    const BROKEN: &[u8] = b"# \xff\ncommon --repo_env=GOPRIVATE=corp.example.com\n";
    const IMPORT: &[u8] = b"import %workspace%/go.bazelrc\n";
    for (rel, files) in [
        (".bazelrc", &[(".bazelrc", BROKEN)][..]),
        (
            "go.bazelrc",
            &[(".bazelrc", IMPORT), ("go.bazelrc", BROKEN)][..],
        ),
    ] {
        let (scratch, set) = go_workspace(&GO_SUM, GO_MODULE, GO_MOD_TEXT);
        for (file, text) in files {
            fs::write(scratch.path().join(file), text).expect(file);
        }
        for result in [
            go_settings(scratch.path()).map(drop),
            check_backend_settings(scratch.path(), &set),
        ] {
            let error = result.expect_err(rel);
            assert_eq!(
                error.to_string().split(" (").next(),
                Some(format!("could not read {rel}: not valid UTF-8").as_str())
            );
        }
    }
}

#[test]
fn go_settings_are_empty_when_a_bazelrc_file_is_missing() {
    let (scratch, _set) = go_workspace(&GO_SUM, GO_MODULE, GO_MOD_TEXT);
    assert_eq!(go_settings(scratch.path()), Ok(Vec::new()));
    let import = "try-import %workspace%/go.bazelrc\n";
    fs::write(scratch.path().join(".bazelrc"), import).expect("bazelrc");
    assert_eq!(go_settings(scratch.path()), Ok(Vec::new()));
}

#[test]
fn a_use_that_reads_several_go_mods_is_one_set() {
    for (tags, locks) in [
        (
            "go_deps.from_file(go_work = \"//svc:go.work\")\n",
            vec!["svc/go.work.sum", "svc/app/go.sum"],
        ),
        (
            "go_deps.from_file(go_mod = \"//svc/app:go.mod\")\ngo_deps.from_file(go_mod = \"//svc/lib:go.mod\")\n",
            vec!["svc/app/go.sum", "svc/lib/go.sum"],
        ),
    ] {
        let scratch = dx_test_scratch::tempdir("dx-dependency-sets-go-work-");
        let root = scratch.path();
        let module = format!(
            "go_deps = use_extension(\"@rules_dx//go:extensions.bzl\", \"go_deps\")\n{tags}"
        );
        for (rel, text) in [
            ("MODULE.bazel", module.as_str()),
            ("svc/go.work", "use (\n\t./app\n\t./lib\n)\n"),
            ("svc/go.work.sum", ""),
            ("svc/app/go.mod", GO_MOD_TEXT),
            ("svc/app/go.sum", ""),
            ("svc/lib/go.mod", "module example.com/lib\n"),
        ] {
            let path = root.join(rel);
            fs::create_dir_all(path.parent().expect("parent")).expect("dir");
            fs::write(path, text).expect("file");
        }
        let registry = load(root).expect("valid").expect("module");
        let set = registry.find("go").expect("go");
        assert_eq!(set.manifests, ["svc/app/go.mod", "svc/lib/go.mod"]);
        assert_eq!(set.locks, locks);
        let detail = go_detail(check_backend_settings(root, &ResolvedSet::of(set)));
        assert!(
            detail.contains("svc/app/go.mod, svc/lib/go.mod"),
            "{detail}"
        );
    }
}
