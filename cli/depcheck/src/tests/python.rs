use crate::consistency::load_manifest;
use crate::parse_python_lock;
use dx_ecosystems::Language;

#[test]
fn python_lock_keeps_marker_forks() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let lock = dir.path().join("uv.lock");
    dx_testing::write(
        &lock,
        r#"
version = 1

[[package]]
name = "numpy"
version = "1.26.4"
source = { registry = "https://pypi.org/simple" }
resolution-markers = ["python_full_version < '3.10'"]

[[package]]
name = "numpy"
version = "2.1.0"
source = { registry = "https://pypi.org/simple" }
resolution-markers = ["python_full_version >= '3.10'"]
"#,
    );
    let pkgs = parse_python_lock(&lock).expect("parse");
    assert_eq!(pkgs["numpy"], ["1.26.4", "2.1.0"]);
}

#[test]
fn python_lock_keeps_the_version_of_a_package() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let lock = dir.path().join("uv.lock");
    dx_testing::write(
        &lock,
        r#"
version = 1

[[package]]
name = "pytest"
version = "8.0.0"
source = { registry = "https://pypi.org/simple" }
"#,
    );
    let pkgs = parse_python_lock(&lock).expect("parse");
    assert_eq!(pkgs["pytest"], ["8.0.0"]);
}

#[test]
fn python_manifest_covers_markers_and_groups() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("pyproject.toml");
    dx_testing::write(
        &man,
        r#"
[project]
name = "hello"
dependencies = ["pytest>=7", "win-only; sys_platform=='win32'", "plain"]

[project.optional-dependencies]
extra = ["opt-dep==1.0", "win-extra; os_name=='nt'"]

[dependency-groups]
dev = ["helper==2.0", "mac-dev; sys_platform=='darwin'"]
"#,
    );
    let deps = load_manifest(Language::Python, &man).expect("parse");
    assert_eq!(deps["pytest"].category, "prod");
    let platform: Vec<&str> = deps
        .iter()
        .filter(|(_, dep)| dep.platform)
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(platform, ["mac_dev", "win_extra", "win_only"]);
    assert!(deps["opt_dep"].optional);
    assert_eq!(deps["helper"].category, "dev");
}

#[test]
fn python_manifest_malformed_entries() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let groups_only = dir.path().join("groups_only.toml");
    dx_testing::write(
        &groups_only,
        "[dependency-groups]\ndev = [\"left-pad==1.0\"]\n",
    );
    let groups_deps = load_manifest(Language::Python, &groups_only).expect("parse");
    assert!(groups_deps.contains_key("left_pad"));

    let no_deps = dir.path().join("no_deps.toml");
    dx_testing::write(&no_deps, "[project]\nname = \"hello\"\n");
    let no_deps_map = load_manifest(Language::Python, &no_deps).expect("parse");
    assert!(no_deps_map.is_empty());

    let odd = dir.path().join("odd.toml");
    dx_testing::write(
        &odd,
        r#"
[project]
dependencies = ["", "!!!", "extras[foo]", "[foo]"]

[project.optional-dependencies]
extra = "not-a-list"
bad = [""]

[dependency-groups]
grp = 5
grp2 = [""]
"#,
    );
    let odd_deps = load_manifest(Language::Python, &odd).expect("parse");
    assert_eq!(odd_deps.len(), 1);
    assert_eq!(odd_deps["extras"].spec, "*");
}

#[test]
fn python_manifest_same_package_in_two_tables() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let cases = [
        (
            "[project]\ndependencies = [\"foo==1\"]\n\n[project.optional-dependencies]\nx = [\"foo==2\"]\n",
            "prod",
            "==1",
            false,
        ),
        (
            "[project]\ndependencies = [\"foo==1\"]\n\n[dependency-groups]\ndev = [\"foo==2\"]\n",
            "prod",
            "==1",
            false,
        ),
        (
            "[project]\ndependencies = [\"foo==1\"]\n\n[project.optional-dependencies]\nx = [\"foo==2\"]\n\n[dependency-groups]\ndev = [\"foo==3\"]\n",
            "prod",
            "==1",
            false,
        ),
        (
            "[dependency-groups]\ndev = [\"foo==3\"]\n\n[project]\ndependencies = [\"foo==1\"]\n",
            "prod",
            "==1",
            false,
        ),
        (
            "[project.optional-dependencies]\nx = [\"foo==2\"]\n\n[dependency-groups]\ndev = [\"foo==3\"]\n",
            "dev",
            "==2",
            true,
        ),
        (
            "[project]\ndependencies = [\"Foo-Bar==1\"]\n\n[dependency-groups]\ndev = [\"foo_bar==2\"]\n",
            "prod",
            "==1",
            false,
        ),
    ];
    for (body, category, spec, optional) in cases {
        let man = dir.path().join("pyproject.toml");
        dx_testing::write(&man, body);
        let deps = load_manifest(Language::Python, &man).expect("parse");
        assert_eq!(deps.len(), 1, "{body}");
        let dep = deps.values().next().expect("one dep");
        assert_eq!(dep.category, category, "{body}");
        assert_eq!(dep.spec, spec, "{body}");
        assert_eq!(dep.optional, optional, "{body}");
    }
}

#[test]
fn python_requirement_specs_are_pep440() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("pyproject.toml");
    dx_testing::write(
        &man,
        r#"
[project]
name = "hello"
dependencies = ["bounded>=1,<2", "star", "compat~=1.4", "extras[bar,baz]==3.1"]
"#,
    );
    let deps = load_manifest(Language::Python, &man).expect("parse");
    assert_eq!(deps["bounded"].spec, ">=1, <2");
    assert_eq!(deps["star"].spec, "*");
    assert_eq!(deps["compat"].spec, "~=1.4");
    assert_eq!(deps["extras"].spec, "==3.1");
    assert_eq!(deps["extras"].raw, "extras");
}
