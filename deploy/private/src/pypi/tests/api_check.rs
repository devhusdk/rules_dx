use crate::Env;
use crate::api_compat::Outcome;
use crate::pypi::PypiApiCheck;
use crate::pypi::api_check::{griffe_changes, griffe_outcome, pypi_api_check, pypi_previous_wheel};
use crate::stage::resolve_runfile;
use crate::test_support::{runfiles_env, scratch_dir, stub_tool};
use std::env;
use std::fs;
use std::path::Path;

#[test]
fn api_check_with_a_git_baseline_runs_griffe_against_the_tag() {
    let scratch = scratch_dir();
    let repo = scratch.path().join("repo");
    fs::create_dir_all(&repo).expect("repo dir");
    let _unused2 = dx_testing::write_at(&repo, "src/pkg/__init__.py", "def hello(): ...\n");
    dx_test_git::init_main(&repo, &repo);
    dx_test_git::commit_all(&repo, &repo, "x");
    dx_test_git::tag(&repo, &repo, "v1.2.0");
    let args_log = scratch.path().join("args");
    let fake = stub_tool(scratch.path(), "griffe");
    let check = PypiApiCheck {
        mode: "fail",
        baseline: "git",
        package: "pkg",
        src: "src",
        griffe_rloc: "",
        attestations_rloc: "",
    };
    let run = |version: &str| {
        {
            pypi_api_check(
                &Env::default(),
                &fake,
                ("pkg", version),
                Path::new("unused.whl"),
                &check,
                &repo,
            )
        }
    };
    let outcome = run("1.3.0").expect("ran");
    assert_eq!(
        outcome,
        Outcome::Compared {
            previous: "1.2.0".to_owned(),
            changes: vec!["src/pkg/__init__.py:1: pkg.hello: Public object was removed".to_owned()],
        }
    );
    let logged = fs::read_to_string(&args_log).expect("args");
    assert!(logged.contains("--against v1.2.0"), "{logged}");
    assert_eq!(run("1.0.0").expect("ran"), Outcome::FirstRelease);
}

#[test]
fn api_check_with_the_pinned_griffe() {
    let path = dx_testing::path_prepended(dx_test_git::git_program().parent());
    let env = runfiles_env(&[("PATH", path.to_str())]);
    let tool = resolve_runfile(&env, &env::var("DX_GRIFFE_CHECK").expect("griffe_check"))
        .expect("pinned tool");
    let scratch = scratch_dir();
    let repo = scratch.path().join("repo");
    let library = "def hello(): ...\n\n\ndef bye(): ...\n";
    let _unused1 = dx_testing::write_at(&repo, "src/pkg/__init__.py", library);
    dx_test_git::init_main(&repo, &repo);
    dx_test_git::commit_all(&repo, &repo, "x");
    dx_test_git::tag(&repo, &repo, "v1.2.0");
    let check = PypiApiCheck {
        mode: "fail",
        baseline: "git",
        package: "pkg",
        src: "src",
        griffe_rloc: "",
        attestations_rloc: "",
    };
    for (source, removed) in [
        (library, None),
        (
            "def hello(): ...\n",
            Some("pkg.bye: Public object was removed"),
        ),
    ] {
        let _unused3 = dx_testing::write_at(&repo, "src/pkg/__init__.py", source);
        let outcome = pypi_api_check(
            &env,
            &tool,
            ("pkg", "1.3.0"),
            Path::new("unused.whl"),
            &check,
            &repo,
        )
        .expect("ran");
        let Outcome::Compared { previous, changes } = outcome else {
            panic!("{outcome:?}");
        };
        assert_eq!(previous, "1.2.0");
        assert_eq!(changes.len(), usize::from(removed.is_some()), "{changes:?}");
        assert!(
            changes
                .iter()
                .all(|change| removed.is_some_and(|text| change.ends_with(text))),
            "{changes:?}"
        );
    }
}

#[test]
fn griffe_output_counts_one_breaking_change_per_line() {
    let text = "src/a.py:3: a.f: Parameter was removed\nsrc/b.pyi:9: b.g: Public object was removed\nnote: x\n";
    assert_eq!(griffe_changes(text).len(), 2);
}

#[test]
fn griffe_output_keeps_unchecked_modules_apart_from_breaking_changes() {
    let unchecked = "could not check pkg.sub: Python 3.12 cannot read the new pkg.sub, line 2: x";
    let breaking = "src/a.py:3: a.f: Parameter was removed";
    let run = |success, output: &str| griffe_outcome("1.2.0".to_owned(), success, output);
    assert_eq!(
        run(false, &format!("{unchecked}\n{breaking}\n")),
        Outcome::Incomplete {
            previous: "1.2.0".to_owned(),
            changes: vec![breaking.to_owned()],
            unchecked: vec![unchecked.to_owned()],
        }
    );
    for (success, output, changes) in [
        (true, "", vec![]),
        (false, breaking, vec![breaking.to_owned()]),
    ] {
        assert_eq!(
            run(success, output),
            Outcome::Compared {
                previous: "1.2.0".to_owned(),
                changes,
            }
        );
    }
    assert_eq!(
        run(false, "boom"),
        Outcome::ToolFailed {
            previous: "1.2.0".to_owned(),
            tool: "griffe",
            lines: vec!["boom".to_owned()],
        }
    );
}

#[test]
fn pypi_previous_wheel_picks_the_release_below_and_its_wheel() {
    let body = r#"{"releases":{
        "1.0.0":[{"packagetype":"sdist","url":"https://f/p-1.0.0.tar.gz"},{"packagetype":"bdist_wheel","url":"https://f/p-1.0.0-py3-none-any.whl"}],
        "1.1.0":[{"packagetype":"sdist","url":"https://f/p-1.1.0.tar.gz"}],
        "2.0.0rc1":[],
        "2.0.0":[]}}"#;
    assert_eq!(
        pypi_previous_wheel(body, "1.1.0"),
        Some((
            "1.0.0".to_owned(),
            Some("https://f/p-1.0.0-py3-none-any.whl".to_owned())
        ))
    );
    assert_eq!(
        pypi_previous_wheel(body, "1.2.0"),
        Some(("1.1.0".to_owned(), None))
    );
    assert_eq!(pypi_previous_wheel(body, "1.0.0"), None);
    assert_eq!(pypi_previous_wheel("not json", "1.0.0"), None);
}
